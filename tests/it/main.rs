//! Tests of the complete service over HTTP: the server, or with `CFBRELLO_TEST_WORKER=1` the Cloudflare Worker.

mod api;
mod backend;
mod mcp;
#[path = "../../examples/mock_oidc.rs"]
mod mock_oidc;
mod oauth;

use backend::Backend;
use reqwest::{Method, RequestBuilder, Response, header, redirect::Policy};
use serde_json::Value;
use tokio::net::TcpListener;

/// A running service with its own data and its own identity provider.
struct Service {
    url: String,
    backend: Backend,
    http: reqwest::Client,
    cookie: String,
}

impl Service {
    /// Starts the service and signs in as the owner.
    async fn start() -> Self {
        let mut service = Self::start_with_owner("owner").await;
        let answer = service.sign_in("/b/1").await;
        assert_eq!(answer.status(), 303);
        assert_eq!(answer.headers()[header::LOCATION], "/b/1");
        service.cookie = cookie(&answer, "cfbrello-session");
        service
    }

    async fn start_with_owner(owner: &str) -> Self {
        let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}", provider.local_addr().unwrap());
        tokio::spawn(mock_oidc::serve(provider));
        let (url, backend) = Backend::start(&issuer, owner).await;
        cfbrello::server::set_up_tls();
        let http = reqwest::Client::builder().redirect(Policy::none()).build().unwrap();
        Self { url, backend, http, cookie: String::new() }
    }

    /// Goes through the identity provider and returns the last answer.
    async fn sign_in(&self, return_to: &str) -> Response {
        let login = self.http.get(format!("{}/auth/login?return_to={return_to}", self.url)).send().await.unwrap();
        let provider = self.http.get(location(&login)).send().await.unwrap();
        let request = self.http.get(location(&provider)).header(header::COOKIE, cookie(&login, "cfbrello-login"));
        request.send().await.unwrap()
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.url))
            .header(header::COOKIE, &self.cookie)
            .header(header::ORIGIN, &self.url)
    }

    async fn get(&self, path: &str) -> Value {
        json(self.request(Method::GET, path).send().await.unwrap()).await
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        json(self.request(Method::POST, path).json(&body).send().await.unwrap()).await
    }

    /// Creates a card in the Inbox and returns its ID.
    async fn card(&self, title: &str) -> i64 {
        self.post("/api/cards", serde_json::json!({ "list_id": 1, "title": title })).await["id"].as_i64().unwrap()
    }
}

async fn json(response: Response) -> Value {
    let status = response.status();
    let text = response.text().await.unwrap();
    assert!(status.is_success(), "{status}: {text}");
    serde_json::from_str(&text).unwrap()
}

fn location(response: &Response) -> &str {
    response.headers().get(header::LOCATION).expect("the answer is a redirect").to_str().unwrap()
}

fn cookie(response: &Response, name: &str) -> String {
    let mut cookies = response.headers().get_all(header::SET_COOKIE).iter().map(|value| value.to_str().unwrap());
    let cookie = cookies.find(|cookie| cookie.starts_with(name)).expect("the answer sets the cookie");
    cookie.split(';').next().unwrap().to_owned()
}
