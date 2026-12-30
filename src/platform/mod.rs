//! What a server and Cloudflare Workers do in different ways. Both modules have the same names.

#[cfg(target_arch = "wasm32")]
mod cloudflare;
#[cfg(not(target_arch = "wasm32"))]
mod native;

#[cfg(target_arch = "wasm32")]
pub use cloudflare::*;
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

/// A download from another server.
pub struct Download {
    pub mime: Option<String>,
    pub content: futures_util::stream::BoxStream<'static, crate::error::Result<bytes::Bytes>>,
}
