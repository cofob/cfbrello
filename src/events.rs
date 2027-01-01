//! Tells browsers and MCP clients about changes.

use std::{collections::BTreeSet, time::Duration};

use futures_util::{Stream, stream};
use serde::{Deserialize, Serialize};

use crate::{
    app::App,
    db::{flag, json_text, sql},
    platform::Waiter,
    store::{Actor, Store},
};

/// The part of a change that somebody can see. Board 0 is the own Inbox, the settings, and the list of boards.
#[derive(Clone, Debug, Serialize)]
pub struct Seen {
    pub boards: BTreeSet<i64>,
    pub cards: BTreeSet<i64>,
}

pub enum Event {
    Changed {
        revision: i64,
        change: Seen,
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
    boards: BTreeSet<i64>,
    #[serde(deserialize_with = "json_text")]
    cards: BTreeSet<i64>,
    /// Cards that do not exist anymore. Nobody can say who saw them.
    #[serde(deserialize_with = "json_text")]
    gone: BTreeSet<i64>,
    #[serde(deserialize_with = "flag")]
    own: bool,
}

impl Changed {
    /// None if this change is not for the person.
    fn seen(self) -> Option<Seen> {
        let Self { mut boards, mut cards, mut gone, own, .. } = self;
        if own {
            boards.insert(0);
        }
        if boards.is_empty() && cards.is_empty() {
            return None;
        }
        cards.append(&mut gone);
        Some(Seen { boards, cards })
    }
}

struct Watcher {
    app: App,
    store: Store,
    waiter: Waiter,
    revision: i64,
    ready: std::vec::IntoIter<Changed>,
    first: bool,
}

/// All changes after a revision, or from now on, as this actor sees them. The stream can end at any time, and then the
/// client asks again.
pub fn changes(
    app: &App,
    actor: &Actor,
    after: Option<i64>,
    lifetime: Duration,
) -> impl Stream<Item = Event> + Send + use<> {
    let app = app.clone();
    let store = app.store(actor);
    let start = async move {
        // First the waiter: a change between the two lines must not be lost.
        let waiter = app.signal.wait_for_changes(lifetime);
        let revision = match after {
            Some(revision) => revision,
            None => app.revision().await.unwrap_or_default(),
        };
        Some(Watcher { app, store, waiter, revision, ready: Vec::new().into_iter(), first: after.is_some() })
    };
    stream::unfold(Start::Later(Box::pin(start)), |state| async {
        let mut watcher = match state {
            Start::Later(start) => start.await?,
            Start::Now(watcher) => watcher,
        };
        loop {
            while let Some(changed) = watcher.ready.next() {
                let revision = changed.revision;
                let lost = revision > watcher.revision + 1;
                watcher.revision = revision;
                let event = match changed.seen() {
                    _ if lost => Event::Lost { revision },
                    Some(change) => Event::Changed { revision, change },
                    None => continue,
                };
                return Some((event, Start::Now(watcher)));
            }
            // With a known revision, there can be changes already.
            let first = std::mem::take(&mut watcher.first);
            if !first && !watcher.waiter.wait().await {
                return None;
            }
            let query = sql!(watcher.store.changes_query(), watcher.revision);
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
