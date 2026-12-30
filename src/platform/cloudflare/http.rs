use std::time::Duration;

use bytes::Bytes;
use futures_util::{Stream, StreamExt, future::Either, stream};
use url::Url;
use worker::{
    AbortController, AbortSignal, ByteStream, Delay, Fetch, Headers, Method, Request, RequestInit, RequestRedirect,
    Response, send::SendWrapper,
};

use super::{error, local};
use crate::{
    error::{Error, Result, bad},
    platform::Download,
};

/// Requests to other servers. A Worker cannot reach private networks.
#[derive(Clone)]
pub struct Http;

impl Http {
    /// Sends a request to the identity provider.
    pub async fn send(&self, request: http::Request<Vec<u8>>) -> anyhow::Result<http::Response<Vec<u8>>> {
        local(async {
            let (parts, body) = request.into_parts();
            let mut init = RequestInit::new();
            init.with_method(Method::from(parts.method.to_string()))
                .with_headers(Headers::from(&parts.headers))
                .with_redirect(RequestRedirect::Manual);
            if !body.is_empty() {
                init.with_body(Some(worker::js_sys::Uint8Array::from(&*body).into()));
            }
            let request = Request::new_with_init(&parts.uri.to_string(), &init).map_err(error)?;
            let mut response = fetch(request, Duration::from_secs(10)).await?;
            let mut builder = http::Response::builder().status(response.status_code());
            for (name, value) in response.headers() {
                builder = builder.header(name, value);
            }
            Ok(builder.body(response.bytes().await.map_err(error)?)?)
        })
        .await
    }

    pub async fn download(&self, url: &Url, timeout: Duration) -> Result<Download> {
        local(async {
            let mut init = RequestInit::new();
            init.with_redirect(RequestRedirect::Manual);
            let request = Request::new_with_init(url.as_str(), &init).map_err(error)?;
            let mut response = match fetch(request, timeout).await {
                Ok(response) if (200..300).contains(&response.status_code()) => response,
                Ok(response) => return bad(format!("{url} answered with status {}", response.status_code())),
                Err(error) => {
                    worker::console_log!("cannot load {url}: {error}");
                    return bad(format!("Cannot load {url}"));
                }
            };
            let mime = response.headers().get("content-type").ok().flatten();
            let content = send_stream(response.stream().map_err(error)?);
            Ok(Download { mime, content: content.boxed() })
        })
        .await
    }
}

/// Waits for the first bytes of an answer, but not longer than `timeout`.
async fn fetch(request: Request, timeout: Duration) -> anyhow::Result<Response> {
    let controller = AbortController::default();
    let signal: AbortSignal = controller.signal();
    let request = Fetch::Request(request);
    let answer = std::pin::pin!(request.send_with_signal(&signal));
    match futures_util::future::select(answer, Delay::from(timeout)).await {
        Either::Left((response, _)) => response.map_err(error),
        Either::Right(_) => {
            controller.abort();
            anyhow::bail!("no answer in {} seconds", timeout.as_secs())
        }
    }
}

/// Makes a stream of JavaScript usable where the type system asks for threads.
pub fn send_stream(content: ByteStream) -> impl Stream<Item = Result<Bytes>> + Send + 'static {
    stream::unfold(SendWrapper(content), |mut content| {
        local(async move {
            let chunk = content.0.next().await?;
            let chunk =
                chunk.map(Bytes::from).map_err(|error| Error::BadRequest(format!("The download stopped: {error}")));
            Some((chunk, content))
        })
    })
}
