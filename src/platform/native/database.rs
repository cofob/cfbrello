use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use rusqlite::{Connection, OpenFlags, ffi, params_from_iter, types::ValueRef};
use serde_json::Value;

use crate::{
    db::{Row, Statement},
    error::{Error, Result},
};

macro_rules! migration {
    ($name:literal) => {
        ($name, include_str!(concat!("../../../migrations/", $name)))
    };
}

pub(super) const MIGRATIONS: &[(&str, &str)] = &[
    migration!("001_init.sql"),
    migration!("002_appearance.sql"),
    migration!("003_changes.sql"),
    migration!("004_rules.sql"),
    migration!("005_google.sql"),
    migration!("006_app.sql"),
    migration!("007_archive.sql"),
    migration!("008_card_numbers.sql"),
    migration!("009_sort.sql"),
    migration!("010_calendar.sql"),
    migration!("011_users.sql"),
];

/// One connection is enough for some teams.
#[derive(Clone)]
pub struct Database(Arc<Mutex<Connection>>);

impl Database {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;")?;
        let version: usize = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        anyhow::ensure!(version <= MIGRATIONS.len(), "the database is from a newer version");
        for (index, (_, migration)) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = conn.transaction()?;
            tx.execute_batch(migration)?;
            tx.pragma_update(None, "user_version", index + 1)?;
            tx.commit()?;
        }
        Ok(Self(Arc::new(Mutex::new(conn))))
    }

    pub fn open_read_only(path: &Path) -> anyhow::Result<Self> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: usize = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        anyhow::ensure!(version == MIGRATIONS.len(), "read-only mode requires a database on the current migration");
        Ok(Self(Arc::new(Mutex::new(conn))))
    }

    pub async fn batch(&self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>> {
        let conn = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let tx = conn.transaction()?;
            let rows = statements.into_iter().map(|statement| run(&tx, statement)).collect::<Result<_, _>>()?;
            tx.commit()?;
            Ok(rows)
        })
        .await?
        .map_err(error)
    }
}

fn run(conn: &Connection, statement: Statement) -> rusqlite::Result<Vec<Row>> {
    let mut query = conn.prepare_cached(&statement.sql)?;
    let names: Vec<String> = query.column_names().map(str::to_owned).collect();
    let params = params_from_iter(statement.params.into_iter().map(param));
    let mut rows = query.query(params)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let values = names.iter().enumerate().map(|(index, name)| Ok((name.clone(), value(row.get_ref(index)?))));
        result.push(values.collect::<rusqlite::Result<_>>()?);
    }
    Ok(result)
}

fn param(value: Value) -> rusqlite::types::Value {
    match value {
        Value::Null => rusqlite::types::Value::Null,
        Value::Bool(value) => i64::from(value).into(),
        Value::Number(value) => match value.as_i64() {
            Some(value) => value.into(),
            None => value.as_f64().unwrap_or_default().into(),
        },
        Value::String(value) => value.into(),
        value => value.to_string().into(),
    }
}

fn value(value: ValueRef) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(value) => value.into(),
        ValueRef::Real(value) => value.into(),
        ValueRef::Text(value) | ValueRef::Blob(value) => String::from_utf8_lossy(value).into(),
    }
}

fn error(error: rusqlite::Error) -> Error {
    if let rusqlite::Error::SqliteFailure(failure, message) = &error {
        let message = message.as_deref().unwrap_or_default();
        match failure.extended_code.get() {
            ffi::SQLITE_CONSTRAINT_FOREIGNKEY => return Error::NotFound,
            ffi::SQLITE_CONSTRAINT_PRIMARYKEY | ffi::SQLITE_CONSTRAINT_ROWID if message.contains("change.revision") => {
                return Error::Conflict;
            }
            _ => {}
        }
    }
    error.into()
}
