use std::time::Duration;

use anyhow::{Context, anyhow};
use axum::{
    extract::{Query, State},
    response::{IntoResponse, Redirect, Response},
};
use http::{HeaderMap, Method, StatusCode, header};
use openidconnect::{
    AuthenticationFlow, AuthorizationCode, ClientId, ClientSecret, CsrfToken, EndpointMaybeSet, EndpointNotSet,
    EndpointSet, HttpRequest, HttpResponse, IssuerUrl, Nonce, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, Scope,
    TokenResponse,
    core::{CoreClient, CoreProviderMetadata, CoreResponseType},
};
use serde::Deserialize;

use super::session;
use crate::{
    app::App,
    db::sql,
    error::{Error, Result, bad},
    secret,
    store::{Actor, Identity, is_address},
};

const LOGIN_SECONDS: i64 = 10 * 60;

type Client =
    CoreClient<EndpointSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointMaybeSet, EndpointMaybeSet>;

#[derive(Debug, thiserror::Error)]
#[error("{0:#}")]
struct HttpError(anyhow::Error);

/// The metadata and the keys of the provider can come from the cache.
async fn send(app: App, request: HttpRequest) -> Result<HttpResponse, HttpError> {
    let url = (request.method() == Method::GET).then(|| request.uri().to_string());
    if let Some(url) = &url
        && let Some(saved) = app.cache.get(url).await
    {
        let response = http::Response::builder().header(header::CONTENT_TYPE, "application/json");
        return response.body(saved.into_bytes()).map_err(|error| HttpError(error.into()));
    }
    let response = app.http.send(request).await.map_err(HttpError)?;
    if let Some(url) = &url
        && response.status().is_success()
        && let Ok(text) = std::str::from_utf8(response.body())
    {
        app.cache.put(url, text, Duration::from_secs(300)).await;
    }
    Ok(response)
}

/// Reads the metadata of the provider at each sign-in, so that the provider can also start later.
async fn client(app: &App) -> anyhow::Result<Client> {
    let http = |request| send(app.clone(), request);
    let metadata = CoreProviderMetadata::discover_async(IssuerUrl::new(app.config.oidc_issuer.clone())?, &http)
        .await
        .map_err(|error| anyhow!("cannot read the OpenID configuration: {error:?}"))?;
    let secret = app.config.oidc_client_secret.clone().map(ClientSecret::new);
    let redirect = RedirectUrl::new(format!("{}/auth/callback", app.config.origin()))?;
    Ok(CoreClient::from_provider_metadata(metadata, ClientId::new(app.config.oidc_client_id.clone()), secret)
        .set_redirect_uri(redirect))
}

#[derive(Deserialize)]
pub struct LoginQuery {
    return_to: Option<String>,
    /// The secret of an invitation. A new person needs it to get an account.
    invitation: Option<String>,
}

pub async fn login(State(app): State<App>, Query(query): Query<LoginQuery>) -> Result<Response> {
    let return_to = local_path(&app, query.return_to.as_deref().unwrap_or("/"));
    let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
    let (url, state, nonce) = client(&app)
        .await?
        .authorize_url(
            AuthenticationFlow::<CoreResponseType>::AuthorizationCode,
            || CsrfToken::new(secret::random()),
            Nonce::new_random,
        )
        .add_scopes(["profile", "email"].map(|name| Scope::new(name.into())))
        .set_pkce_challenge(challenge)
        .url();
    let hash = secret::hash(state.secret());
    let insert = "INSERT INTO login_flow (hash, nonce, verifier, return_to, invitation, expires_at)
        VALUES (?, ?, ?, ?, ?, unixepoch() + ?)";
    let invitation = query.invitation.as_deref().map(secret::hash);
    let insert = sql!(insert, hash, nonce.secret(), verifier.secret(), return_to, invitation, LOGIN_SECONDS);
    app.db.run(insert).await?;
    // The cookie connects the sign-in to this browser.
    let cookie = session::set_cookie(&app, "login", state.secret(), LOGIN_SECONDS);
    Ok(([(header::SET_COOKIE, cookie)], Redirect::to(url.as_str())).into_response())
}

/// Returns the path and query of an address of this site, and `/` for all others.
fn local_path(app: &App, value: &str) -> String {
    match app.config.public_url.join(value) {
        Ok(url) if value.starts_with('/') && url.origin() == app.config.public_url.origin() => {
            url[url::Position::BeforePath..].to_owned()
        }
        _ => "/".into(),
    }
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Deserialize)]
struct Flow {
    nonce: String,
    verifier: String,
    return_to: String,
    invitation: Option<String>,
}

pub async fn callback(
    State(app): State<App>,
    headers: HeaderMap,
    Query(query): Query<CallbackQuery>,
) -> Result<Response> {
    let state = query.state.unwrap_or_default();
    if state.is_empty() || session::cookie(&app, &headers, "login") != Some(&state) {
        return bad("This sign-in is not valid in this browser. Open the site and sign in again.");
    }
    let hash = secret::hash(&state);
    let delete =
        "DELETE FROM login_flow WHERE hash = ? AND expires_at > unixepoch() RETURNING nonce, verifier, return_to,
        invitation";
    let Some(flow) = app.db.optional::<Flow>(sql!(delete, hash)).await? else {
        return bad("This sign-in is too old. Open the site and sign in again.");
    };
    let Some(code) = query.code else {
        let error = query.error_description.or(query.error).unwrap_or_default();
        return bad(format!("The identity provider refused the sign-in: {error}"));
    };
    let identity = identity(&app, code, flow.verifier, flow.nonce).await?;
    let user = match sign_in(&app, &identity, flow.invitation.as_deref()).await {
        Ok(user) => user,
        Err(Error::Forbidden(reason)) => {
            return Ok((StatusCode::FORBIDDEN, refusal(&app, &identity, reason)).into_response());
        }
        Err(error) => return Err(error),
    };
    let mut response = Redirect::to(&flow.return_to).into_response();
    response.headers_mut().append(header::SET_COOKIE, session::start(&app, user).await?);
    response.headers_mut().append(header::SET_COOKIE, session::set_cookie(&app, "login", "", 0));
    Ok(response)
}

/// Finds the account of a person. Somebody new needs an invitation.
async fn sign_in(app: &App, identity: &Identity, invitation: Option<&str>) -> Result<i64> {
    let server = Actor::system("server");
    let store = app.store(&server);
    let is_owner = app.config.owner_sub.as_deref() == Some(&identity.sub);
    match store.user_of(&identity.sub).await? {
        Some((id, true)) => {
            store.update_identity(id, identity).await?;
            return Ok(id);
        }
        Some((_, false)) => return Err(Error::Forbidden("An administrator disabled this account.")),
        None if is_owner => return app.mutate(&server, async |store| store.claim_owner(identity).await).await,
        None => {}
    }
    let Some(invitation) = invitation else {
        return Err(Error::Forbidden("This account has no access. Ask an administrator for an invitation."));
    };
    match app.mutate(&server, async |store| store.join(identity, invitation).await).await {
        Err(Error::NotFound) => Err(Error::Forbidden("This invitation is not valid anymore. Ask for a new one.")),
        result => result,
    }
}

/// Also tells a new owner how to get in.
fn refusal(app: &App, identity: &Identity, reason: &str) -> String {
    let mut text = format!("{reason}\n\nID of the account: {}", identity.sub);
    if app.config.owner_sub.is_none() {
        text += "\n\nIf it is your site, set CFBRELLO_OWNER_SUB to this ID and start the service again.";
    }
    text
}

/// Exchanges the code and returns what the checked ID token says about the person.
async fn identity(app: &App, code: String, verifier: String, nonce: String) -> anyhow::Result<Identity> {
    let http = |request| send(app.clone(), request);
    let client = client(app).await?;
    let tokens = client
        .exchange_code(AuthorizationCode::new(code))?
        .set_pkce_verifier(PkceCodeVerifier::new(verifier))
        .request_async(&http)
        .await
        .map_err(|error| anyhow!("cannot exchange the code: {error:?}"))?;
    let token = tokens.id_token().context("the provider sent no ID token")?;
    let claims = token.claims(&client.id_token_verifier(), &Nonce::new(nonce))?;
    // Anybody can write a wrong address into a profile, and then get the mails of another person.
    let email = claims.email().filter(|_| claims.email_verified() == Some(true));
    Ok(Identity {
        sub: claims.subject().to_string(),
        name: claims.name().and_then(|name| name.get(None)).map(|name| name.to_string()),
        username: claims.preferred_username().map(|name| name.to_string()),
        email: email.map(|email| email.to_string()).filter(|email| is_address(email)),
    })
}
