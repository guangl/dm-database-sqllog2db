use super::{Adapter, FieldValue, OutputField, Result, columns, failure};
use duckdb::{Connection, appender_params_from_iter, types::Value};

pub(super) struct DuckDb {
    connection: Connection,
    table: String,
    names: Vec<&'static str>,
}

impl DuckDb {
    pub(super) fn open(file: &str) -> Result<Self> {
        super::super::ensure_parent_dir(file.as_ref())?;
        Ok(Self {
            connection: Connection::open(file).map_err(failure("DuckDB open"))?,
            table: String::new(),
            names: Vec::new(),
        })
    }
}

impl Adapter for DuckDb {
    type Value = Value;
    fn begin(&mut self, table: &str, fields: &[OutputField]) -> Result<()> {
        table.clone_into(&mut self.table);
        self.names = fields.iter().map(|f| f.name()).collect();
        self.connection
            .execute_batch(&format!(
                "BEGIN TRANSACTION; CREATE TABLE IF NOT EXISTS \"{table}\" ({})",
                columns(fields, "VARCHAR", "VARCHAR")
            ))
            .map_err(failure("DuckDB create table"))
    }

    fn encode(value: FieldValue<'_>) -> Value {
        match value {
            FieldValue::Text(s) | FieldValue::Sql(s) => {
                s.map_or(Value::Null, |s| Value::Text(s.into()))
            }
            FieldValue::Ep(ep) => Value::SmallInt(i16::from(ep)),
            FieldValue::Integer(n) => n.map_or(Value::Null, Value::BigInt),
        }
    }

    fn write(&mut self, rows: &[Vec<Value>]) -> Result<()> {
        let mut appender = self
            .connection
            .appender_with_columns(&self.table, &self.names)
            .map_err(failure("DuckDB open appender"))?;
        for row in rows {
            appender
                .append_row(appender_params_from_iter(row))
                .map_err(failure("DuckDB append"))?;
        }
        appender.flush().map_err(failure("DuckDB flush"))
    }

    fn commit(&mut self) -> Result<()> {
        self.connection
            .execute_batch("COMMIT")
            .map_err(failure("DuckDB commit"))
    }

    fn rollback(&mut self) -> Result<()> {
        self.connection
            .execute_batch("ROLLBACK")
            .map_err(failure("DuckDB rollback"))
    }
}
