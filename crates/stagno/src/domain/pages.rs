//! stagno's own pages (home, errors, web blocked, settings) as html (= python `stagno/core/pages.py`)

use std::sync::atomic::{AtomicU8, Ordering};

use super::i18n::{language, t, tf};
use super::memes::{caption, Meme, MEMES};

pub const CSS: &str = r#"
:root{--bg:#f5f6f8;--surface:#fff;--border:#e2e4e9;--text:#16181d;--muted:#636a75;--accent:#5b5bd6}
@media (prefers-color-scheme:dark){:root{--bg:#111214;--surface:#18191c;--border:#2a2c31;--text:#ecedef;--muted:#9aa0aa;--accent:#8182f0}}
html[data-scheme=light]{--bg:#f5f6f8;--surface:#fff;--border:#e2e4e9;--text:#16181d;--muted:#636a75;--accent:#5b5bd6}
html[data-scheme=dark]{--bg:#111214;--surface:#18191c;--border:#2a2c31;--text:#ecedef;--muted:#9aa0aa;--accent:#8182f0}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:grid;place-items:center;background:var(--bg);color:var(--text);
 font:16px/1.5 system-ui,-apple-system,"Segoe UI",sans-serif;padding:24px}
main{max-width:560px;width:100%;text-align:center}
h1{font-size:30px;margin:8px 0}
p{color:var(--muted);margin:6px 0}
a.button{display:inline-block;margin-top:18px;padding:9px 18px;border-radius:10px;background:var(--accent);
 color:#fff;text-decoration:none;font-weight:600}
.big{font-size:84px;line-height:1.1}
.meme{position:relative;margin:22px auto 0;width:min(100%,340px,46vh);aspect-ratio:1;border-radius:14px;
 background:var(--surface);border:1px solid var(--border);display:grid;place-items:center;overflow:hidden}
.meme .emoji{font-size:clamp(60px,18vh,150px)}
.meme span{position:absolute;left:8px;right:8px;font:900 clamp(15px,3.4vh,26px)/1.1 Impact,"Arial Black",sans-serif;color:#fff;
 text-transform:uppercase;text-shadow:-2px -2px 0 #000,2px -2px 0 #000,-2px 2px 0 #000,2px 2px 0 #000}
.meme .top{top:10px}.meme .bottom{bottom:10px}
.small{font-size:13px;margin-top:22px}
"#;

/// "light" | "dark" | "" (system)
static SCHEME: AtomicU8 = AtomicU8::new(0);

pub fn set_scheme(s: &str) {
    SCHEME.store(match s {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }, Ordering::SeqCst);
}

pub fn scheme() -> &'static str {
    ["", "light", "dark"][SCHEME.load(Ordering::SeqCst) as usize]
}

/// python `html.escape`
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#x27;")
}

pub fn render(title: &str, body: &str) -> String {
    let sc = if scheme().is_empty() { "auto" } else { scheme() };
    format!("<!doctype html><html lang={} data-scheme={sc}><head><meta charset=utf-8><title>{}</title><style>{CSS}</style></head><body><main>{body}</main></body></html>",
            language(), escape(title))
}

fn pick() -> &'static Meme {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    &MEMES[n as usize % MEMES.len()]
}

pub fn meme_card(m: Option<&Meme>) -> String {
    let m: &Meme = match m {
        Some(x) => x,
        None => pick(),
    };
    let (top, bottom) = caption(m, language());
    format!("<div class=meme><div class=emoji>{}</div><span class=top>{}</span><span class=bottom>{}</span></div>", m.emoji, escape(top), escape(bottom))
}

fn home_link() -> String {
    format!("<a class=button href=\"duck://stagno/\">{}</a>", escape(&t("Back to the pond")))
}

pub fn home() -> String {
    let mut body = format!("<div class=big>🦆</div><h1>{}</h1><p>{}</p><p>{}</p><p class=small>{}</p>{}", escape(&t("Quack!")), escape(&t("Welcome to the pond.")),
                           escape(&t("Type a .duck name in the address bar and press Enter.")), escape(&t("Meme of the moment")), meme_card(None));
    body += &format!("<a class=button href=\"duck://stagno/\">{}</a>", escape(&t("Another one")));
    render(&t("Quack!"), &body)
}

pub fn error(title: &str, text: &str, m: Option<&Meme>) -> String {
    render(title, &format!("<div class=big>🦆</div><h1>{}</h1><p>{}</p>{}{}", escape(title), escape(text), meme_card(m), home_link()))
}

pub fn not_found(name: &str) -> String {
    error(&t("No duck here"), &tf("{name} is not registered on DuckNet.", &[("name", name)]), Some(&MEMES[1]))
}

pub fn unreachable(reason: &str) -> String {
    error(&t("The pond is dry"), &tf("Could not reach DuckNet: {error}", &[("error", reason)]), Some(&MEMES[7]))
}

pub fn bad_answer() -> String {
    error(&t("Quack-atto"), &t("The answer was not valid DUCK/1."), None)
}

pub fn status_error(code: u16, motto: &str) -> String {
    error(&tf("Error {code}", &[("code", &code.to_string())]), &format!("{motto} — {}", t("This page flew away.")), None)
}

pub fn blocked(url: &str) -> String {
    let title = t("This is DuckNet, not the web");
    render(&title, &format!("<div class=big>🚫🦆</div><h1>{}</h1><p>{}</p>{}{}", escape(&title),
                            escape(&tf("{url} is on the regular web. Stagno only speaks DUCK/1.", &[("url", url)])), meme_card(Some(&MEMES[0])), home_link()))
}

fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'+' {
            out.push(b' ');
        } else if b[i] == b'%' && i + 2 < b.len() {
            match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                Ok(v) => {
                    out.push(v);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            }
        } else {
            out.push(b[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').filter_map(|kv| kv.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| unquote(v))
}

/// duck://stagno/<path?query> pages (settings page = presentation's own)
pub fn internal(path_and_query: &str) -> String {
    let (path, query) = path_and_query.split_once('?').unwrap_or((path_and_query, ""));
    if path == "/blocked" {
        let url: String = query_value(query, "url").unwrap_or_default().chars().take(300).collect();
        return blocked(&url);
    }
    if path.is_empty() || path == "/" {
        return home();
    }
    error(&t("No duck here"), &t("This page flew away."), None)
}
