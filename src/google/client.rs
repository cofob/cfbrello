//! Requests to Google.

use std::collections::HashMap;

use http::{Method, header};
use serde::Deserialize;
use serde_json::Value;
use url::{Url, form_urlencoded};

use crate::{
    app::App,
    config::Google,
    error::{Result, bad},
    platform::log_error,
};

#[derive(Clone, Copy)]
pub enum Service {
    SignIn,
    Token,
    Revoke,
    Calendar,
    Tasks,
}

impl Google {
    pub fn url(&self, service: Service, path: &[&str], query: &[(&str, &str)]) -> Url {
        let (address, name) = match service {
            Service::SignIn => ("https://accounts.google.com/o/oauth2/v2/auth", "auth"),
            Service::Token => ("https://oauth2.googleapis.com/token", "token"),
            Service::Revoke => ("https://oauth2.googleapis.com/revoke", "revoke"),
            Service::Calendar => ("https://www.googleapis.com/calendar/v3", "calendar"),
            Service::Tasks => ("https://tasks.googleapis.com/tasks/v1", "tasks"),
        };
        let address = self.api.as_ref().map_or(address.to_owned(), |api| format!("{api}/{name}"));
        let mut url = Url::parse(&address).expect("the address is a URL");
        url.path_segments_mut().expect("the address has a path").extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        url
    }
}

#[derive(Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub scope: String,
}

/// An answer that is not always good: the caller knows what 404, 409, and 410 mean.
pub struct Answer {
    pub status: u16,
    pub body: Value,
}

impl Answer {
    pub fn good(self) -> Result<Value> {
        match self.status {
            200..300 => Ok(self.body),
            status => bad(format!("Google answered with status {status}: {}", message(&self.body))),
        }
    }

    pub fn is_gone(&self) -> bool {
        matches!(self.status, 404 | 410)
    }
}

fn message(body: &Value) -> &str {
    let error = &body["error"];
    error["message"].as_str().or(body["error_description"].as_str()).or(error.as_str()).unwrap_or("no reason")
}

/// The integration, if the configuration has it.
pub fn config(app: &App) -> Result<&Google> {
    match &app.config.google {
        Some(google) => Ok(google),
        None => bad("Google is not configured"),
    }
}

async fn send(app: &App, method: Method, url: Url, kind: &str, token: &str, body: Vec<u8>) -> Result<Answer> {
    let mut request = http::Request::builder().method(method).uri(url.as_str()).header(header::CONTENT_TYPE, kind);
    if !token.is_empty() {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = match app.http.send(request.body(body)?).await {
        Ok(response) => response,
        Err(error) => {
            log_error(format_args!("cannot reach Google: {error:#}"));
            return bad("Google does not answer");
        }
    };
    let status = response.status().as_u16();
    Ok(Answer { status, body: serde_json::from_slice(response.body()).unwrap_or_default() })
}

pub async fn post_form(app: &App, service: Service, fields: &[(&str, &str)]) -> Result<Answer> {
    let form = form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish();
    let url = config(app)?.url(service, &[], &[]);
    send(app, Method::POST, url, "application/x-www-form-urlencoded", "", form.into_bytes()).await
}

/// Gets tokens for a code or for a refresh token. None means that Google does not accept it anymore.
pub async fn tokens(app: &App, grant: &str, fields: &[(&str, &str)]) -> Result<Option<Tokens>> {
    let google = config(app)?;
    let mut form: HashMap<_, _> = fields.iter().copied().collect();
    form.extend([("grant_type", grant), ("client_id", &google.client_id), ("client_secret", &google.client_secret)]);
    let answer = post_form(app, Service::Token, &form.into_iter().collect::<Vec<_>>()).await?;
    if answer.body["error"] == "invalid_grant" {
        return Ok(None);
    }
    Ok(Some(serde_json::from_value(answer.good()?)?))
}

pub struct Client<'a> {
    app: &'a App,
    token: String,
}

impl<'a> Client<'a> {
    pub fn new(app: &'a App, token: String) -> Self {
        Self { app, token }
    }

    /// Problems that all requests would have are errors: no permission, too many requests, or a broken server.
    pub async fn send(
        &self,
        method: Method,
        service: Service,
        path: &[&str],
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Answer> {
        let url = config(self.app)?.url(service, path, query);
        let body = body.map(|body| body.to_string().into_bytes()).unwrap_or_default();
        let answer = send(self.app, method, url, "application/json", &self.token, body).await?;
        match answer.status {
            401 | 403 | 429 | 500.. => answer.good().map(|body| Answer { status: 200, body }),
            _ => Ok(answer),
        }
    }

    pub async fn get(&self, service: Service, path: &[&str], query: &[(&str, &str)]) -> Result<Answer> {
        self.send(Method::GET, service, path, query, None).await
    }
}
