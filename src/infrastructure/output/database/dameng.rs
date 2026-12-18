use super::{Adapter, FieldValue, OutputField, Result, columns, failure};
use dameng::{Client, types::DmValue};

pub(super) struct Dameng {
    client: Client,
    insert: String,
}

impl Dameng {
    pub(super) fn connect(host: &str, port: u16, user: &str, password_env: &str) -> Result<Self> {
        let password = std::env::var(password_env)
            .map_err(|_| failure("Dameng connect")(format!("set {password_env}")))?;
        let mut client = Client::new(host, port);
        client
            .connect(user, &password)
            .map_err(failure("Dameng connect"))?;
        Ok(Self {
            client,
            insert: String::new(),
        })
    }
}

impl Adapter for Dameng {
    type Value = DmValue;
    fn begin(&mut self, table: &str, fields: &[OutputField]) -> Result<()> {
        // DM8 DDL commits implicitly. Start the data transaction afterwards.
        self.client
            .execute(&format!(
                "CREATE TABLE IF NOT EXISTS \"{table}\" ({})",
                columns(fields, "VARCHAR(1024)", "CLOB")
            ))
            .map_err(failure("Dameng create table"))?;
        let names = fields
            .iter()
            .map(|f| format!("\"{}\"", f.name()))
            .collect::<Vec<_>>()
            .join(", ");
        let params = vec!["?"; fields.len()].join(", ");
        self.insert = format!("INSERT INTO \"{table}\" ({names}) VALUES ({params})");
        self.client.begin().map_err(failure("Dameng begin"))
    }

    fn encode(value: FieldValue<'_>) -> DmValue {
        match value {
            FieldValue::Text(s) | FieldValue::Sql(s) => {
                s.map_or(DmValue::Null, |s| DmValue::Text(s.into()))
            }
            FieldValue::Ep(ep) => DmValue::SmallInt(i16::from(ep)),
            FieldValue::Integer(n) => n.map_or(DmValue::Null, DmValue::BigInt),
        }
    }

    fn write(&mut self, rows: &[Vec<DmValue>]) -> Result<()> {
        self.client
            .execute_batch(&self.insert, rows)
            .map_err(failure("Dameng batch insert"))?;
        Ok(())
    }

    fn commit(&mut self) -> Result<()> {
        self.client.commit().map_err(failure("Dameng commit"))
    }

    fn rollback(&mut self) -> Result<()> {
        self.client.rollback().map_err(failure("Dameng rollback"))
    }
}
