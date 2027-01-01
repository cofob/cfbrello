use anyhow::ensure;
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
