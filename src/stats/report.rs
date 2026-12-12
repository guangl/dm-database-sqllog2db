//! Render a completed scan without reopening its inputs or buffering the report.

use super::aggregate::StatsResults;
use super::config::{RankBy, ReportOptions};
use super::percentile::EXACT_LIMIT;
use std::borrow::Cow;
use std::fmt;
use std::path::PathBuf;

pub(super) struct Report {
    pub results: StatsResults,
    pub files: Vec<PathBuf>,
    pub opened: usize,
    pub parse_errors: usize,
    pub options: ReportOptions,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.results.patterns.is_empty() {
            return self.write_empty(f);
        }
        if self.options.show_slow() {
            self.write_slow_sql(f)?;
        }
        let mut approximate_p95 = self.write_patterns(f, self.options.rank_by)?;
        if matches!(self.options.rank_by, RankBy::Count) {
            approximate_p95 |= self.write_patterns(f, RankBy::P95)?;
        }
        if approximate_p95 {
            writeln!(
                f,
                "有效耗时样本超过 {EXACT_LIMIT} 次的 SQL 模式使用近似 P95，分桶相对误差小于 0.8%。"
            )?;
        }
        let missing_timing = self.results.counts.missing_timing;
        if missing_timing > 0 {
            writeln!(
                f,
                "耗时统计已跳过 {missing_timing} 条缺少有效执行耗时的 [ORA] 记录。"
            )?;
        }
        Ok(())
    }
}

impl Report {
    fn write_empty(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let counts = &self.results.counts;
        write!(f, "已打开 {} 个文件，", self.opened)?;
        if counts.ora == 0 {
            write!(f, "已解析 {} 条记录，其中 [ORA] 为 0 条", counts.parsed)?;
        } else {
            write!(f, "有 {} 条 [ORA] 记录，均在所选时间范围之外", counts.ora)?;
        }
        if self.parse_errors > 0 {
            write!(f, "，读取或解析失败 {} 次", self.parse_errors)?;
        }
        writeln!(f, "。")
    }

    fn write_slow_sql(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "\n===== Slow SQL (top {}) =====",
            self.results.slow.len()
        )?;
        writeln!(f, "{:>10}  {:<23}  SQL", "elapsed_ms", "timestamp")?;
        for entry in &self.results.slow {
            let row = &entry.row;
            writeln!(
                f,
                "{:>10}  {:<23}  {}",
                display_ms(row.elapsed_ms),
                row.timestamp,
                self.sql_text(&row.sql_text)
            )?;
            if let Some((idx, session)) = &entry.source {
                writeln!(
                    f,
                    "            file={}  sess_id={session}",
                    self.files[*idx].display()
                )?;
            }
        }
        Ok(())
    }

    fn write_patterns(
        &self,
        f: &mut fmt::Formatter<'_>,
        rank_by: RankBy,
    ) -> Result<bool, fmt::Error> {
        let min_calls = self.options.min_calls;
        let rows = self.results.top_patterns(rank_by, min_calls);
        let title = match rank_by {
            RankBy::Count => "Frequent SQL",
            RankBy::P95 => "P95 SQL",
            RankBy::TotalTime => "Total SQL time",
        };
        writeln!(f, "\n===== {title} (top {}) =====", rows.len())?;
        if rows.is_empty() {
            match rank_by {
                RankBy::Count => writeln!(f, "没有调用次数达到 {min_calls} 次的 SQL 模式。")?,
                RankBy::P95 | RankBy::TotalTime => {
                    writeln!(
                        f,
                        "没有调用次数达到 {min_calls} 次且有有效耗时的 SQL 模式。"
                    )?;
                }
            }
            return Ok(false);
        }

        let by_total = matches!(rank_by, RankBy::TotalTime);
        if by_total {
            writeln!(
                f,
                "{:>12}  {:>8}  {:>6}  {:>10}  {:>10}  {:>10}  SQL",
                "total_ms", "pct_time", "count", "avg_ms", "max_ms", "p95_ms"
            )?;
        } else {
            writeln!(
                f,
                "{:>6}  {:>10}  {:>11}  {:>10}  {:>10}  SQL",
                "count", "p95_ms", "timed_count", "avg_ms", "max_ms"
            )?;
        }
        let mut approximate_p95 = false;
        for row in rows {
            let stats = &row.stats;
            approximate_p95 |= stats.timed_count > EXACT_LIMIT as u64;
            let avg = optional_ms((stats.timed_count > 0).then(|| stats.avg_elapsed_ms()));
            let max = optional_ms((stats.timed_count > 0).then_some(stats.max_elapsed_us / 1000.0));
            let p95 = optional_ms(row.p95_us.map(|us| us / 1000.0));
            let sql = self.sql_text(&row.sql);
            if by_total {
                let percent = if self.results.total_elapsed_us > 0.0 {
                    stats.total_elapsed_us / self.results.total_elapsed_us * 100.0
                } else {
                    0.0
                };
                writeln!(
                    f,
                    "{:>12}  {percent:>8.2}  {:>6}  {avg:>10}  {max:>10}  {p95:>10}  {sql}",
                    display_ms(stats.ranked_total_us() / 1000.0),
                    stats.timed_count
                )?;
            } else {
                writeln!(
                    f,
                    "{:>6}  {p95:>10}  {:>11}  {avg:>10}  {max:>10}  {sql}",
                    stats.call_count, stats.timed_count
                )?;
            }
        }
        writeln!(f)?;
        Ok(approximate_p95)
    }

    fn sql_text<'a>(&self, sql: &'a str) -> Cow<'a, str> {
        if self.options.verbose {
            Cow::Borrowed(sql)
        } else {
            Cow::Owned(brief(sql))
        }
    }
}

/// Keep at most 80 characters after collapsing whitespace, including the ellipsis.
fn brief(sql: &str) -> String {
    let mut chars = sql
        .split_whitespace()
        .flat_map(|word| std::iter::once(' ').chain(word.chars()))
        .skip(1);
    let mut text: String = chars.by_ref().take(77).collect();
    let cut = text.len();
    text.extend(chars.by_ref().take(3));
    if chars.next().is_some() {
        text.truncate(cut);
        text.push_str("...");
    }
    text
}

fn optional_ms(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), display_ms)
}

/// Whole milliseconds stay compact; fractional durations show microsecond precision.
fn display_ms(value: impl Into<f64>) -> String {
    let mut text = format!("{:.3}", value.into());
    if text.ends_with(".000") {
        text.truncate(text.len() - 4);
    }
    text
}

#[cfg(test)]
#[path = "../../tests/unit/stats/report.rs"]
mod tests;
