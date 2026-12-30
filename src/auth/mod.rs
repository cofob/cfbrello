//! Sign-in of the owner with OpenID Connect, and the browser session after it.

mod oidc;
mod session;

use axum::{Router, routing::get};

use crate::app::App;

pub use session::{cookie, is_owner, require_browser, require_owner, set_cookie};

pub fn router() -> Router<App> {
    Router::new()
        .route("/auth/login", get(oidc::login))
        .route("/auth/callback", get(oidc::callback))
        .route("/auth/logout", axum::routing::post(session::logout))
}
