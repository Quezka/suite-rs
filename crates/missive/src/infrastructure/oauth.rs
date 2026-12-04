//! google + microsoft sign-in w/o password: oauth code + pkce + loopback (= python `infrastructure/oauth.py`)
//! client ids = user's own (`oauth.json` in data dir | env) ; only refresh token kept (keyring)

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::application::errors::{AppError, AppResult};
use crate::application::ports::OAuthClient;

const WAIT: Duration = Duration::from_secs(180);
const REFRESH_MARGIN: f64 = 60.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientIds {
    pub client_id: String,
    pub client_secret: String,
    pub tenant: String,
}

pub struct Endpoints {
    pub auth: String,
    pub token: String,
    pub scope: String,
    pub redirect_host: &'static str,
    pub extra: Vec<(&'static str, &'static str)>,
}

fn src(s: &str) -> AppError {
    AppError::Source(s.into())
}

pub fn endpoints(provider: &str, ids: &ClientIds) -> AppResult<Endpoints> {
    match provider {
        "google" => Ok(Endpoints { auth: "https://accounts.google.com/o/oauth2/v2/auth".into(), token: "https://oauth2.googleapis.com/token".into(),
                                   scope: "https://mail.google.com/".into(), redirect_host: "127.0.0.1", extra: vec![("access_type", "offline"), ("prompt", "consent")] }),
        "microsoft" => {
            let tenant = if ids.tenant.is_empty() { "common".to_string() } else { url_quote(&ids.tenant) };
            let base = format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0");
            Ok(Endpoints { auth: format!("{base}/authorize"), token: format!("{base}/token"),
                           scope: "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access".into(), redirect_host: "localhost",
                           extra: vec![] })
        }
        _ => Err(src("Choose Google or Microsoft to sign in without a password.")),
    }
}

/// `oauth.json` {"google": {client_id, client_secret}, "microsoft": {client_id, tenant}} ; env MISSIVE_<P>_CLIENT_ID etc. wins
pub fn load_client_ids(path: Option<&std::path::Path>, env: &dyn Fn(&str) -> Option<String>) -> HashMap<String, ClientIds> {
    let data: Value = path.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let mut out = HashMap::new();
    for p in ["google", "microsoft"] {
        let entry = data.get(p).filter(|v| v.is_object());
        let field = |k: &str, envk: &str| -> String {
            env(&format!("MISSIVE_{}_{envk}", p.to_uppercase())).filter(|v| !v.is_empty())
                .or_else(|| entry.and_then(|e| e.get(k)).map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string())).filter(|v| !v.is_empty()))
                .unwrap_or_default().trim().to_string()
        };
        let tenant = field("tenant", "TENANT");
        out.insert(p.to_string(), ClientIds { client_id: field("client_id", "CLIENT_ID"), client_secret: field("client_secret", "CLIENT_SECRET"),
                                              tenant: if tenant.is_empty() { "common".into() } else { tenant } });
    }
    out
}

pub fn url_quote(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn url_unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn random_url_safe(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    let _ = getrandom::getrandom(&mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

/// (verifier, s256 challenge)
pub fn pkce_pair() -> (String, String) {
    let verifier = random_url_safe(64);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

fn post_form(url: &str, data: &[(&str, String)]) -> AppResult<Value> {
    let pairs: Vec<(&str, &str)> = data.iter().map(|(k, v)| (*k, v.as_str())).collect();
    match ureq::post(url).set("Accept", "application/json").set("User-Agent", "Missive").timeout(Duration::from_secs(30)).send_form(&pairs) {
        Ok(r) => Ok(r.into_string().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)),
        Err(ureq::Error::Status(code, r)) => r.into_string().ok().and_then(|t| serde_json::from_str(&t).ok()).ok_or(()).map_err(|_| AppError::Source(format!("The sign-in server answered {code}."))),
        Err(e) => Err(AppError::Source(format!("Couldn't reach the sign-in server: {e}"))),
    }
}

fn token_reply(reply: Value) -> AppResult<Value> {
    let Some(error) = reply.get("error").and_then(|e| e.as_str()).filter(|e| !e.is_empty()) else { return Ok(reply) };
    if error == "invalid_grant" {
        return Err(src("The sign-in has expired or was revoked. Remove the account and add it again."));
    }
    let why = reply.get("error_description").and_then(|d| d.as_str()).filter(|d| !d.is_empty()).unwrap_or(error);
    Err(AppError::Source(format!("Sign-in failed: {why}")))
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn page(status: &str, title: &str, text: &str) -> Vec<u8> {
    let body = format!("<!doctype html><meta charset=utf-8><title>Missive</title><body style='font-family:sans-serif;margin:3em'><h2>{}</h2><p>{}</p></body>",
                       crate::domain::sanitize::escape(title), crate::domain::sanitize::escape(text));
    format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}", body.len()).into_bytes()
}

pub struct OAuth {
    ids: HashMap<String, ClientIds>,
    cancelled: AtomicBool,
    cache: Mutex<HashMap<(String, String), (String, f64)>>,
    rotated: Mutex<HashMap<(String, String), String>>,
}

impl OAuth {
    pub fn new(ids: HashMap<String, ClientIds>) -> Self {
        OAuth { ids, cancelled: AtomicBool::new(false), cache: Mutex::new(HashMap::new()), rotated: Mutex::new(HashMap::new()) }
    }

    fn client(&self, provider: &str) -> AppResult<(ClientIds, Endpoints)> {
        let ids = self.ids.get(provider).cloned().unwrap_or_default();
        if ids.client_id.is_empty() {
            return Err(src("This sign-in isn't set up yet: add its client ID (see docs/OAUTH.md)."));
        }
        let ep = endpoints(provider, &ids)?;
        Ok((ids, ep))
    }

    fn remember(&self, provider: &str, refresh: &str, reply: &Value) {
        let key = (provider.to_string(), refresh.to_string());
        let token = reply["access_token"].as_str().unwrap_or("").to_string();
        let expires = reply.get("expires_in").and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))).filter(|v| *v > 0.0).unwrap_or(3600.0);
        self.cache.lock().unwrap().insert(key.clone(), (token, now() + expires));
        if let Some(new) = reply.get("refresh_token").and_then(|v| v.as_str()).filter(|r| *r != refresh) {
            // microsoft hands out a new one ; old keeps working
            self.rotated.lock().unwrap().insert(key, new.to_string());
        }
    }

    /// wait for browser's redirect on 127.0.0.1 ; ret = query map
    fn wait_for_answer(&self, listener: &TcpListener, state: &str) -> Option<HashMap<String, String>> {
        listener.set_nonblocking(true).ok()?;
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline && !self.cancelled.load(Ordering::SeqCst) {
            let Ok((mut sock, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            let _ = sock.set_nonblocking(false);
            let _ = sock.set_read_timeout(Some(Duration::from_secs(5)));
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req.split_whitespace().nth(1).unwrap_or("");
            let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
            let got: HashMap<String, String> = query.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (url_unquote(k), url_unquote(v))).collect();
            if !got.contains_key("code") && !got.contains_key("error") {
                // favicon | stray visit
                let _ = sock.write_all(&page("404 Not Found", "Not found", ""));
                continue;
            }
            if got.get("state").map(String::as_str) != Some(state) {
                let _ = sock.write_all(&page("400 Bad Request", "Wrong request", "This sign-in request isn't the one Missive started."));
                continue;
            }
            let title = if got.contains_key("error") { "Not signed in" } else { "Signed in" };
            let _ = sock.write_all(&page("200 OK", title, "You can close this tab and go back to Missive."));
            return Some(got);
        }
        None
    }
}

impl OAuthClient for OAuth {
    fn available(&self, provider: &str) -> bool {
        self.ids.get(provider).is_some_and(|i| !i.client_id.is_empty())
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    fn authorize(&self, provider: &str, address: &str) -> AppResult<String> {
        let (ids, ep) = self.client(provider)?;
        self.cancelled.store(false, Ordering::SeqCst);
        let (verifier, challenge) = pkce_pair();
        let state = random_url_safe(24);
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| AppError::Source(format!("Couldn't wait for the browser on this computer: {e}")))?;
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let redirect = format!("http://{}:{port}", ep.redirect_host);
        let mut params: Vec<(&str, String)> = vec![("client_id", ids.client_id.clone()), ("redirect_uri", redirect.clone()), ("response_type", "code".into()),
                                                   ("scope", ep.scope.clone()), ("state", state.clone()), ("code_challenge", challenge),
                                                   ("code_challenge_method", "S256".into()), ("login_hint", address.into())];
        params.extend(ep.extra.iter().map(|(k, v)| (*k, v.to_string())));
        let url = format!("{}?{}", ep.auth, params.iter().map(|(k, v)| format!("{k}={}", url_quote(v))).collect::<Vec<_>>().join("&"));
        open::that(&url).map_err(|_| src("Couldn't open your web browser."))?;
        let answer = self.wait_for_answer(&listener, &state);
        let Some(answer) = answer else {
            return Err(src(if self.cancelled.load(Ordering::SeqCst) { "The sign-in was cancelled." } else { "Nobody signed in: the browser window wasn't answered in time." }));
        };
        if let Some(e) = answer.get("error") {
            if e == "access_denied" {
                return Err(src("The sign-in was cancelled."));
            }
            return Err(AppError::Source(format!("Sign-in failed: {}", answer.get("error_description").filter(|d| !d.is_empty()).unwrap_or(e))));
        }
        let mut data = vec![("client_id", ids.client_id.clone()), ("code", answer["code"].clone()), ("code_verifier", verifier), ("redirect_uri", redirect),
                            ("grant_type", "authorization_code".to_string())];
        if !ids.client_secret.is_empty() {
            data.push(("client_secret", ids.client_secret.clone()));
        }
        let reply = token_reply(post_form(&ep.token, &data)?)?;
        let Some(refresh) = reply.get("refresh_token").and_then(|v| v.as_str()).filter(|r| !r.is_empty()).map(str::to_string) else {
            return Err(src("The provider didn't allow staying signed in (no refresh token). Remove Missive from the account's connected apps and try again."));
        };
        if reply.get("access_token").and_then(|v| v.as_str()).is_some_and(|t| !t.is_empty()) {
            self.remember(provider, &refresh, &reply);
        }
        Ok(refresh)
    }

    fn access_token(&self, provider: &str, refresh: &str) -> AppResult<String> {
        let key = (provider.to_string(), refresh.to_string());
        if let Some((token, expires)) = self.cache.lock().unwrap().get(&key) {
            if !token.is_empty() && now() < expires - REFRESH_MARGIN {
                return Ok(token.clone());
            }
        }
        let (ids, ep) = self.client(provider)?;
        let current = self.rotated.lock().unwrap().get(&key).cloned().unwrap_or_else(|| refresh.to_string());
        let mut data = vec![("client_id", ids.client_id.clone()), ("grant_type", "refresh_token".to_string()), ("refresh_token", current)];
        if !ids.client_secret.is_empty() {
            data.push(("client_secret", ids.client_secret.clone()));
        }
        if provider == "microsoft" {
            data.push(("scope", ep.scope.clone()));
        }
        let reply = token_reply(post_form(&ep.token, &data)?)?;
        let Some(token) = reply.get("access_token").and_then(|v| v.as_str()).filter(|t| !t.is_empty()).map(str::to_string) else {
            return Err(src("The sign-in server gave no access token."));
        };
        self.remember(provider, refresh, &reply);
        Ok(token)
    }
}
