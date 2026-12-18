//! Shared streaming and transaction lifecycle. Adapters own all driver-specific values.
mod dameng;
mod duckdb;

use super::fields::{FieldValue, Projection, RecordValues};
use super::{ExportStats, Exporter};
use crate::config::database::{DatabaseConfig, DatabaseDriver};
use crate::error::{Error, ExportError, Result};
use crate::model::LogRecord;
use crate::pipeline::{FieldKind, OutputField};

/// Implement one adapter per driver and register it in `create` and `DatabaseDriver`.
/// `begin` must leave a transaction open. `write` may run many times and must never
/// commit on its own. The writer drops uncommitted batches on any fatal error.
trait Adapter {
    type Value;
    fn begin(&mut self, table: &str, fields: &[OutputField]) -> Result<()>;
    fn encode(value: FieldValue<'_>) -> Self::Value;
    fn write(&mut self, rows: &[Vec<Self::Value>]) -> Result<()>;
    fn commit(&mut self) -> Result<()>;
    fn rollback(&mut self) -> Result<()>;
}

pub(super) fn create(config: &DatabaseConfig, projection: Projection) -> Result<Box<dyn Exporter>> {
    config.validate()?;
    Ok(match &config.driver {
        DatabaseDriver::DuckDb { file } => {
            Box::new(Writer::new(duckdb::DuckDb::open(file)?, config, projection))
        }
        DatabaseDriver::Dameng {
            host,
            port,
            user,
            password_env,
        } => Box::new(Writer::new(
            dameng::Dameng::connect(host, *port, user, password_env)?,
            config,
            projection,
        )),
    })
}

fn failure<E: std::fmt::Display>(context: &'static str) -> impl FnOnce(E) -> Error {
    move |error| {
        ExportError::Fatal {
            reason: format!("{context}: {error}"),
        }
        .into()
    }
}

fn columns(fields: &[OutputField], text: &str, sql: &str) -> String {
    fields
        .iter()
        .map(|field| {
            let ty = match field {
                OutputField::Sql | OutputField::NormalizedSql => sql,
                _ => match field.kind() {
                    FieldKind::ExecutionPoint => "SMALLINT",
                    FieldKind::Metric => "BIGINT",
                    FieldKind::Text | FieldKind::OptionalText => text,
                },
            };
            format!("\"{}\" {ty}", field.name())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

struct Writer<A: Adapter> {
    adapter: A,
    table: String,
    projection: Projection,
    batch_size: usize,
    rows: Vec<Vec<A::Value>>,
    bytes: usize,
    active: bool,
    stats: ExportStats,
}

impl<A: Adapter> Writer<A> {
    fn new(adapter: A, config: &DatabaseConfig, projection: Projection) -> Self {
        Self {
            adapter,
            table: config.table.clone(),
            projection,
            batch_size: config.batch_size,
            rows: Vec::new(),
            bytes: 0,
            active: false,
            stats: ExportStats::default(),
        }
    }

    fn flush(&mut self) -> Result<()> {
        if !self.rows.is_empty() {
            self.adapter.write(&self.rows)?;
            self.stats.flush_operations += 1;
            self.stats.last_flush_size = self.rows.len();
            self.rows.clear();
            self.bytes = 0;
        }
        Ok(())
    }
}

impl<A: Adapter> Exporter for Writer<A> {
    fn initialize(&mut self) -> Result<()> {
        self.adapter.begin(&self.table, &self.projection.fields)?;
        self.active = true;
        Ok(())
    }

    fn export(&mut self, record: &LogRecord) -> Result<()> {
        self.export_one_normalized(record, None)
    }

    fn export_one_normalized(
        &mut self,
        record: &LogRecord,
        normalized: Option<&str>,
    ) -> Result<()> {
        let values = RecordValues::new(record, normalized);
        let row = self
            .projection
            .fields
            .iter()
            .map(|field| {
                let value = values.get(*field);
                if let FieldValue::Text(Some(s)) | FieldValue::Sql(Some(s)) = value {
                    self.bytes += s.len();
                }
                A::encode(value)
            })
            .collect();
        self.rows.push(row);
        if self.rows.len() >= self.batch_size || self.bytes >= 8 * 1024 * 1024 {
            self.flush()?;
        }
        self.stats.record_success();
        Ok(())
    }

    fn finalize(&mut self) -> Result<()> {
        self.flush()?;
        self.adapter.commit()?;
        self.active = false;
        Ok(())
    }

    fn stats_snapshot(&self) -> Option<ExportStats> {
        Some(self.stats)
    }
}

impl<A: Adapter> Drop for Writer<A> {
    fn drop(&mut self) {
        if self.active
            && let Err(error) = self.adapter.rollback()
        {
            log::warn!("Database rollback failed: {error}");
        }
    }
}
