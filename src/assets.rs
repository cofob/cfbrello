use axum::response::{IntoResponse, Response};
use http::{HeaderValue, StatusCode, Uri, header};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "web/dist"]
struct Assets;

/// Sends a file of the frontend, or its page for all other paths.
pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    // Cloudflare also shows this page without the extension.
    let path = if path == "privacy" { "privacy.html" } else { path };
    let (path, file) = match Assets::get(path) {
        Some(file) => (path, file),
        // A missing script must not look like a page.
        None if path.starts_with("assets/") => return StatusCode::NOT_FOUND.into_response(),
        None => match Assets::get("index.html") {
            Some(file) => ("index.html", file),
            None => return (StatusCode::NOT_FOUND, "The frontend is not in this build.").into_response(),
        },
    };
    let mime = match path.ends_with(".webmanifest") {
        true => "application/manifest+json",
        false => mime_guess::from_path(path).first_raw().unwrap_or("application/octet-stream"),
    };
    // The names in assets/ contain a hash of the content.
    let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    let mut response = ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache)], file.data).into_response();
    // These addresses are secrets, so no search engine may show them. `web/public/_headers` has the same for Cloudflare.
    if ["/p/", "/invite/"].iter().any(|secret| uri.path().starts_with(secret)) {
        response.headers_mut().insert("x-robots-tag", HeaderValue::from_static("noindex"));
    }
    response
}
