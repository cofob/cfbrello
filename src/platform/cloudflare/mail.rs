use worker::{
    Env, SendEmailBuilder,
    js_sys::{Object, Reflect},
    wasm_bindgen::JsCast,
};

use super::{error, local};
use crate::notify::Mail;

/// Sends mails with Cloudflare Email Service.
#[derive(Clone)]
pub struct Mailer {
    env: Env,
    from: String,
}

impl Mailer {
    /// None without the binding `EMAIL`.
    pub fn new(env: Env, from: String) -> Option<Self> {
        env.send_email("EMAIL").ok()?;
        Some(Self { env, from })
    }

    pub async fn send(&self, mail: Mail) -> anyhow::Result<()> {
        local(async {
            let mut message =
                SendEmailBuilder::builder(&self.from, &mail.to, &mail.subject).text(&mail.text).html(&mail.html);
            if let Some(stop) = mail.stop {
                let headers = Object::new();
                let fields = [
                    ("List-Unsubscribe", format!("<{stop}>")),
                    ("List-Unsubscribe-Post", "List-Unsubscribe=One-Click".into()),
                ];
                for (name, value) in fields {
                    Reflect::set(&headers, &name.into(), &value.into()).map_err(|_| error("cannot set a header"))?;
                }
                message = message.headers(headers.unchecked_ref());
            }
            let binding = self.env.send_email("EMAIL").map_err(error)?;
            binding.send_with_builder(&message.build()).await.map(drop).map_err(|failure| {
                let message = Reflect::get(&failure, &"message".into()).ok().and_then(|message| message.as_string());
                error(message.unwrap_or_else(|| "Cloudflare refused the mail".into()))
            })
        })
        .await
    }
}
