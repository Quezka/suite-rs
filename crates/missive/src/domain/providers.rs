//! where known providers keep imap + smtp (= python `domain/providers.py`)

use std::sync::LazyLock;

use regex::Regex;

#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub host: String,
    pub port: i64,
    pub app_password: bool,
    /// "google" | "microsoft" | ""
    pub oauth: String,
}

fn server(host: &str, app_password: bool, oauth: &str) -> Server {
    Server { host: host.into(), port: 993, app_password, oauth: oauth.into() }
}

const SMTP_SERVERS: &[(&str, &str, i64)] = &[
    ("imap.gmail.com", "smtp.gmail.com", 465), ("imap.mail.me.com", "smtp.mail.me.com", 587), ("imap.mail.yahoo.com", "smtp.mail.yahoo.com", 465),
    ("imap.fastmail.com", "smtp.fastmail.com", 465), ("imap.yandex.com", "smtp.yandex.com", 465), ("imap.mail.ru", "smtp.mail.ru", 465),
    ("outlook.office365.com", "smtp-mail.outlook.com", 587), ("imapmail.libero.it", "smtp.libero.it", 465), ("box.virgilio.it", "smtp.virgilio.it", 465),
    ("imap.tiscali.it", "smtp.tiscali.it", 465), ("imaps.aruba.it", "smtps.aruba.it", 465), ("imap.gmx.com", "mail.gmx.com", 587),
    ("imap.gmx.net", "mail.gmx.net", 587), ("imap.mail.com", "smtp.mail.com", 587), ("imap.zoho.com", "smtp.zoho.com", 465),
];

pub const AUTH_METHODS: [&str; 3] = ["password", "google", "microsoft"];

pub fn oauth_host(provider: &str) -> &'static str {
    match provider {
        "google" => "imap.gmail.com",
        "microsoft" => "outlook.office365.com",
        _ => "",
    }
}

const MICROSOFT: &[&str] = &["outlook.com", "hotmail.com", "live.com", "msn.com", "outlook.it", "hotmail.it", "live.it", "outlook.fr", "hotmail.fr",
                             "outlook.de", "hotmail.de", "outlook.es", "hotmail.es"];

pub fn provider(domain: &str) -> Option<Server> {
    if MICROSOFT.contains(&domain) {
        return Some(server("outlook.office365.com", false, "microsoft"));
    }
    Some(match domain {
        "gmail.com" | "googlemail.com" => server("imap.gmail.com", true, "google"),
        "icloud.com" | "me.com" | "mac.com" => server("imap.mail.me.com", true, ""),
        "yahoo.com" | "yahoo.it" => server("imap.mail.yahoo.com", true, ""),
        "fastmail.com" => server("imap.fastmail.com", true, ""),
        "yandex.com" | "yandex.ru" | "ya.ru" => server("imap.yandex.com", true, ""),
        "mail.ru" | "inbox.ru" | "bk.ru" | "list.ru" => server("imap.mail.ru", true, ""),
        "libero.it" => server("imapmail.libero.it", false, ""),
        "virgilio.it" => server("box.virgilio.it", false, ""),
        "tiscali.it" => server("imap.tiscali.it", false, ""),
        "aruba.it" => server("imaps.aruba.it", false, ""),
        "gmx.com" => server("imap.gmx.com", false, ""),
        "gmx.net" => server("imap.gmx.net", false, ""),
        "mail.com" => server("imap.mail.com", false, ""),
        "zoho.com" => server("imap.zoho.com", true, ""),
        _ => return None,
    })
}

static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[^@\s]+@([^@\s.]+(?:\.[^@\s.]+)+)$").unwrap());
static IMAP_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^imaps?\.").unwrap());

pub fn domain_of(address: &str) -> Option<String> {
    ADDRESS.captures(address.trim()).map(|c| c[1].to_lowercase())
}

pub fn valid_address(address: &str) -> bool {
    domain_of(address).is_some()
}

/// known provider | `imap.<domain>` guess ; none = not an address
pub fn guess_server(address: &str) -> Option<Server> {
    let d = domain_of(address)?;
    Some(provider(&d).unwrap_or_else(|| server(&format!("imap.{d}"), false, "")))
}

/// where to send from: provider's own | `smtp.` for `imap.`
pub fn smtp_for(imap_host: &str, auth: &str, address: &str) -> (String, i64) {
    if auth == "microsoft" && provider(&domain_of(address).unwrap_or_default()).is_none() {
        return ("smtp.office365.com".into(), 587);
    }
    if auth == "google" {
        return ("smtp.gmail.com".into(), 465);
    }
    let host = imap_host.trim().to_lowercase();
    if let Some((_, h, p)) = SMTP_SERVERS.iter().find(|(i, _, _)| *i == host) {
        return (h.to_string(), *p);
    }
    if IMAP_PREFIX.is_match(&host) { (IMAP_PREFIX.replace(&host, "smtp.").into_owned(), 587) } else { (format!("smtp.{host}"), 587) }
}
