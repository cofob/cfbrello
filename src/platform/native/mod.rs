//! A server with SQLite, and with a directory or an S3 bucket for files.

mod blobs;
mod database;
mod http;
mod mail;

use std::time::Duration;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub use blobs::{Blobs, S3};
pub use database::Database;
pub use http::Http;
pub use mail::Mailer;

pub fn log_error(message: impl std::fmt::Display) {
    tracing::error!("{message}");
}

/// Saves answers of other servers for a short time. One server has no need for it.
#[derive(Clone)]
pub struct Cache;

impl Cache {
    pub async fn get(&self, _key: &str) -> Option<String> {
        None
    }

    pub async fn put(&self, _key: &str, _value: &str, _lifetime: Duration) {}
}

/// Wakes the streams of changes at once.
#[derive(Clone)]
pub struct Signal {
    revision: watch::Sender<i64>,
    /// Ends the streams, which otherwise stay open.
    pub shutdown: CancellationToken,
}

impl Default for Signal {
    fn default() -> Self {
        Self { revision: watch::channel(0).0, shutdown: CancellationToken::new() }
    }
}

impl Signal {
    pub fn notify(&self, revision: i64) {
        self.revision.send_replace(revision);
    }

    pub fn wait_for_changes(&self, _lifetime: Duration) -> Waiter {
        Waiter { revision: self.revision.subscribe(), shutdown: self.shutdown.clone() }
    }
}

pub struct Waiter {
    revision: watch::Receiver<i64>,
    shutdown: CancellationToken,
}

impl Waiter {
    /// Waits until there can be a new change, but not longer than some seconds. False ends the stream.
    pub async fn wait(&mut self) -> bool {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(15)) => true,
            changed = self.revision.changed() => changed.is_ok(),
            () = self.shutdown.cancelled() => false,
        }
    }
}
