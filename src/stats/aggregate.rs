//! 单次扫描，按单次执行耗时及归一化 SQL 模式生成排行榜。

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};

use super::config::RankBy;
use super::percentile::P95;
use crate::domain::time_range::TimeRange;
use crate::model::{LogRecord, rounded_duration};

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
    pub timed_count: u64,
    pub total_elapsed_us: f64,
    pub max_elapsed_us: f64,
}

impl Default for PatternStats {
    fn default() -> Self {
        Self {
            call_count: 0,
            timed_count: 0,
            total_elapsed_us: 0.0,
            max_elapsed_us: f64::NEG_INFINITY,
        }
    }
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
        self.total_elapsed_us / self.timed_count as f64 / 1000.0
    }
}

pub(super) struct PatternRow {
    pub sql: String,
    pub stats: PatternStats,
    pub p95_us: Option<f64>,
}

impl PatternRow {
    fn count(&self, rank_by: RankBy) -> u64 {
        match rank_by {
            RankBy::TotalTime => self.stats.timed_count,
            RankBy::Count | RankBy::P95 => self.stats.call_count,
        }
    }
}

pub(super) struct StatsResults {
    pub slow: Vec<RankedSlowSql>,
    pub patterns: Vec<PatternRow>,
    pub total_elapsed_us: f64,
    top_n: usize,
}

impl StatsResults {
    pub(super) fn top_patterns(&self, rank_by: RankBy, min_calls: u64) -> Vec<&PatternRow> {
        let mut rows: Vec<_> = self
            .patterns
            .iter()
            .filter(|row| row.stats.call_count >= min_calls)
            .filter(|row| match rank_by {
                RankBy::Count => true,
                RankBy::P95 => row.p95_us.is_some(),
                RankBy::TotalTime => row.stats.timed_count > 0,
            })
            .collect();
        let compare = |a: &&PatternRow, b: &&PatternRow| {
            let metric = match rank_by {
                RankBy::Count => Ordering::Equal,
                RankBy::P95 => b
                    .p95_us
                    .unwrap_or_default()
                    .total_cmp(&a.p95_us.unwrap_or_default()),
                RankBy::TotalTime => b
                    .stats
                    .ranked_total_us()
                    .total_cmp(&a.stats.ranked_total_us()),
            };
            metric
                .then_with(|| b.count(rank_by).cmp(&a.count(rank_by)))
                .then_with(|| a.sql.cmp(&b.sql))
        };
        if rows.len() > self.top_n {
            rows.select_nth_unstable_by(self.top_n, compare);
            rows.truncate(self.top_n);
        }
        rows.sort_unstable_by(compare);
        rows
    }
}

/// 统计聚合器：单次扫描同时聚合慢 SQL（最小堆）与高频 SQL（`HashMap`）。
#[derive(Debug)]
pub struct StatsAccumulator {
    pub(super) parsed: u64,
    pub(super) ora: u64,
    pub(super) missing_timing: u64,
    slow_heap: BinaryHeap<Reverse<SlowSqlEntry>>,
    patterns: HashMap<String, (PatternStats, P95)>,
    track_slow: bool,
    track_p95: bool,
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
            track_slow: true,
            track_p95: false,
            top_n: top_n as usize,
            range: TimeRange { from, to },
        }
    }

    pub(super) fn for_report(
        top_n: u32,
        from: Option<String>,
        to: Option<String>,
        track_slow: bool,
    ) -> Self {
        Self {
            track_slow,
            track_p95: true,
            ..Self::new(top_n, from, to)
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
        if self.track_slow && pattern_elapsed_us.is_some() {
            self.push_slow(record, file_index);
        }

        let sql = crate::stats::normalize::normalize_sql(&record.sql);
        let (stats, percentile) = self.patterns.entry(sql).or_default();
        stats.call_count += 1;
        let Some(elapsed_us) = pattern_elapsed_us else {
            self.missing_timing += 1;
            return;
        };
        stats.timed_count += 1;
        stats.total_elapsed_us += elapsed_us;
        stats.max_elapsed_us = stats.max_elapsed_us.max(elapsed_us);
        if self.track_p95 {
            percentile.observe(elapsed_us);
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
        let results = self.finish();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "preserve the library's f32-to-integer millisecond rounding"
        )]
        let frequent = results
            .top_patterns(RankBy::Count, 1)
            .into_iter()
            .map(|row| FrequentSqlRow {
                normalized_sql: row.sql.clone(),
                call_count: row.stats.call_count,
                avg_elapsed_ms: rounded_duration(row.stats.avg_elapsed_ms() as f32),
                max_elapsed_ms: rounded_duration((row.stats.max_elapsed_us / 1000.0) as f32),
            })
            .collect();
        let slow = results
            .slow
            .into_iter()
            .map(|entry| SlowSqlRow {
                sql_text: entry.row.sql_text,
                elapsed_ms: rounded_duration(entry.row.elapsed_ms),
                timestamp: entry.row.timestamp,
            })
            .collect();
        (slow, frequent)
    }

    pub(super) fn finish(self) -> StatsResults {
        let patterns: Vec<_> = self
            .patterns
            .into_iter()
            .map(|(sql, (stats, percentile))| PatternRow {
                sql,
                stats,
                p95_us: percentile.finish(),
            })
            .collect();
        let total_elapsed_us = patterns.iter().map(|row| row.stats.total_elapsed_us).sum();
        StatsResults {
            slow: build_slow_rows(self.slow_heap),
            patterns,
            total_elapsed_us,
            top_n: self.top_n,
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
