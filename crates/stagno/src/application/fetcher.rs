//! duck:// url -> answer for the web engine | error page ; never fails

use super::ports::{Courier, NetError, Resolver};
use crate::domain::address::parse_url;
use crate::domain::pages;

pub const DEFAULT_DNS: &str = "https://dns.quezka.uk/dns-query";
pub const RELAY_PORT: u16 = 4343;

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub dns_server: String,
    pub dns_port: u16,
    pub relay_port: u16,
}

impl Default for Config {
    fn default() -> Self {
        Config { dns_server: DEFAULT_DNS.into(), dns_port: 53, relay_port: RELAY_PORT }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub content_type: String,
    pub body: Vec<u8>,
}

fn html(text: String) -> Reply {
    Reply { content_type: "text/html; charset=utf-8".into(), body: text.into_bytes() }
}

pub fn load(url: &str, resolver: &dyn Resolver, courier: &dyn Courier, relay_port: u16) -> Reply {
    let Some((name, path)) = parse_url(url) else { return html(pages::bad_answer()) };
    let got = resolver.resolve(&name).and_then(|ip| courier.fetch(ip, relay_port, &name, &path));
    match got {
        Err(NetError::NotFound(_)) => html(pages::not_found(&name)),
        Err(NetError::BadAnswer) => html(pages::bad_answer()),
        Err(NetError::Unreachable(why)) => html(pages::unreachable(&why)),
        Ok(a) if a.code >= 400 && a.body.is_empty() => html(pages::status_error(a.code, &a.motto)),
        Ok(a) => Reply { content_type: a.headers.get("content-type").cloned().unwrap_or_else(|| "application/octet-stream".into()), body: a.body },
    }
}

pub fn load_internal(path_and_query: &str) -> Reply {
    html(pages::internal(path_and_query))
}
