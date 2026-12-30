use serde_json::Value;
use worker::{Env, wasm_bindgen::JsValue};

use super::{error, local};
use crate::{
    db::{Row, Statement},
    error::{Error, Result},
};

#[derive(Clone)]
pub struct Database(Env);

impl Database {
    pub fn new(env: Env) -> Self {
        Self(env)
    }

    /// D1 runs a batch as one transaction.
    pub async fn batch(&self, statements: Vec<Statement>) -> Result<Vec<Vec<Row>>> {
        local(self.run(statements)).await.map_err(|failure| {
            let message = failure.to_string();
            if message.contains("change.revision") {
                Error::Conflict
            } else if message.contains("FOREIGN KEY constraint failed") {
                Error::NotFound
            } else {
                error(message).into()
            }
        })
    }

    async fn run(&self, statements: Vec<Statement>) -> worker::Result<Vec<Vec<Row>>> {
        let database = self.0.d1("DB")?;
        let prepare = |statement: Statement| {
            let params: Vec<JsValue> = statement.params.iter().map(param).collect();
            database.prepare(statement.sql).bind(&params)
        };
        let statements = statements.into_iter().map(prepare).collect::<worker::Result<_>>()?;
        database.batch(statements).await?.iter().map(|result| result.results()).collect()
    }
}

fn param(value: &Value) -> JsValue {
    match value {
        Value::Null => JsValue::NULL,
        Value::Bool(value) => JsValue::from_f64(f64::from(u8::from(*value))),
        Value::Number(value) => JsValue::from_f64(value.as_f64().unwrap_or_default()),
        Value::String(value) => JsValue::from_str(value),
        value => JsValue::from_str(&value.to_string()),
    }
}
