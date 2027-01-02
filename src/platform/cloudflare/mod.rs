//! Cloudflare Workers: D1 for data, R2 for files, and KV for answers of other servers.

mod blobs;
mod database;
mod http;
mod mail;

use std::time::Duration;

use worker::{Delay, Env, send::SendFuture};

pub use blobs::Blobs;
pub use database::Database;
pub use http::Http;
pub use mail::Mailer;

/// Time between two looks at the database.
const INTERVAL: Duration = Duration::from_secs(2);

pub fn log_error(message: impl std::fmt::Display) {
    worker::console_error!("{message}");
}

/// Futures of JavaScript stay on their thread, but a Worker has only one.
fn local<F: Future>(future: F) -> SendFuture<F> {
    SendFuture::new(future)
}

fn error(error: impl std::fmt::Display) -> anyhow::Error {
    anyhow::anyhow!("{error}")
}

/// Saves answers of other servers for a short time. Without it, everything still works.
#[derive(Clone)]
pub struct Cache {
    env: Env,
    read_only: bool,
}

impl Cache {
    pub fn new(env: Env, read_only: bool) -> Self {
        Self { env, read_only }
    }

    pub async fn get(&self, key: &str) -> Option<String> {
        local(async { self.env.kv("CACHE").ok()?.get(&short(key)).text().await.ok()? }).await
    }

    pub async fn put(&self, key: &str, value: &str, lifetime: Duration) {
        if self.read_only {
            return;
        }
        let result = local(async {
            let entry = self.env.kv("CACHE").map_err(error)?.put(&short(key), value).map_err(error)?;
            entry.expiration_ttl(lifetime.as_secs()).execute().await.map_err(error)
        });
        if let Err(error) = result.await {
            log_error(format_args!("cannot write to KV: {error}"));
        }
    }
}

/// A key of KV has at most 512 bytes, but a URL can be longer.
fn short(key: &str) -> String {
    crate::secret::hash(key)
}

/// Workers cannot wake each other, so streams of changes look at the database again and again.
#[derive(Clone, Default)]
pub struct Signal;

impl Signal {
    pub fn notify(&self, _revision: i64) {}

    pub fn wait_for_changes(&self, lifetime: Duration) -> Waiter {
        Waiter { rest: lifetime.as_secs() / INTERVAL.as_secs() }
    }
}

pub struct Waiter {
    rest: u64,
}

impl Waiter {
    /// Waits until there can be a new change. False ends the stream, and then the client opens a new one.
    pub async fn wait(&mut self) -> bool {
        if self.rest == 0 {
            return false;
        }
        self.rest -= 1;
        local(Delay::from(INTERVAL)).await;
        true
    }
}
