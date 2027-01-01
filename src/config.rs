use anyhow::{Context, ensure};
use serde::Deserialize;
use url::Url;

#[derive(Clone, Debug)]
pub struct Config {
    /// Address that browsers and MCP clients use, for example https://board.example.com
    pub public_url: Url,
    pub max_upload_mb: u64,
    pub oidc_issuer: String,
    pub oidc_client_id: String,
    pub oidc_client_secret: Option<String>,
    /// The `sub` claim of the first administrator, who can always sign in.
    pub owner_sub: Option<String>,
    /// Without it, there is no integration with Google.
    pub google: Option<Google>,
    /// Without it, the app looks for notifications only from time to time.
    pub push: Option<Push>,
}

/// The OAuth client for Google Calendar and Google Tasks.
#[derive(Clone, Debug)]
pub struct Google {
    pub client_id: String,
    pub client_secret: String,
    /// Another server in place of Google, for tests.
    pub api: Option<String>,
}

impl Google {
    pub fn new(client_id: Option<String>, client_secret: Option<String>, api: Option<String>) -> Option<Self> {
        Some(Self { client_id: client_id?, client_secret: client_secret?, api })
    }
}

/// A project of Firebase, which wakes the Android app.
#[derive(Clone, Debug)]
pub struct Push {
    pub project_id: String,
    pub sender_id: String,
    pub clients: Vec<PushClient>,
    pub account: ServiceAccount,
    /// Another server in place of Firebase is only for tests.
    pub api: String,
}

/// One build of the app in the project.
#[derive(Clone, Debug)]
pub struct PushClient {
    pub package: String,
    pub app_id: String,
    pub api_key: String,
}

/// The file with a private key from Google Cloud.
#[derive(Clone, Debug, Deserialize)]
pub struct ServiceAccount {
    project_id: String,
    pub client_email: String,
    pub private_key: String,
    pub private_key_id: String,
    pub token_uri: String,
}

/// `google-services.json` of Firebase.
#[derive(Deserialize)]
struct AppFile {
    project_info: Project,
    client: Vec<Client>,
}

#[derive(Deserialize)]
struct Project {
    project_number: String,
    project_id: String,
}

#[derive(Deserialize)]
struct Client {
    client_info: ClientInfo,
    api_key: Vec<ApiKey>,
}

#[derive(Deserialize)]
struct ClientInfo {
    mobilesdk_app_id: String,
    android_client_info: AndroidInfo,
}

#[derive(Deserialize)]
struct AndroidInfo {
    package_name: String,
}

#[derive(Deserialize)]
struct ApiKey {
    current_key: String,
}

impl Push {
    /// Both values are the contents of files from Firebase, without changes.
    pub fn new(account: Option<String>, app: Option<String>, api: Option<String>) -> anyhow::Result<Option<Self>> {
        let (account, app) = match (account, app) {
            (Some(account), Some(app)) => (account, app),
            (None, None) => return Ok(None),
            _ => anyhow::bail!("Firebase needs both the service account and google-services.json"),
        };
        let account: ServiceAccount = serde_json::from_str(&account).context("the service account is wrong")?;
        let app: AppFile = serde_json::from_str(&app).context("google-services.json is wrong")?;
        ensure!(account.project_id == app.project_info.project_id, "the two files are from different projects");
        let clients = app.client.into_iter().filter_map(|client| {
            Some(PushClient {
                package: client.client_info.android_client_info.package_name,
                app_id: client.client_info.mobilesdk_app_id,
                api_key: client.api_key.into_iter().next()?.current_key,
            })
        });
        Ok(Some(Self {
            project_id: app.project_info.project_id,
            sender_id: app.project_info.project_number,
            clients: clients.collect(),
            account,
            api: api.unwrap_or("https://fcm.googleapis.com".into()),
        }))
    }
}

pub const DEFAULT_ISSUER: &str = "https://auth.cofob.dev/realms/my-internal";
pub const DEFAULT_CLIENT_ID: &str = "cfbrello";

impl Config {
    pub fn check(self) -> anyhow::Result<Self> {
        ensure!(
            self.public_url.has_host() && self.public_url.path() == "/" && self.public_url.query().is_none(),
            "the public URL must have only a scheme, a host, and a port"
        );
        ensure!(
            self.public_url.scheme() == "https" || is_loopback(&self.public_url),
            "the public URL must start with https://"
        );
        Ok(self)
    }

    /// The public URL without a slash at the end.
    pub fn origin(&self) -> String {
        self.public_url.origin().ascii_serialization()
    }

    pub fn mcp_url(&self) -> String {
        format!("{}/mcp", self.origin())
    }

    pub fn max_upload(&self) -> u64 {
        self.max_upload_mb * 1024 * 1024
    }
}

pub fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => domain == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}
