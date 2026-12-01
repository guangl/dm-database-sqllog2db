//! 统计聚合层：慢 SQL 最小堆 + 高频 SQL `HashMap`，支持单次扫描双侧聚合。

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};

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

/// 高频 SQL 聚合状态（`HashMap` value）
#[derive(Debug)]
struct AggState {
    call_count: u64,
    total_elapsed: f64,
    max_elapsed: f32,
}

/// 统计聚合器：单次扫描同时聚合慢 SQL（最小堆）与高频 SQL（`HashMap`）。
#[derive(Debug)]
pub struct StatsAccumulator {
    pub(super) parsed: u64,
    pub(super) ora: u64,
    slow_heap: BinaryHeap<Reverse<SlowSqlEntry>>,
    freq_map: HashMap<String, AggState>,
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
            slow_heap: BinaryHeap::new(),
            freq_map: HashMap::new(),
            top_n: top_n as usize,
            range: TimeRange { from, to },
        }
    }

    /// 处理单条日志记录，同时更新慢 SQL 堆与高频 SQL 映射。
    ///
    /// 只处理 `[ORA]` 标签的记录（Oracle 兼容模式 SQL）；其他标签跳过。
    pub fn update(&mut self, record: &LogRecord) {
        self.update_from(record, None);
    }

    pub(super) fn update_from(&mut self, record: &LogRecord, file_index: Option<usize>) {
        self.parsed += 1;
        if record.tag.as_deref() != Some("ORA") {
            return;
        }
        self.ora += 1;
        if !self.range.contains(&record.ts) {
            return;
        }
        self.push_slow(record, file_index);

        let normalized_key = crate::stats::normalize::normalize_sql(&record.sql);
        let freq_state = self.freq_map.entry(normalized_key).or_insert(AggState {
            call_count: 0,
            total_elapsed: 0.0,
            max_elapsed: f32::NEG_INFINITY,
        });
        freq_state.call_count += 1;
        freq_state.total_elapsed += f64::from(record.exectime);
        if record.exectime > freq_state.max_elapsed {
            freq_state.max_elapsed = record.exectime;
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
        let (slow, frequent) = self.into_ranked_results();
        let slow = slow
            .into_iter()
            .map(|entry| SlowSqlRow {
                sql_text: entry.row.sql_text,
                elapsed_ms: f32_ms_to_i64(entry.row.elapsed_ms),
                timestamp: entry.row.timestamp,
            })
            .collect();
        let frequent = frequent
            .into_iter()
            .map(|row| FrequentSqlRow {
                normalized_sql: row.normalized_sql,
                call_count: row.call_count,
                avg_elapsed_ms: f32_ms_to_i64(row.avg_elapsed_ms),
                max_elapsed_ms: f32_ms_to_i64(row.max_elapsed_ms),
            })
            .collect();
        (slow, frequent)
    }

    pub(super) fn into_ranked_results(self) -> (Vec<RankedSlowSql>, Vec<FrequentSqlRow<f32>>) {
        let slow_rows = build_slow_rows(self.slow_heap);
        let freq_rows = build_freq_rows(self.freq_map, self.top_n);
        (slow_rows, freq_rows)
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

/// 从 `HashMap` 构建高频 SQL 行，排序并截断到 `top_n`。
fn build_freq_rows(freq_map: HashMap<String, AggState>, top_n: usize) -> Vec<FrequentSqlRow<f32>> {
    let mut rows: Vec<FrequentSqlRow<f32>> = freq_map
        .into_iter()
        .map(|(normalized_sql, state)| {
            // f64 -> f32 精度在此为有意舍入（ms 级精度已足够），抑制 clippy 截断警告
            #[expect(
                clippy::cast_precision_loss,
                reason = "call_count as f64 may lose precision for large counts; acceptable for stats use"
            )]
            #[expect(
                clippy::cast_possible_truncation,
                reason = "avg in ms fits f32 range for typical SQL elapsed times"
            )]
            let avg_f32 = (state.total_elapsed / state.call_count as f64) as f32;
            FrequentSqlRow {
                normalized_sql,
                call_count: state.call_count,
                avg_elapsed_ms: avg_f32,
                max_elapsed_ms: state.max_elapsed,
            }
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.call_count));
    rows.truncate(top_n);
    rows
}

#[cfg(test)]
#[path = "../../tests/unit/stats/aggregate.rs"]
mod tests;
