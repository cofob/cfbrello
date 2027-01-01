//! The program for a server: its options, its files, and its database.

use std::{net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::Context;
use axum::{Router, http::header};
use clap::{Args, Parser, Subcommand, builder::BoolishValueParser};
use tower_http::{
    compression::{CompressionLayer, DefaultPredicate, Predicate},
    trace::TraceLayer,
};
use url::Url;

use crate::{
    app::{App, State},
    assets,
    config::{Config, DEFAULT_CLIENT_ID, DEFAULT_ISSUER, Google, Push},
    db::Db,
    google::{self, Progress},
    platform::{Blobs, Cache, Database, Http, Mailer, S3, Signal, import_d1},
    push, routes, with_headers,
};

/// A kanban board for you and your teams. The environment variables are the usual way to configure it.
#[derive(Clone, Debug, Parser)]
#[command(version, subcommand_negates_reqs = true)]
pub struct Options {
    #[command(subcommand)]
    pub command: Option<Command>,
    /// Address that browsers and MCP clients use, for example https://board.example.com
    #[arg(long, env = "CFBRELLO_PUBLIC_URL", required = true)]
    pub public_url: Option<Url>,
    #[arg(long, env = "CFBRELLO_LISTEN", default_value = "127.0.0.1:8080")]
    pub listen: SocketAddr,
    #[arg(long, env = "CFBRELLO_MAX_UPLOAD_MB", default_value_t = 100)]
    pub max_upload_mb: u64,
    /// Serve reads from an existing database, with background jobs disabled.
    #[arg(long, env = "READ_ONLY", value_parser = BoolishValueParser::new())]
    pub read_only: bool,
    #[command(flatten)]
    pub storage: StorageOptions,

    #[arg(long, env = "CFBRELLO_OIDC_ISSUER", default_value = DEFAULT_ISSUER)]
    pub oidc_issuer: String,
    #[arg(long, env = "CFBRELLO_OIDC_CLIENT_ID", default_value = DEFAULT_CLIENT_ID)]
    pub oidc_client_id: String,
    #[arg(long, env = "CFBRELLO_OIDC_CLIENT_SECRET", hide_env_values = true)]
    pub oidc_client_secret: Option<String>,
    #[arg(long, env = "CFBRELLO_OIDC_CLIENT_SECRET_FILE")]
    pub oidc_client_secret_file: Option<PathBuf>,
    /// The `sub` claim of the first administrator, who invites the others. The sign-in page of an account without
    /// access shows its value.
    #[arg(long, env = "CFBRELLO_OWNER_SUB")]
    pub owner_sub: Option<String>,

    /// OAuth client for Google Calendar and Google Tasks. Its redirect URI is <PUBLIC_URL>/auth/google/callback
    #[arg(long, env = "CFBRELLO_GOOGLE_CLIENT_ID")]
    pub google_client_id: Option<String>,
    #[arg(long, env = "CFBRELLO_GOOGLE_CLIENT_SECRET", hide_env_values = true)]
    pub google_client_secret: Option<String>,
    #[arg(long, env = "CFBRELLO_GOOGLE_CLIENT_SECRET_FILE")]
    pub google_client_secret_file: Option<PathBuf>,
    /// Another server in place of Google, for tests.
    #[arg(long, env = "CFBRELLO_GOOGLE_API", hide = true)]
    pub google_api: Option<String>,

    /// Key of a service account that can send messages with Firebase, which wake the Android app. Without it, the app
    /// looks for notifications every 15 minutes.
    #[arg(long, env = "CFBRELLO_FCM_SERVICE_ACCOUNT_FILE", requires = "fcm_app_file")]
    pub fcm_service_account_file: Option<PathBuf>,
    /// The file google-services.json of the same project
    #[arg(long, env = "CFBRELLO_FCM_APP_FILE", requires = "fcm_service_account_file")]
    pub fcm_app_file: Option<PathBuf>,
    /// Another server in place of Firebase, for tests.
    #[arg(long, env = "CFBRELLO_FCM_API", hide = true)]
    pub fcm_api: Option<String>,

    /// Server for mails: smtps://host for TLS, or smtp://host:587?tls=required for STARTTLS. Without it, people see
    /// notifications only on the site.
    #[arg(long, env = "CFBRELLO_SMTP_URL", requires = "mail_from")]
    pub smtp_url: Option<String>,
    #[arg(long, env = "CFBRELLO_SMTP_USER")]
    pub smtp_user: Option<String>,
    #[arg(long, env = "CFBRELLO_SMTP_PASSWORD", hide_env_values = true)]
    pub smtp_password: Option<String>,
    #[arg(long, env = "CFBRELLO_SMTP_PASSWORD_FILE")]
    pub smtp_password_file: Option<PathBuf>,
    /// Sender of the mails, for example "cfbrello <board@example.com>"
    #[arg(long, env = "CFBRELLO_MAIL_FROM")]
    pub mail_from: Option<String>,
}

#[derive(Clone, Debug, Subcommand)]
pub enum Command {
    /// Import a D1 SQLite file or SQL dump into a new database.
    ImportD1 { input: PathBuf, target: PathBuf },
    /// Check that the local directory or S3 bucket contains the files referenced by the database.
    CheckBlobs(StorageOptions),
}

impl Command {
    pub async fn run(self) -> anyhow::Result<()> {
        match self {
            Self::ImportD1 { input, target } => import_d1(&input, &target),
            Self::CheckBlobs(storage) => {
                set_up_tls();
                let database = storage.database();
                storage.blobs(false)?.check(&database).await
            }
        }
    }
}

#[derive(Args, Clone, Debug)]
pub struct StorageOptions {
    #[arg(long, env = "CFBRELLO_DATA_DIR", default_value = "data")]
    pub data_dir: PathBuf,
    /// Stores attachments in this S3 bucket, not in the data directory.
    #[arg(long, env = "CFBRELLO_S3_BUCKET")]
    pub s3_bucket: Option<String>,
    #[arg(long, env = "CFBRELLO_S3_ENDPOINT")]
    pub s3_endpoint: Option<String>,
    #[arg(long, env = "CFBRELLO_S3_REGION", default_value = "us-east-1")]
    pub s3_region: String,
    #[arg(long, env = "CFBRELLO_S3_ACCESS_KEY_ID")]
    pub s3_access_key_id: Option<String>,
    #[arg(long, env = "CFBRELLO_S3_SECRET_ACCESS_KEY", hide_env_values = true)]
    pub s3_secret_access_key: Option<String>,
    #[arg(long, env = "CFBRELLO_S3_SECRET_ACCESS_KEY_FILE")]
    pub s3_secret_access_key_file: Option<PathBuf>,
}

impl StorageOptions {
    fn database(&self) -> PathBuf {
        self.data_dir.join("cfbrello.db")
    }

    fn blobs(self, create: bool) -> anyhow::Result<Blobs> {
        match self.s3_bucket {
            None => {
                let path = self.data_dir.join("blobs");
                if create {
                    std::fs::create_dir_all(&path)?;
                }
                Blobs::in_directory(&path)
            }
            Some(bucket) => Blobs::in_bucket(S3 {
                bucket,
                endpoint: self.s3_endpoint,
                region: self.s3_region,
                access_key_id: self.s3_access_key_id.context("the S3 access key ID is missing")?,
                secret_access_key: secret(self.s3_secret_access_key, self.s3_secret_access_key_file)?
                    .context("the S3 secret access key is missing")?,
            }),
        }
    }
}

impl Options {
    pub fn open(self) -> anyhow::Result<App> {
        set_up_tls();
        let public_url = self.public_url.context("CFBRELLO_PUBLIC_URL is required")?;
        let database = if self.read_only {
            Database::open_read_only(&self.storage.database())?
        } else {
            std::fs::create_dir_all(&self.storage.data_dir)?;
            Database::open(&self.storage.database())?
        };
        let blobs = self.storage.blobs(!self.read_only)?;
        let mailer = match (&self.smtp_url, &self.mail_from) {
            (Some(url), Some(from)) => {
                let password = secret(self.smtp_password, self.smtp_password_file)?;
                Some(
                    Mailer::new(url, from, self.smtp_user, password)
                        .context("the configuration of the mails is wrong")?,
                )
            }
            _ => None,
        };
        let push =
            Push::new(secret(None, self.fcm_service_account_file)?, secret(None, self.fcm_app_file)?, self.fcm_api)?;
        if let Some(push) = &push {
            push::read_key(&push.account.private_key)?;
        }
        let config = Config {
            public_url,
            max_upload_mb: self.max_upload_mb,
            oidc_issuer: self.oidc_issuer,
            oidc_client_id: self.oidc_client_id,
            oidc_client_secret: secret(self.oidc_client_secret, self.oidc_client_secret_file)?,
            owner_sub: self.owner_sub,
            google: Google::new(
                self.google_client_id,
                secret(self.google_client_secret, self.google_client_secret_file)?,
                self.google_api,
            ),
            push,
        }
        .check()?;
        Ok(App::new(State {
            config,
            db: Db::new(database).read_only(self.read_only),
            blobs,
            http: Http::new()?,
            cache: Cache::default(),
            signal: Signal::default(),
            mailer,
        }))
    }
}

/// All HTTPS clients of the program need this first.
pub fn set_up_tls() {
    // The other provider needs a C toolchain that is hard to use for musl.
    #[expect(deprecated, reason = "it has no post-quantum algorithms, which is not a problem here")]
    let provider = rustls::crypto::ring::default_provider();
    // Fails only if a provider is there already, which is fine.
    let _ = provider.install_default();
}

fn secret(value: Option<String>, file: Option<PathBuf>) -> anyhow::Result<Option<String>> {
    let Some(file) = file else { return Ok(value) };
    let text = std::fs::read_to_string(&file).with_context(|| format!("cannot read {}", file.display()))?;
    Ok(Some(text.trim().to_owned()))
}

/// All routes and the frontend.
pub fn router(app: App) -> Router {
    // Files are not compressed, because their ranges must stay correct.
    let is_no_file = |_: _, _: _, headers: &http::HeaderMap, _: &_| !headers.contains_key(header::ACCEPT_RANGES);
    with_headers(routes(app).fallback(assets::serve))
        .layer(CompressionLayer::new().compress_when(DefaultPredicate::new().and(is_no_file)))
        .layer(TraceLayer::new_for_http().make_span_with(|request: &axum::extract::Request| {
            // Links contain secrets, so the log has only the first part of a path.
            let path = request.uri().path().split('/').nth(1).unwrap_or_default();
            tracing::debug_span!("request", method = %request.method(), path)
        }))
}

pub async fn clean_up(app: App) {
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            () = app.signal.shutdown.cancelled() => return,
            _ = interval.tick() => app.maintain().await,
        }
    }
}

/// Wakes phones soon after there is a new notification.
pub async fn send_pushes(app: App) {
    let mut changes = app.signal.wait_for_changes(Duration::MAX);
    while !app.signal.shutdown.is_cancelled() {
        if let Err(error) = push::run(&app).await {
            tracing::warn!("waking of phones failed: {error:?}");
        }
        if !changes.wait().await {
            return;
        }
    }
}

/// Sends changes to Google soon after they happen, and looks for changes there.
pub async fn sync_google(app: App) {
    let mut changes = app.signal.wait_for_changes(Duration::MAX);
    while !app.signal.shutdown.is_cancelled() {
        match google::sync(&app, None).await {
            Ok(Progress::More) => continue,
            Ok(_) => {}
            Err(error) => tracing::warn!("synchronization with Google failed: {error:?}"),
        }
        if !changes.wait().await {
            return;
        }
        // Several changes at once need only one synchronization.
        tokio::select! {
            () = app.signal.shutdown.cancelled() => return,
            () = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
    }
}
