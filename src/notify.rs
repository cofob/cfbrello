//! Mails, and the REST API for notifications. Without mails, everything else still works: people see their notifications
//! on the site, and invitations are links.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::{get, post, put},
};
use http::StatusCode;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;

use crate::{
    app::App,
    error::{Error, Result, bad},
    platform::log_error,
    store::*,
};

/// Each run sends some mails. A Worker can make only a limited number of requests.
const MAILS: usize = 20;

pub struct Mail {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: String,
    /// The address that ends the mails.
    pub stop: Option<String>,
}

pub fn router() -> Router<App> {
    Router::new()
        .route("/notifications", get(notifications))
        .route("/notifications/read", post(mark_read))
        .route("/cards/{id}/watch", put(watch))
        .route("/mail", get(mail_choice).put(set_mail_choice))
        .route("/mail/test", post(test_mail))
}

/// Mail programs send this request themselves, so it needs no sign-in and no page of this site.
pub fn public_router() -> Router<App> {
    Router::new().route("/api/stop-mail/{key}", post(stop_mail))
}

#[derive(Deserialize)]
struct Page {
    before: Option<i64>,
    #[serde(default)]
    unread: bool,
}

async fn notifications(State(app): State<App>, actor: Actor, Query(page): Query<Page>) -> Result<Json<Notifications>> {
    Ok(Json(app.store(&actor).notifications(page.before, page.unread, 30).await?))
}

async fn mark_read(State(app): State<App>, actor: Actor, Json(which): Json<Which>) -> Result<StatusCode> {
    read(&app, &actor, &which).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn read(app: &App, actor: &Actor, which: &Which) -> Result<()> {
    if app.store(actor).has_unread(which).await? {
        app.mutate(actor, async |store| store.mark_read(which).await).await?;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Watch {
    on: bool,
}

async fn watch(
    State(app): State<App>,
    actor: Actor,
    Path(card): Path<i64>,
    Json(body): Json<Watch>,
) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.watch(card, body.on).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn mail_choice(State(app): State<App>, actor: Actor) -> Result<Json<MailChoice>> {
    Ok(Json(app.store(&actor).mail_choice().await?))
}

async fn set_mail_choice(State(app): State<App>, actor: Actor, Json(new): Json<MailChoice>) -> Result<StatusCode> {
    app.mutate(&actor, async |store| store.set_mail_choice(&new).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stop_mail(State(app): State<App>, Path(key): Path<String>) -> Result<StatusCode> {
    app.mutate(Actor::system("server"), async |store| store.stop_mail(&key).await).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Shows the real error, because this is for the person who set up the mails.
async fn test_mail(State(app): State<App>, actor: Actor) -> Result<StatusCode> {
    let user = app.store(&actor).user().await?;
    if !user.admin {
        return Err(Error::Forbidden("Only administrators of the site can do this"));
    }
    let Some(to) = user.email else { return bad("Your account has no verified email address") };
    let text = "The mails of cfbrello work.".to_owned();
    let mail = Mail { to, subject: "A test of cfbrello".into(), html: page(&paragraph(&text), ""), text, stop: None };
    send(&app, mail).await.map_err(|error| Error::BadRequest(format!("The mail did not go out: {error:#}")))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn send(app: &App, mail: Mail) -> anyhow::Result<()> {
    match &app.mailer {
        Some(mailer) => mailer.send(mail).await,
        None => anyhow::bail!("this server has no configuration for mails"),
    }
}

/// Sends an invitation. Returns whether it went out. The person who made it also has the link.
pub async fn send_invitation(app: &App, invitation: &Invitation, url: &str) -> bool {
    let (Some(to), true) = (&invitation.email, app.mailer.is_some()) else { return false };
    let place = match (&invitation.team, &invitation.board) {
        (Some(team), _) => format!("the team “{team}”"),
        (_, Some(board)) => format!("the board “{board}”"),
        _ => "cfbrello".into(),
    };
    let subject = one_line(&format!("{} invites you to {place}", invitation.by));
    let note = "The link works one time, for 7 days. If you do not know this person, ignore this mail.";
    let mail = Mail {
        to: to.clone(),
        text: format!("{subject}.\n\nOpen this link to join:\n{url}\n\n{note}"),
        html: page(&format!("{}{}", paragraph(&format!("{subject}.")), button(url, "Join")), &escape(note)),
        subject,
        stop: None,
    };
    match send(app, mail).await {
        Ok(()) => true,
        Err(error) => {
            log_error(format_args!("cannot send an invitation: {error:#}"));
            false
        }
    }
}

/// Makes the notifications about tomorrow, and sends the mails that wait.
pub async fn run(app: &App) -> Result<()> {
    let server = Actor::system("auto");
    if !app.store(&server).due_tomorrow().await?.is_empty() {
        app.mutate(&server, async |store| store.notify_due().await).await?;
    }
    if app.mailer.is_none() {
        return Ok(());
    }
    for _ in 0..MAILS {
        let Some(digest) = take_digest(&app.db).await? else { return Ok(()) };
        // The person read them already, or cannot see them anymore.
        if digest.notifications.is_empty() || digest.email.is_empty() {
            continue;
        }
        if let Err(error) = send(app, mail_of(app, &digest)).await {
            log_error(format_args!("cannot send notifications: {error:#}"));
            return retry_digest(&app.db, &digest).await;
        }
    }
    Ok(())
}

fn mail_of(app: &App, digest: &Digest) -> Mail {
    let origin = app.config.origin();
    let lines: Vec<(String, String, Option<&str>)> = digest
        .notifications
        .iter()
        .map(|notification| {
            let path = match notification {
                Notification { card_id: Some(card), .. } => format!("/?card={card}"),
                Notification { board_id: Some(board), .. } => format!("/b/{board}"),
                Notification { team_id: Some(team), .. } => format!("/team/{team}"),
                _ => "/".into(),
            };
            (sentence(notification), format!("{origin}{path}"), notification.text.as_deref())
        })
        .collect();
    let subject = match lines.as_slice() {
        [(only, ..)] => only.clone(),
        lines => format!("{} notifications", lines.len()),
    };
    let text = lines.iter().map(|(title, url, text)| match text {
        Some(text) => format!("{title}\n{text}\n{url}"),
        None => format!("{title}\n{url}"),
    });
    let html = lines.iter().map(|(title, url, text)| {
        let quote = text.map(|text| format!(r#"<p style="margin:4px 0 0;color:#667085">{}</p>"#, escape(text)));
        format!(
            r#"<div style="margin:0 0 20px"><a href="{}" style="color:#175cd3;font-weight:600">{}</a>{}</div>"#,
            escape(url),
            escape(title),
            quote.unwrap_or_default()
        )
    });
    let stop = format!("{origin}/stop-mail/{}", utf8_percent_encode(&digest.key, NON_ALPHANUMERIC));
    let foot = format!(r#"<a href="{stop}" style="color:#667085">Stop these mails</a>"#);
    Mail {
        to: digest.email.clone(),
        subject: one_line(&subject),
        text: format!(
            "Hello {},\n\n{}\n\nStop these mails: {stop}",
            digest.name,
            text.collect::<Vec<_>>().join("\n\n")
        ),
        html: page(&html.collect::<String>(), &foot),
        stop: Some(format!("{origin}/api/stop-mail/{}", digest.key)),
    }
}

fn sentence(notification: &Notification) -> String {
    let Notification { actor, kind, card, board, team, due, .. } = notification;
    let who = actor.trim_start_matches('@').trim_start_matches("mcp:");
    let card = card.as_deref().unwrap_or("a card");
    match kind {
        Notice::Assigned => format!("{who} gave you “{card}”"),
        Notice::Mentioned => format!("{who} mentioned you in “{card}”"),
        Notice::Commented => format!("{who} commented on “{card}”"),
        Notice::Due => {
            let time = due.as_deref().and_then(|due| due.get(11..)).map(|time| format!(" at {time}"));
            format!("“{card}” is due tomorrow{}", time.unwrap_or_default())
        }
        Notice::Added => match (team, board) {
            (Some(team), _) => format!("{who} added you to the team “{team}”"),
            (_, Some(board)) => format!("{who} added you to the board “{board}”"),
            _ => format!("{who} added you"),
        },
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Names come from people, and a subject must not start a new header.
fn one_line(text: &str) -> String {
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    text.chars().take(200).collect()
}

fn paragraph(text: &str) -> String {
    format!(r#"<p style="margin:0 0 20px">{}</p>"#, escape(text))
}

fn button(url: &str, label: &str) -> String {
    let style =
        "display:inline-block;padding:10px 18px;border-radius:8px;background:#175cd3;color:#fff;text-decoration:none";
    format!(r#"<p style="margin:0 0 20px"><a href="{}" style="{style}">{label}</a></p>"#, escape(url))
}

/// `content` and `foot` are HTML.
fn page(content: &str, foot: &str) -> String {
    format!(
        r#"<!doctype html><html><body style="margin:0;padding:24px;font:16px/1.5 system-ui,sans-serif;color:#101828">
<div style="max-width:560px;margin:0 auto">{content}<p style="margin:32px 0 0;font-size:13px;color:#667085">{foot}</p></div>
</body></html>"#
    )
}

/// What the browser needs to know about mails.
pub fn is_available(app: &App) -> bool {
    app.mailer.is_some()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn texts_of_people_stay_texts() {
        assert_eq!(one_line("a\r\nBcc: b@c.d"), "a  Bcc: b@c.d");
        assert_eq!(escape(r#"<a href="x">&"#), "&lt;a href=&quot;x&quot;&gt;&amp;");
        let notification = json!({
            "id": 1, "kind": "commented", "actor": "@Anna", "card": "<b>Song</b>", "created_at": "", "read": 0
        });
        let notification: Notification = serde_json::from_value(notification).unwrap();
        assert_eq!(sentence(&notification), "Anna commented on “<b>Song</b>”");
    }
}
