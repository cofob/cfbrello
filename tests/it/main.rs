//! Tests of the complete service over HTTP: the server, or with `CFBRELLO_TEST_WORKER=1` the Cloudflare Worker.

mod api;
mod backend;
mod google;
mod mcp;
#[path = "../../examples/mock_google.rs"]
mod mock_google;
#[path = "../../examples/mock_oidc.rs"]
mod mock_oidc;
mod notices;
mod oauth;
mod people;
mod push;
mod read_only;
mod smtp;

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
    mails: smtp::Mails,
}

impl Service {
    /// Starts the service and signs in as the owner.
    async fn start() -> Self {
        Self::start_with_google().await.0
    }

    /// Also returns the Google that the service can use.
    async fn start_with_google() -> (Self, mock_google::Google) {
        let (mut service, google) = Self::prepare("owner").await;
        let answer = service.sign_in("/b/1").await;
        assert_eq!(answer.status(), 303);
        assert_eq!(answer.headers()[header::LOCATION], "/b/1");
        service.cookie = cookie(&answer, "cfbrello-session");
        (service, google)
    }

    async fn start_with_owner(owner: &str) -> Self {
        Self::prepare(owner).await.0
    }

    async fn prepare(owner: &str) -> (Self, mock_google::Google) {
        Self::prepare_mode(owner, false).await
    }

    async fn prepare_mode(owner: &str, read_only: bool) -> (Self, mock_google::Google) {
        let google = mock_google::Google::new();
        let api = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let google_api = format!("http://{}", api.local_addr().unwrap());
        tokio::spawn(google.clone().serve(api));
        let provider = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let issuer = format!("http://{}", provider.local_addr().unwrap());
        tokio::spawn(mock_oidc::serve(provider));
        let mails = smtp::Mails::default();
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let smtp = format!("smtp://{}", server.local_addr().unwrap());
        tokio::spawn(mails.clone().serve(server));
        let (url, backend) = Backend::start(&issuer, &google_api, owner, &smtp, read_only).await;
        cfbrello::server::set_up_tls();
        let http = reqwest::Client::builder().redirect(Policy::none()).build().unwrap();
        (Self { url, backend, http, cookie: String::new(), mails }, google)
    }

    /// Goes through the identity provider and returns the last answer.
    async fn sign_in(&self, return_to: &str) -> Response {
        self.sign_in_as("owner", &format!("return_to={return_to}")).await
    }

    async fn sign_in_as(&self, account: &str, query: &str) -> Response {
        let login = self.http.get(format!("{}/auth/login?{query}", self.url)).send().await.unwrap();
        let provider = self.http.get(format!("{}&account={account}", location(&login))).send().await.unwrap();
        let request = self.http.get(location(&provider)).header(header::COOKIE, cookie(&login, "cfbrello-login"));
        request.send().await.unwrap()
    }

    async fn sign_in_cookie(&self, account: &str) -> String {
        cookie(&self.sign_in_as(account, "return_to=/").await, "cfbrello-session")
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
