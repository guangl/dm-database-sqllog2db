//! 单次扫描，按单次执行耗时及归一化 SQL 模式生成排行榜。

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};

use super::config::RankBy;
use crate::domain::time_range::TimeRange;
use crate::model::LogRecord;

/// 慢 SQL 输出行（终端展示）
#[derive(Debug, Clone)]
pub struct SlowSqlRow<T = i64> {
    pub sql_text: String,
    pub elapsed_ms: T,
    pub timestamp: String,
}

pub(super) struct RankedSlowSql {
    pub row: SlowSqlRow<f32>,
    pub source: Option<(usize, String)>,
}

/// 高频 SQL 输出行（终端展示）
#[derive(Debug, Clone)]
pub struct FrequentSqlRow<T = i64> {
    pub normalized_sql: String,
    pub call_count: u64,
    pub avg_elapsed_ms: T,
    pub max_elapsed_ms: T,
}

/// 慢 SQL 堆条目（毫秒，保留小数）
#[derive(Debug)]
struct SlowSqlEntry {
    sql_text: String,
    elapsed_ms: f32,
    timestamp: String,
    source: Option<(usize, String)>,
}

impl PartialEq for SlowSqlEntry {
    fn eq(&self, other: &Self) -> bool {
        self.elapsed_ms.total_cmp(&other.elapsed_ms) == Ordering::Equal
    }
}

impl Eq for SlowSqlEntry {}

impl PartialOrd for SlowSqlEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SlowSqlEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.elapsed_ms.total_cmp(&other.elapsed_ms)
    }
}

/// Aggregate timings for one normalized SQL pattern.
#[derive(Debug)]
pub(super) struct PatternStats {
    pub call_count: u64,
    pub total_elapsed_us: f64,
    pub max_elapsed_us: f64,
}

impl PatternStats {
    /// Rank at the microsecond precision shown in the report. Keep the unrounded
    /// sum for computing averages and each pattern's share of the full window.
    pub(super) fn ranked_total_us(&self) -> f64 {
        self.total_elapsed_us.round_ties_even()
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "the mean is a floating-point duration"
    )]
    pub(super) fn avg_elapsed_ms(&self) -> f64 {
        self.total_elapsed_us / self.call_count as f64 / 1000.0
    }
}

pub(super) struct RankedResults {
    pub slow: Vec<RankedSlowSql>,
    pub patterns: Vec<(String, PatternStats)>,
    /// Includes patterns outside the displayed top N.
    pub total_elapsed_us: f64,
}

/// 统计聚合器：单次扫描同时聚合慢 SQL（最小堆）与高频 SQL（`HashMap`）。
#[derive(Debug)]
pub struct StatsAccumulator {
    pub(super) parsed: u64,
    pub(super) ora: u64,
    pub(super) missing_timing: u64,
    slow_heap: BinaryHeap<Reverse<SlowSqlEntry>>,
    patterns: HashMap<String, PatternStats>,
    top_n: usize,
    range: TimeRange,
}

impl StatsAccumulator {
    /// 创建新的聚合器，`top_n` 为输出行数上限（≥ 1），`from`/`to` 为时间段过滤范围（均 None 时不过滤）。
    ///
    /// # Panics
    ///
    /// 当 `top_n` 为 0 时 panic。
    #[must_use]
    pub fn new(top_n: u32, from: Option<String>, to: Option<String>) -> Self {
        assert!(top_n >= 1, "top_n must be >= 1");
        Self {
            parsed: 0,
            ora: 0,
            missing_timing: 0,
            slow_heap: BinaryHeap::new(),
            patterns: HashMap::new(),
            top_n: top_n as usize,
            range: TimeRange { from, to },
        }
    }

    /// 处理单条日志记录，同时更新慢 SQL 堆与高频 SQL 映射。
    ///
    /// 只处理 `[ORA]` 标签的记录（Oracle 兼容模式 SQL）；其他标签跳过。
    pub fn update(&mut self, record: &LogRecord) {
        self.update_from(record, None, Some(f64::from(record.exectime) * 1000.0));
    }

    pub(super) fn update_from(
        &mut self,
        record: &LogRecord,
        file_index: Option<usize>,
        pattern_elapsed_us: Option<f64>,
    ) {
        self.parsed += 1;
        if record.tag.as_deref() != Some("ORA") {
            return;
        }
        self.ora += 1;
        if !self.range.contains(&record.ts) {
            return;
        }
        self.push_slow(record, file_index);
        let Some(elapsed_us) = pattern_elapsed_us else {
            self.missing_timing += 1;
            return;
        };

        let normalized_key = crate::stats::normalize::normalize_sql(&record.sql);
        let stats = self.patterns.entry(normalized_key).or_insert(PatternStats {
            call_count: 0,
            total_elapsed_us: 0.0,
            max_elapsed_us: f64::NEG_INFINITY,
        });
        stats.call_count += 1;
        stats.total_elapsed_us += elapsed_us;
        if elapsed_us > stats.max_elapsed_us {
            stats.max_elapsed_us = elapsed_us;
        }
    }

    /// 推入慢 SQL 条目到最小堆，维护堆大小 ≤ `top_n`。
    fn push_slow(&mut self, record: &LogRecord, file_index: Option<usize>) {
        if self.slow_heap.len() == self.top_n {
            if self.slow_heap.peek().is_some_and(|min| {
                record.exectime.total_cmp(&min.0.elapsed_ms) != Ordering::Greater
            }) {
                return;
            }
            self.slow_heap.pop();
        }
        self.slow_heap.push(Reverse(SlowSqlEntry {
            sql_text: record.sql.clone(),
            elapsed_ms: record.exectime,
            timestamp: record.ts.clone(),
            source: file_index.map(|idx| (idx, record.sess_id.clone())),
        }));
    }

    /// 消费聚合器，返回慢 SQL 行（按 elapsed 降序）与高频 SQL 行（按 `call_count` 降序）。
    #[must_use]
    pub fn into_results(self) -> (Vec<SlowSqlRow>, Vec<FrequentSqlRow>) {
        // Keep the integer-millisecond representation of the original library API.
        use crate::exporter::f32_ms_to_i64;
        let results = self.into_ranked_results(RankBy::Count);
        let slow = results
            .slow
            .into_iter()
            .map(|entry| SlowSqlRow {
                sql_text: entry.row.sql_text,
                elapsed_ms: f32_ms_to_i64(entry.row.elapsed_ms),
                timestamp: entry.row.timestamp,
            })
            .collect();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "preserve the library's f32-to-integer millisecond rounding"
        )]
        let frequent = results
            .patterns
            .into_iter()
            .map(|(normalized_sql, stats)| FrequentSqlRow {
                normalized_sql,
                call_count: stats.call_count,
                avg_elapsed_ms: f32_ms_to_i64(stats.avg_elapsed_ms() as f32),
                max_elapsed_ms: f32_ms_to_i64((stats.max_elapsed_us / 1000.0) as f32),
            })
            .collect();
        (slow, frequent)
    }

    pub(super) fn into_ranked_results(self, rank_by: RankBy) -> RankedResults {
        let mut patterns: Vec<_> = self.patterns.into_iter().collect();
        let total_elapsed_us = patterns
            .iter()
            .map(|(_, stats)| stats.total_elapsed_us)
            .sum();
        let compare = |(sql_a, a): &(String, PatternStats), (sql_b, b): &(String, PatternStats)| {
            let by_time = match rank_by {
                RankBy::Count => Ordering::Equal,
                RankBy::TotalTime => b.ranked_total_us().total_cmp(&a.ranked_total_us()),
            };
            by_time
                .then_with(|| b.call_count.cmp(&a.call_count))
                .then_with(|| sql_a.cmp(sql_b))
        };
        if patterns.len() > self.top_n {
            patterns.select_nth_unstable_by(self.top_n, compare);
            patterns.truncate(self.top_n);
        }
        patterns.sort_unstable_by(compare);
        RankedResults {
            slow: build_slow_rows(self.slow_heap),
            patterns,
            total_elapsed_us,
        }
    }
}

/// 从堆中提取并排序慢 SQL 行（降序）。
fn build_slow_rows(heap: BinaryHeap<Reverse<SlowSqlEntry>>) -> Vec<RankedSlowSql> {
    heap.into_sorted_vec()
        .into_iter()
        .map(|Reverse(entry)| RankedSlowSql {
            source: entry.source,
            row: SlowSqlRow {
                sql_text: entry.sql_text,
                elapsed_ms: entry.elapsed_ms,
                timestamp: entry.timestamp,
            },
        })
        .collect()
}

#[cfg(test)]
#[path = "../../tests/unit/stats/aggregate.rs"]
mod tests;
