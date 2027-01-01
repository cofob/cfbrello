//! cfbrello as a Cloudflare Worker. Static files come from Workers Static Assets, so only the API is here.

use axum::body::Body;
use cfbrello::{
    app::{App, State},
    config::{Config, DEFAULT_CLIENT_ID, DEFAULT_ISSUER, Google, Push},
    db::Db,
    google, notify,
    platform::{Blobs, Cache, Database, Http, Mailer, Signal},
    push, routes, with_headers,
};
use tower_service::Service;
use url::Url;
use worker::{Context, Env, HttpRequest, Result, ScheduleContext, ScheduledEvent, console_error, event};

/// Cloudflare refuses larger requests on the Free and Pro plans.
const MAX_UPLOAD_MB: u64 = 95;

#[event(start)]
fn start() {
    console_error_panic_hook::set_once();
}

#[event(fetch)]
async fn fetch(request: HttpRequest, env: Env, context: Context) -> Result<http::Response<Body>> {
    // Cloudflare sends only requests for our own hosts, so the address of the request is the public address.
    let origin = Url::parse(&request.uri().to_string())?.origin().ascii_serialization();
    let app = open(env, &origin)?;
    let changes = !matches!(*request.method(), http::Method::GET | http::Method::HEAD);
    let response = with_headers(routes(app.clone())).call(request).await?;
    if changes {
        // The answer does not wait for Google.
        context.wait_until(wake_phones(app.clone()));
        context.wait_until(sync_google(app));
    }
    Ok(response)
}

async fn wake_phones(app: App) {
    if let Err(error) = push::run(&app).await {
        console_error!("waking of phones failed: {error:?}");
    }
}

async fn sync_google(app: App) {
    if let Err(error) = google::sync(&app, None).await {
        console_error!("synchronization with Google failed: {error:?}");
    }
}

/// Archives old cards, sorts cards by date, sends mails, deletes old rows and files, and looks for changes in Google.
#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _context: ScheduleContext) {
    let result = match open(env, "https://localhost") {
        Ok(app) => {
            if let Err(error) = app.archive_expired().await {
                console_error!("archiving of old cards failed: {error:?}");
            }
            if let Err(error) = app.sort_by_date().await {
                console_error!("sorting of cards by date failed: {error:?}");
            }
            if let Err(error) = notify::run(&app).await {
                console_error!("sending of notifications failed: {error:?}");
            }
            sync_google(app.clone()).await;
            wake_phones(app.clone()).await;
            app.clean_up().await.map_err(|error| format!("{error:?}"))
        }
        Err(error) => Err(error.to_string()),
    };
    if let Err(error) = result {
        console_error!("clean-up failed: {error}");
    }
}

fn open(env: Env, origin: &str) -> Result<App> {
    let var = |name: &str| env.var(name).ok().map(|value| value.to_string()).filter(|value| !value.is_empty());
    let config = Config {
        public_url: Url::parse(&var("CFBRELLO_PUBLIC_URL").unwrap_or(origin.to_owned()))?,
        max_upload_mb: var("CFBRELLO_MAX_UPLOAD_MB").and_then(|value| value.parse().ok()).unwrap_or(MAX_UPLOAD_MB),
        oidc_issuer: var("CFBRELLO_OIDC_ISSUER").unwrap_or(DEFAULT_ISSUER.into()),
        oidc_client_id: var("CFBRELLO_OIDC_CLIENT_ID").unwrap_or(DEFAULT_CLIENT_ID.into()),
        oidc_client_secret: env.secret("CFBRELLO_OIDC_CLIENT_SECRET").ok().map(|secret| secret.to_string()),
        owner_sub: var("CFBRELLO_OWNER_SUB"),
        google: Google::new(
            var("CFBRELLO_GOOGLE_CLIENT_ID"),
            var("CFBRELLO_GOOGLE_CLIENT_SECRET"),
            var("CFBRELLO_GOOGLE_API"),
        ),
        // A wrong file must not stop the whole site.
        push: Push::new(var("CFBRELLO_FCM_SERVICE_ACCOUNT"), var("CFBRELLO_FCM_APP"), var("CFBRELLO_FCM_API"))
            .unwrap_or_else(|error| {
                console_error!("the configuration of Firebase is wrong: {error:#}");
                None
            }),
    };
    Ok(App::new(State {
        config: config.check().map_err(|error| error.to_string())?,
        db: Db::new(Database::new(env.clone())),
        blobs: Blobs::new(env.clone()),
        http: Http,
        mailer: var("CFBRELLO_MAIL_FROM").and_then(|from| Mailer::new(env.clone(), from)),
        cache: Cache::new(env),
        signal: Signal,
    }))
}
