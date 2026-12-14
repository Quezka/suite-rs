//! stagno's own pages (home, errors, web blocked, settings) as html (= python `stagno/core/pages.py`)

use std::sync::atomic::{AtomicU8, Ordering};

use super::i18n::{language, t, tf};
use super::memes::{caption, Meme, MEMES};

pub const CSS: &str = r#"
@font-face{font-family:Manrope;font-weight:400;src:url(duck://stagno/font/regular)}
@font-face{font-family:Manrope;font-weight:500;src:url(duck://stagno/font/medium)}
@font-face{font-family:Manrope;font-weight:600;src:url(duck://stagno/font/semibold)}
@font-face{font-family:Manrope;font-weight:700 900;src:url(duck://stagno/font/bold)}
:root{--bg:#f7f7fb;--surface:#fff;--raised:#eaeaf2;--border:#b6b6c4;--text:#111116;--muted:#3d3d46;--accent:#4f46e5;--accent-soft:#e3e2fb;--on-accent:#fff;--on-accent-soft:#1e1a78}
@media (prefers-color-scheme:dark){:root{--bg:#121218;--surface:#1d1d24;--raised:#2a2a33;--border:#4a4a56;--text:#f8f7fc;--muted:#cfcfd9;--accent:#a9a6ff;--accent-soft:#37356e;--on-accent:#0b0b14;--on-accent-soft:#e4e3ff}}
html[data-scheme=light]{--bg:#f7f7fb;--surface:#fff;--raised:#eaeaf2;--border:#b6b6c4;--text:#111116;--muted:#3d3d46;--accent:#4f46e5;--accent-soft:#e3e2fb;--on-accent:#fff;--on-accent-soft:#1e1a78}
html[data-scheme=dark]{--bg:#121218;--surface:#1d1d24;--raised:#2a2a33;--border:#4a4a56;--text:#f8f7fc;--muted:#cfcfd9;--accent:#a9a6ff;--accent-soft:#37356e;--on-accent:#0b0b14;--on-accent-soft:#e4e3ff}
*{box-sizing:border-box}
body{margin:0;min-height:100vh;display:grid;place-items:center;background:var(--bg);color:var(--text);
 font:17px/1.5 Manrope,system-ui,-apple-system,"Segoe UI",sans-serif;padding:24px}
main{max-width:560px;width:100%;text-align:center}
h1{font-size:30px;margin:8px 0}
h2{font-size:22px;margin:0 0 12px}
p{color:var(--text);margin:6px 0}
a.button,button.button{display:inline-flex;align-items:center;justify-content:center;min-height:44px;margin-top:18px;padding:0 22px;border:0;border-radius:999px;
 background:var(--accent);color:var(--on-accent);text-decoration:none;font:inherit;font-weight:600;cursor:pointer}
a.button.tonal,button.button.tonal{background:var(--accent-soft);color:var(--on-accent-soft)}
.card{background:var(--surface);border:1px solid var(--border);border-radius:20px;padding:20px;margin-top:24px;text-align:left}
label{display:block;margin:14px 0 4px;color:var(--text);font-weight:600}
select,input{font:inherit;font-size:16px;min-height:44px;width:100%;padding:0 14px;border:1.5px solid var(--border);border-radius:12px;
 background:var(--surface);color:var(--text)}
select:focus,input:focus{outline:none;border-color:var(--accent)}
.row{display:flex;gap:12px}.row>div{flex:1}
.big{font-size:84px;line-height:1.1}
.meme{position:relative;margin:22px auto 0;width:min(100%,340px,46vh);aspect-ratio:1;border-radius:20px;
 background:var(--surface);border:1px solid var(--border);display:grid;place-items:center;overflow:hidden}
.meme .emoji{font-size:clamp(60px,18vh,150px)}
.meme span{position:absolute;left:8px;right:8px;font:900 clamp(15px,3.4vh,26px)/1.1 Impact,"Arial Black",sans-serif;color:#fff;
 text-transform:uppercase;text-shadow:-2px -2px 0 #000,2px -2px 0 #000,-2px 2px 0 #000,2px 2px 0 #000}
.meme .top{top:10px}.meme .bottom{bottom:10px}
.small{font-size:15px;color:var(--muted);margin-top:22px}
.hint{font-size:15px;color:var(--muted);margin:4px 0 0}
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
