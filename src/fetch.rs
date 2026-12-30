//! Requests to addresses that another person or a model chose. They reach only public hosts.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::Duration,
};

use bytes::{Bytes, BytesMut};
use futures_util::StreamExt;
use url::{Host, Url};

use crate::{
    error::{Result, bad},
    platform::{Cache, Download, Http},
};

pub async fn download(http: &Http, url: &Url, timeout: Duration) -> Result<Download> {
    check(url)?;
    http.download(url, timeout).await
}

/// Loads a small document. The cache can have it from an earlier request.
pub async fn document(http: &Http, cache: &Cache, url: &Url, limit: usize) -> Result<Bytes> {
    if let Some(saved) = cache.get(url.as_str()).await {
        return Ok(saved.into());
    }
    let mut content = download(http, url, Duration::from_secs(5)).await?.content;
    let mut bytes = BytesMut::new();
    while let Some(chunk) = content.next().await {
        bytes.extend_from_slice(&chunk?);
        if bytes.len() > limit {
            return bad(format!("The document at {url} is too large"));
        }
    }
    if let Ok(text) = std::str::from_utf8(&bytes) {
        cache.put(url.as_str(), text, Duration::from_secs(300)).await;
    }
    Ok(bytes.freeze())
}

/// The names of hosts are checked after their resolution. An IP address in the URL is checked here.
fn check(url: &Url) -> Result<()> {
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
        return bad("The URL must start with https:// and have no port and no user name");
    }
    let public = match url.host() {
        Some(Host::Domain(_)) => true,
        Some(Host::Ipv4(ip)) => is_public(ip.into()),
        Some(Host::Ipv6(ip)) => is_public(ip.into()),
        None => false,
    };
    if public { Ok(()) } else { bad("The URL must point to a public host") }
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || a >= 240
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..20).contains(&b)))
}

/// Only global unicast, without the ranges that contain an IPv4 address or are for documentation.
fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    a & 0xe000 == 0x2000 && a != 0x2002 && !(a == 0x2001 && (b < 0x200 || b == 0xdb8)) && a != 0x3fff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_https_urls_pass() {
        for url in ["https://example.com/a?b", "https://1.1.1.1/", "https://[2606:4700::1111]/"] {
            assert!(check(&url.parse().unwrap()).is_ok(), "{url}");
        }
        for url in [
            "http://example.com",
            "https://example.com:8443",
            "https://user@example.com",
            "https://127.0.0.1",
            "https://2130706433",
            "https://10.0.0.1",
            "https://100.64.0.1",
            "https://169.254.169.254/latest",
            "https://[::1]",
            "https://[::ffff:127.0.0.1]",
            "https://[fd00::1]",
            "https://[2002:7f00:1::]",
            "https://[64:ff9b::7f00:1]",
        ] {
            assert!(check(&url.parse().unwrap()).is_err(), "{url}");
        }
    }
}
