//! SQL for all platforms. A batch is one transaction, and there is no other kind of transaction, because D1 has none.

use std::borrow::Cow;

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Map, Value};

use crate::{
    error::{Error, Result},
    platform::Database,
};

pub type Row = Map<String, Value>;

pub struct Statement {
    pub sql: Cow<'static, str>,
    pub params: Vec<Value>,
}

/// Makes a statement: `sql!("SELECT name FROM board WHERE id = ?", id)`.
macro_rules! sql {
    ($sql:expr $(, $param:expr)* $(,)?) => {
        $crate::db::Statement { sql: ($sql).into(), params: vec![$(::serde_json::json!($param)),*] }
    };
}
pub(crate) use sql;

#[derive(Clone)]
pub struct Db {
    database: Database,
    read_only: bool,
}

impl Db {
    pub fn new(database: Database) -> Self {
        Self { database, read_only: false }
    }

    /// With `true`, the data are frozen and only reads run.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Runs all statements, or none of them if one fails.
    pub async fn batch(&self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>> {
        // All reads start with SELECT. To refuse the rest here also covers tools and GET requests that write.
        if self.read_only && !statements.iter().all(|statement| statement.sql.trim_start().starts_with("SELECT")) {
            return Err(Error::ReadOnly);
        }
        self.database.batch(statements).await
    }

    pub async fn all<T: DeserializeOwned>(&self, statement: Statement) -> Result<Vec<T>> {
        rows(self.batch(vec![statement]).await?.pop().unwrap_or_default())
    }

    pub async fn optional<T: DeserializeOwned>(&self, statement: Statement) -> Result<Option<T>> {
        Ok(self.all(statement).await?.into_iter().next())
    }

    /// Without a row, the result is `Error::NotFound`.
    pub async fn one<T: DeserializeOwned>(&self, statement: Statement) -> Result<T> {
        self.optional(statement).await?.ok_or(Error::NotFound)
    }

    pub async fn run(&self, statement: Statement) -> Result<()> {
        self.batch(vec![statement]).await.map(drop)
    }
}

pub fn rows<T: DeserializeOwned>(rows: Vec<Row>) -> Result<Vec<T>> {
    Ok(rows.into_iter().map(|row| serde_json::from_value(Value::Object(row))).collect::<Result<_, _>>()?)
}

/// SQLite has no booleans, so they come as 0 or 1.
pub fn flag<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Bool(bool),
        Number(i64),
    }
    Ok(match Flag::deserialize(deserializer)? {
        Flag::Bool(value) => value,
        Flag::Number(value) => value != 0,
    })
}

/// Reads JSON that SQLite made in a text column.
pub fn json_text<'de, D: Deserializer<'de>, T: DeserializeOwned>(deserializer: D) -> Result<T, D::Error> {
    let text = String::deserialize(deserializer)?;
    serde_json::from_str(&text).map_err(serde::de::Error::custom)
}
