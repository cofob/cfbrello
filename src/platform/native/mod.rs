//! A server with SQLite, and with a directory or an S3 bucket for files.

mod blobs;
mod database;
mod http;
mod import;
mod mail;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

pub use blobs::{Blobs, S3};
pub use database::Database;
pub use http::Http;
pub use import::import_d1;
pub use mail::Mailer;

pub fn log_error(message: impl std::fmt::Display) {
    tracing::error!("{message}");
}

type Documents = HashMap<String, (Instant, String)>;

/// Saves answers of other servers for a short time.
#[derive(Clone, Default)]
pub struct Cache(Arc<Mutex<Documents>>);

impl Cache {
    pub async fn get(&self, key: &str) -> Option<String> {
        let cache = self.0.lock().unwrap();
        let (expires, value) = cache.get(key)?;
        (*expires > Instant::now()).then(|| value.clone())
    }

    pub async fn put(&self, key: &str, value: &str, lifetime: Duration) {
        if value.len() > 1024 * 1024 {
            return;
        }
        let now = Instant::now();
        let mut cache = self.0.lock().unwrap();
        cache.retain(|_, (expires, _)| *expires > now);
        if cache.len() >= 128
            && !cache.contains_key(key)
            && let Some(oldest) = cache.iter().min_by_key(|(_, (expires, _))| expires).map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
        cache.insert(key.to_owned(), (now + lifetime, value.to_owned()));
    }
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
            biased;
            () = self.shutdown.cancelled() => false,
            () = tokio::time::sleep(Duration::from_secs(15)) => true,
            changed = self.revision.changed() => changed.is_ok(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cache_shares_documents_and_ignores_expired_entries() {
        let cache = Cache::default();
        let other = cache.clone();
        cache.put("metadata", "value", Duration::from_secs(300)).await;
        assert_eq!(other.get("metadata").await.as_deref(), Some("value"));
        cache.put("metadata", "expired", Duration::ZERO).await;
        assert_eq!(other.get("metadata").await, None);
    }
}
