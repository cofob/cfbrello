//! cfbrello as a Cloudflare Worker. Static files come from Workers Static Assets, so only the API is here.

use axum::body::Body;
use cfbrello::{
    app::{App, State},
    config::{Config, DEFAULT_CLIENT_ID, DEFAULT_ISSUER},
    db::Db,
    platform::{Blobs, Cache, Database, Http, Signal},
    routes, with_headers,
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
async fn fetch(request: HttpRequest, env: Env, _context: Context) -> Result<http::Response<Body>> {
    // Cloudflare sends only requests for our own hosts, so the address of the request is the public address.
    let origin = Url::parse(&request.uri().to_string())?.origin().ascii_serialization();
    Ok(with_headers(routes(open(env, &origin)?)).call(request).await?)
}

/// Deletes old rows and files.
#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _context: ScheduleContext) {
    let result = match open(env, "https://localhost") {
        Ok(app) => app.clean_up().await.map_err(|error| format!("{error:?}")),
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
    };
    Ok(App::new(State {
        config: config.check().map_err(|error| error.to_string())?,
        db: Db::new(Database::new(env.clone())),
        blobs: Blobs::new(env.clone()),
        http: Http,
        cache: Cache::new(env),
        signal: Signal,
    }))
}
