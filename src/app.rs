use std::{ops::Deref, sync::Arc, time::Duration};

use axum::extract::FromRequestParts;
use bytes::Bytes;
use futures_util::{Stream, TryStreamExt};
use http::request::Parts;
use serde::Deserialize;
use serde_json::json;

use crate::{
    config::Config,
    db::{Db, sql},
    error::{Error, Result, bad},
    notify,
    platform::{Blobs, Cache, Http, Mailer, Signal, log_error},
    secret,
    store::{Actor, Attachment, FilePlace, Image, NewBlob, Store},
};

/// The name for changes that a rule makes after some time.
const AUTO: &str = "auto";
const DAY: i64 = 24 * 60 * 60;

pub struct State {
    pub config: Config,
    pub db: Db,
    pub blobs: Blobs,
    pub http: Http,
    pub cache: Cache,
    pub signal: Signal,
    /// None if the configuration has nothing for mails.
    pub mailer: Option<Mailer>,
}

#[derive(Clone)]
pub struct App(Arc<State>);

impl Deref for App {
    type Target = State;
    fn deref(&self) -> &State {
        &self.0
    }
}

/// The hash of the header `Idempotency-Key` and the path. The app sends it, so that it can repeat a request.
#[derive(Default)]
pub struct RequestKey(Option<String>);

impl RequestKey {
    /// Two people can have the same key. The app of the first person can still repeat requests from the time when there
    /// was only one.
    fn of(&self, actor: &Actor) -> Option<String> {
        let key = self.0.as_ref()?;
        Some(match actor.id() {
            Some(1) | None => key.clone(),
            Some(id) => secret::hash(&format!("{id} {key}")),
        })
    }
}

impl<S: Sync> FromRequestParts<S> for RequestKey {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self> {
        let key = parts.headers.get("idempotency-key").and_then(|key| key.to_str().ok());
        Ok(Self(key.map(|key| secret::hash(&format!("{} {key}", parts.uri.path())))))
    }
}

#[derive(Deserialize)]
struct Revision {
    revision: i64,
}

impl App {
    pub fn new(state: State) -> Self {
        Self(Arc::new(state))
    }

    /// For reads. They return only what this actor can see.
    pub fn store(&self, actor: &Actor) -> Store {
        Store::new(self.db.clone(), actor)
    }

    fn system(&self) -> Store {
        self.store(&Actor::system(AUTO))
    }

    pub async fn revision(&self) -> Result<i64> {
        let query = sql!("SELECT coalesce(max(revision), 0) AS revision FROM change");
        Ok(self.db.one::<Revision>(query).await?.revision)
    }

    /// Changes the boards in one transaction. If another change comes between the reads and the writes of `change`,
    /// nothing is stored, and `change` runs again.
    pub async fn mutate<T, F>(&self, actor: impl Into<Actor>, change: impl Fn(Store) -> F) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        let actor = actor.into();
        let mut attempts = 0;
        loop {
            let revision = self.revision().await? + 1;
            let store = Store::new(self.db.clone(), &actor);
            let value = change(store.clone()).await?;
            let (writes, changed) = store.finish();
            let mut statements =
                vec![sql!("INSERT INTO change (revision, data) VALUES (?, ?)", revision, json!(changed).to_string())];
            statements.extend(writes);
            match self.db.batch(statements).await {
                Err(Error::Conflict) if attempts < 5 => attempts += 1,
                result => {
                    result?;
                    self.signal.notify(revision);
                    return Ok(value);
                }
            }
        }
    }

    /// Creates a row and returns its ID. A second request with the same key creates nothing.
    pub async fn create<F>(&self, actor: impl Into<Actor>, key: &RequestKey, change: impl Fn(Store) -> F) -> Result<i64>
    where
        F: Future<Output = Result<i64>>,
    {
        let actor = actor.into();
        let Some(key) = &key.of(&actor) else { return self.mutate(actor, change).await };
        if let Some(id) = self.store(&actor).request(key).await? {
            return Ok(id);
        }
        self.mutate(actor, async |store| {
            // Two requests can come at the same moment. The slower one fails and gets here again.
            if let Some(id) = store.request(key).await? {
                return Ok(id);
            }
            let id = change(store.clone()).await?;
            store.save_request(key, id);
            Ok(id)
        })
        .await
    }

    /// Stores a file and adds it to a card or to a comment.
    pub async fn attach(
        &self,
        actor: impl Into<Actor>,
        key: &RequestKey,
        place: FilePlace,
        name: &str,
        mime: Option<&str>,
        content: impl Stream<Item = Result<Bytes>> + Send,
    ) -> Result<Attachment> {
        let actor = actor.into();
        let store = self.store(&actor);
        store.check_place(place).await?;
        if let Some(key) = &key.of(&actor)
            && let Some(id) = store.request(key).await?
        {
            // Some clients read the answer only after they sent the whole file.
            let mut content = std::pin::pin!(content);
            while content.try_next().await?.is_some() {}
            return store.attachment(id).await;
        }
        let name = file_name(name);
        let mime = file_type(&name, mime);
        let blob = self.store_blob(mime, content).await?;
        let id = self.create(&actor, key, async |store| store.add_attachment(place, &name, &blob).await).await?;
        store.attachment(id).await
    }

    /// Stores a picture for backgrounds.
    pub async fn add_image(
        &self,
        actor: &Actor,
        name: &str,
        content: impl Stream<Item = Result<Bytes>> + Send,
    ) -> Result<Image> {
        let name = file_name(name);
        let mime = file_type(&name, None);
        if !is_picture(&mime) {
            return bad("The background must be a PNG, JPEG, GIF, WebP, or AVIF image");
        }
        let blob = self.store_blob(mime, content).await?;
        let id = self.mutate(actor, async |store| store.add_image(&name, &blob).await).await?;
        self.store(actor).image(id).await
    }

    /// Until a row uses the blob, it is on the list of blobs to delete.
    async fn store_blob(&self, mime: String, content: impl Stream<Item = Result<Bytes>> + Send) -> Result<NewBlob> {
        let key = secret::random();
        self.db.run(sql!("INSERT INTO dead_blob (key, delete_after) VALUES (?, unixepoch() + ?)", key, DAY)).await?;
        let size = self.blobs.put(&key, content, self.config.max_upload()).await? as i64;
        Ok(NewBlob { key, mime, size })
    }

    pub async fn maintain(&self) {
        if self.db.is_read_only() {
            return;
        }
        if let Err(error) = self.archive_expired().await {
            log_error(format_args!("archiving of old cards failed: {error:?}"));
        }
        if let Err(error) = self.sort_by_date().await {
            log_error(format_args!("sorting of cards by date failed: {error:?}"));
        }
        if let Err(error) = notify::run(self).await {
            log_error(format_args!("sending of notifications failed: {error:?}"));
        }
        if let Err(error) = self.clean_up().await {
            log_error(format_args!("clean-up failed: {error:?}"));
        }
    }

    /// Archives cards that are in their list for longer than the list wants.
    pub async fn archive_expired(&self) -> Result<()> {
        // Each change has a revision, also an empty one, so without such cards there is no change.
        if self.system().expired_cards().await?.is_empty() {
            return Ok(());
        }
        self.mutate(Actor::system(AUTO), async |store| store.archive_expired().await).await
    }

    /// Moves cards whose day came closer to the lists for these days.
    pub async fn sort_by_date(&self) -> Result<()> {
        if !self.system().has_closer_cards().await? {
            return Ok(());
        }
        self.mutate(Actor::system(AUTO), async |store| store.sort_by_date().await).await
    }

    /// Deletes blobs that nothing uses, and rows that are too old.
    pub async fn clean_up(&self) -> Result<()> {
        #[derive(Deserialize)]
        struct Dead {
            key: String,
        }
        let old = |table: &str| sql!(format!("DELETE FROM {table} WHERE expires_at < unixepoch()"));
        let mut statements: Vec<_> =
            ["session", "login_flow", "ticket", "oauth_request", "oauth_code", "oauth_token"].map(old).into();
        statements.extend([
            sql!(
                "DELETE FROM oauth_grant WHERE NOT EXISTS (SELECT 1 FROM oauth_token WHERE grant_id = oauth_grant.id)
                AND NOT EXISTS (SELECT 1 FROM oauth_code WHERE grant_id = oauth_grant.id)"
            ),
            sql!(
                "DELETE FROM oauth_client WHERE created_at < unixepoch() - 86400
                AND NOT EXISTS (SELECT 1 FROM oauth_grant WHERE client_id = oauth_client.id)"
            ),
            sql!("DELETE FROM request WHERE created_at < unixepoch() - 30 * 86400"),
            sql!("DELETE FROM invitation WHERE expires_at < unixepoch() AND created_at < unixepoch() - 86400"),
            // A mail is only for news, also if the mails were off for some time.
            sql!("UPDATE notification SET mail_after = NULL WHERE mail_after < unixepoch() - 86400"),
            sql!("DELETE FROM notification WHERE created_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-90 days')"),
            // The newest revision stays, because the next one follows it. An app that was offline asks for the others.
            sql!(
                "DELETE FROM change WHERE created_at < unixepoch() - 7 * 86400
                AND revision < (SELECT max(revision) FROM change)"
            ),
        ]);
        self.db.batch(statements).await?;
        let dead: Vec<Dead> =
            self.db.all(sql!("SELECT key FROM dead_blob WHERE delete_after <= unixepoch() LIMIT 400")).await?;
        for Dead { key } in dead {
            self.blobs.delete(&key).await?;
            self.db.run(sql!("DELETE FROM dead_blob WHERE key = ?", key)).await?;
        }
        Ok(())
    }

    /// A stream of changes ends after this time on platforms where a long stream is expensive.
    pub const STREAM: Duration = Duration::from_secs(55);
}

/// The type from the extension of the name, or the type that the client gave.
fn file_type(name: &str, given: Option<&str>) -> String {
    mime_guess::from_path(name)
        .first_raw()
        .or(given.map(|mime| mime.split(';').next().unwrap_or_default().trim()))
        .filter(|mime| mime.contains('/'))
        .unwrap_or("application/octet-stream")
        .to_owned()
}

/// Picture types that cannot contain scripts.
pub fn is_picture(mime: &str) -> bool {
    matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/avif")
}

/// The last part of a path, without control characters.
fn file_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = name.chars().filter(|c| !c.is_control()).take(200).collect();
    if name.trim().is_empty() { "file".into() } else { name.trim().into() }
}
