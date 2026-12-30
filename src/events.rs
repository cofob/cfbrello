//! Tells browsers and MCP clients about changes.

use std::time::Duration;

use futures_util::{Stream, stream};
use serde::Deserialize;

use crate::{
    app::App,
    db::{json_text, sql},
    platform::Waiter,
    store::Change,
};

pub enum Event {
    Changed {
        revision: i64,
        change: Change,
    },
    /// Some changes are not known anymore, so the client must load everything again.
    Lost {
        revision: i64,
    },
    /// Nothing happened for some time. A message to the client keeps the connection open.
    Idle,
}

#[derive(Deserialize)]
struct Changed {
    revision: i64,
    #[serde(deserialize_with = "json_text")]
    data: Change,
}

struct Watcher {
    app: App,
    waiter: Waiter,
    revision: i64,
    ready: std::vec::IntoIter<Changed>,
    first: bool,
}

/// All changes after a revision, or from now on. The stream can end at any time, and then the client asks again.
pub fn changes(app: &App, after: Option<i64>, lifetime: Duration) -> impl Stream<Item = Event> + Send + use<> {
    let app = app.clone();
    let start = async move {
        // First the waiter: a change between the two lines must not be lost.
        let waiter = app.signal.wait_for_changes(lifetime);
        let revision = match after {
            Some(revision) => revision,
            None => app.revision().await.unwrap_or_default(),
        };
        Some(Watcher { app, waiter, revision, ready: Vec::new().into_iter(), first: after.is_some() })
    };
    stream::unfold(Start::Later(Box::pin(start)), |state| async {
        let mut watcher = match state {
            Start::Later(start) => start.await?,
            Start::Now(watcher) => watcher,
        };
        loop {
            if let Some(Changed { revision, data }) = watcher.ready.next() {
                let lost = revision > watcher.revision + 1;
                watcher.revision = revision;
                let event = if lost { Event::Lost { revision } } else { Event::Changed { revision, change: data } };
                return Some((event, Start::Now(watcher)));
            }
            // With a known revision, there can be changes already.
            let first = std::mem::take(&mut watcher.first);
            if !first && !watcher.waiter.wait().await {
                return None;
            }
            let query =
                sql!("SELECT revision, data FROM change WHERE revision > ? ORDER BY revision", watcher.revision);
            watcher.ready = watcher.app.db.all::<Changed>(query).await.ok()?.into_iter();
            if watcher.ready.len() == 0 && !first {
                return Some((Event::Idle, Start::Now(watcher)));
            }
        }
    })
}

type StartFuture = std::pin::Pin<Box<dyn Future<Output = Option<Watcher>> + Send>>;

enum Start {
    Later(StartFuture),
    Now(Watcher),
}
