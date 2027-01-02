use axum::{
    Json,
    response::{IntoResponse, Response},
};
use http::{StatusCode, header};

use crate::platform::log_error;

#[derive(Debug)]
pub enum Error {
    BadRequest(String),
    Unauthorized,
    Forbidden(&'static str),
    NotFound,
    TooLarge,
    /// Another change was faster. `App::mutate` tries again.
    Conflict,
    /// The data are frozen, for example for a move to another server.
    ReadOnly,
    Internal(anyhow::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

pub fn bad<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::BadRequest(message.into()))
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRequest(message) => f.write_str(message),
            Self::Unauthorized => f.write_str("Sign in first"),
            Self::Forbidden(message) => f.write_str(message),
            Self::NotFound => f.write_str("Not found"),
            Self::TooLarge => f.write_str("The file is too large"),
            Self::Conflict => f.write_str("Another change came first. Try again."),
            Self::ReadOnly => f.write_str("The server is read-only for maintenance. Try again later."),
            Self::Internal(_) => f.write_str("Internal error"),
        }
    }
}

impl<E: Into<anyhow::Error>> From<E> for Error {
    fn from(error: E) -> Self {
        Self::Internal(error.into())
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Conflict => StatusCode::CONFLICT,
            Self::ReadOnly => StatusCode::SERVICE_UNAVAILABLE,
            Self::Internal(error) => {
                log_error(format_args!("{error:#}"));
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let body = Json(serde_json::json!({ "error": self.to_string() }));
        match self {
            Self::ReadOnly => (status, [(header::RETRY_AFTER, "600")], body).into_response(),
            _ => (status, body).into_response(),
        }
    }
}
