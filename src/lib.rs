mod api;
pub mod app;
#[cfg(not(target_arch = "wasm32"))]
mod assets;
mod auth;
pub mod config;
pub mod db;
pub mod error;
mod events;
mod fetch;
mod files;
pub mod google;
mod mcp;
pub mod notify;
mod oauth;
mod people;
pub mod platform;
mod public;
pub mod push;
mod secret;
#[cfg(not(target_arch = "wasm32"))]
pub mod server;
mod store;

use axum::{
    Router,
    extract::{DefaultBodyLimit, Request},
    http::{HeaderValue, Method, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use tower_http::set_header::SetResponseHeaderLayer;

use app::App;

/// Images only from this site: a description that a model wrote cannot send data to another server.
/// `web/public/_headers` has the same policy for Cloudflare.
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
media-src 'self' blob:; font-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'";

/// All routes without the frontend.
pub fn routes(app: App) -> Router {
    let user = middleware::from_fn_with_state(app.clone(), auth::require_user);
    let api = api::router()
        .merge(people::router())
        .merge(notify::router())
        .merge(push::router())
        .fallback(|| async { error::Error::NotFound })
        .layer(user.clone());
    let google = google::router().route_layer(user.clone());
    let files = Router::new()
        .route("/api/cards/{id}/attachments", post(files::upload).layer(DefaultBodyLimit::disable()))
        .route("/api/comments/{id}/attachments", post(files::upload_to_comment).layer(DefaultBodyLimit::disable()))
        .route("/api/attachments/{id}/{name}", get(files::download))
        .route("/api/images", post(files::upload_image).layer(DefaultBodyLimit::disable()))
        .route("/api/images/{id}", get(files::download_image))
        .route_layer(user)
        // Only the browser approves clients, so that the token of the app cannot make other tokens.
        .route(
            "/api/consent/{id}",
            get(oauth::consent)
                .post(oauth::decide)
                .route_layer(middleware::from_fn_with_state(app.clone(), auth::require_browser)),
        )
        .route("/t/{token}", get(files::ticket_download).put(files::ticket_upload).layer(DefaultBodyLimit::disable()));
    let router = Router::new()
        .nest("/api", api)
        .merge(auth::router())
        .merge(oauth::router())
        .merge(files)
        .merge(people::public_router())
        .merge(notify::public_router())
        .merge(public::router())
        .merge(google)
        .merge(mcp::router(&app))
        .route("/healthz", get(|| async { "ok" }));
    let router = if app.db.is_read_only() { router.layer(middleware::from_fn(refuse_changes)) } else { router };
    router.with_state(app)
}

/// While the data are frozen, only requests that read get through. MCP sends all its requests with POST, and the
/// MCP handler checks which tool the request calls.
async fn refuse_changes(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let changes = match *request.method() {
        Method::OPTIONS => false,
        Method::GET | Method::HEAD => matches!(
            path,
            "/auth/login" | "/auth/callback" | "/auth/google" | "/auth/google/callback" | "/oauth/authorize"
        ),
        Method::POST if path == "/mcp" => false,
        _ => true,
    };
    if changes {
        return error::Error::ReadOnly.into_response();
    }
    next.run(request).await
}

/// Adds the headers for the security of the browser, unless a route has its own.
pub fn with_headers(router: Router) -> Router {
    let header = |name, value| SetResponseHeaderLayer::if_not_present(name, HeaderValue::from_static(value));
    router
        .layer(header(header::CONTENT_SECURITY_POLICY, CSP))
        .layer(header(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(header(header::REFERRER_POLICY, "same-origin"))
}
