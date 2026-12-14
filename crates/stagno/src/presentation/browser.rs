//! the window: html toolbar + tabs (one webview) over one content webview per tab (= python `stagno/ui/window.py`)
//! content speaks only duck:// ; http(s) etc. never loads -> duck://stagno/blocked

use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Icon, Window, WindowBuilder};
use wry::http::{header::CONTENT_TYPE, Response};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebView, WebViewBuilder};

use crate::application::browse::{detect_language, escape, language, parse, query_value, render, scheme, set_language, set_scheme, t, tf, Address, HOME};
use crate::application::fetcher::{load_internal, Config, Reply};
use crate::application::ports::KeyValueStore;

/// duck:// url + config -> answer (network, worker thread) ; wired in main
pub type Fetch = Box<dyn Fn(&str, &Config) -> Reply + Send + Sync>;

const CHROME: &str = include_str!("chrome.html");
const CHROME_H: f64 = 104.0;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug)]
pub enum UserEvent {
    Chrome(String),
    Title(u64, String),
    Url(u64, String),
    Loading(u64, bool),
    NewTab(String),
    Blocked(u64, String),
    Quit,
    Zoom(f64),
    CloseCurrent,
}

struct Tab {
    id: u64,
    view: WebView,
    title: String,
    url: String,
    loading: bool,
    zoom: f64,
}

pub struct Shared {
    pub settings: Arc<dyn KeyValueStore>,
    pub fetch: Fetch,
}

impl Shared {
    fn config(&self) -> Config {
        let d = Config::default();
        let s = &self.settings;
        Config { dns_server: s.get("dns_server").filter(|v| !v.is_empty()).unwrap_or(d.dns_server),
                 dns_port: s.get("dns_port").and_then(|v| v.parse().ok()).unwrap_or(d.dns_port),
                 relay_port: s.get("relay_port").and_then(|v| v.parse().ok()).unwrap_or(d.relay_port) }
    }
}

fn reply(r: Reply) -> Response<Cow<'static, [u8]>> {
    Response::builder().header(CONTENT_TYPE, r.content_type).header("Access-Control-Allow-Origin", "*").body(Cow::Owned(r.body)).unwrap()
}

fn html(text: String) -> Reply {
    Reply { content_type: "text/html; charset=utf-8".into(), body: text.into_bytes() }
}

/// duck://stagno/menu : settings, zoom, about, quit
fn menu_page(shared: &Shared) -> String {
    let c = shared.config();
    let s = &shared.settings;
    let theme = s.get("theme").unwrap_or_else(|| "system".into());
    let lang = s.get("language").unwrap_or_else(|| "auto".into());
    let opt = |v: &str, label: &str, cur: &str| format!("<option value=\"{v}\"{}>{}</option>", if v == cur { " selected" } else { "" }, escape(label));
    let body = format!(
        "<div class=big>🦆</div><h1>Stagno</h1><p>{about}</p><p class=small>{version}</p>\
         <p><a class=\"button tonal\" href=\"duck://stagno/zoom?d=in\">{zin}</a> <a class=\"button tonal\" href=\"duck://stagno/zoom?d=out\">{zout}</a> <a class=\"button tonal\" href=\"duck://stagno/zoom?d=reset\">{zreset}</a></p>\
         <form class=card action=\"duck://stagno/save\" method=get>\
         <h2>{settings}</h2>\
         <label for=theme>{appearance}</label><select id=theme name=theme>{t1}{t2}{t3}</select>\
         <label for=language>{language}</label><select id=language name=language>{l1}{l2}{l3}{l4}</select><p class=hint>{restart}</p>\
         <p class=small>{advanced}</p>\
         <label for=dns_server>{dns}</label><input id=dns_server name=dns_server value=\"{dv}\">\
         <div class=row><div><label for=dns_port>{dport}</label><input id=dns_port name=dns_port value=\"{dp}\" inputmode=numeric></div>\
         <div><label for=relay_port>{rport}</label><input id=relay_port name=relay_port value=\"{rp}\" inputmode=numeric></div></div>\
         <button class=button type=submit>OK</button></form>\
         <p><a class=\"button tonal\" href=\"duck://stagno/close\">{close}</a> <a class=\"button tonal\" href=\"duck://stagno/quit\">{quit}</a></p>",
        about = escape(&t("Stagno is the DuckNet browser. It speaks DUCK/1, not HTTP.")), version = escape(&tf("Version {version}", &[("version", VERSION)])),
        zin = escape(&t("Zoom in")), zout = escape(&t("Zoom out")), zreset = escape(&t("Reset zoom")), settings = escape(&t("Settings")),
        appearance = escape(&t("Appearance")), t1 = opt("system", &t("System"), &theme), t2 = opt("light", &t("Light"), &theme), t3 = opt("dark", &t("Dark"), &theme),
        language = escape(&t("Language")), l1 = opt("auto", &t("Automatic"), &lang), l2 = opt("en", "English", &lang), l3 = opt("it", "Italiano", &lang),
        l4 = opt("ru", "Русский", &lang), restart = escape(&t("Restart Stagno to change the language.")),
        advanced = escape(&t("Advanced: only change these to try DuckNet on your own machine.")), dns = escape(&t("DuckNet DNS server")),
        dv = escape(&c.dns_server), dport = escape(&t("DNS port")), dp = c.dns_port, rport = escape(&t("Relay port")), rp = c.relay_port,
        close = escape(&t("Close tab")), quit = escape(&t("Quit")));
    render(&t("Menu"), &body)
}

/// duck:// requests: internal pages here, the rest over ducknet (on a worker thread)
fn serve(shared: Arc<Shared>, proxy: EventLoopProxy<UserEvent>, url: String) -> Reply {
    if let Some(rest) = url.strip_prefix("duck://stagno") {
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        match path {
            "/menu" => return html(menu_page(&shared)),
            p if p.starts_with("/font/") => {
                // suite font for own pages ; bytes = kit's Manrope
                let body: &[u8] = match &p[6..] {
                    "medium" => include_bytes!("../../../kit/assets/Manrope-Medium.ttf"),
                    "semibold" => include_bytes!("../../../kit/assets/Manrope-SemiBold.ttf"),
                    "bold" => include_bytes!("../../../kit/assets/Manrope-Bold.ttf"),
                    _ => include_bytes!("../../../kit/assets/Manrope-Regular.ttf"),
                };
                return Reply { content_type: "font/ttf".into(), body: body.to_vec() };
            }
            "/quit" => {
                let _ = proxy.send_event(UserEvent::Quit);
                return html(render("Stagno", ""));
            }
            "/close" => {
                let _ = proxy.send_event(UserEvent::CloseCurrent);
                return html(render("Stagno", ""));
            }
            "/zoom" => {
                let d = match query_value(query, "d").as_deref() {
                    Some("in") => 0.1,
                    Some("out") => -0.1,
                    _ => 0.0,
                };
                let _ = proxy.send_event(UserEvent::Zoom(d));
                return html(menu_page(&shared));
            }
            "/save" => {
                for k in ["theme", "language", "dns_server", "dns_port", "relay_port"] {
                    if let Some(v) = query_value(query, k) {
                        shared.settings.set(k, Some(v.trim()));
                    }
                }
                let th = shared.settings.get("theme").unwrap_or_default();
                set_scheme(&th);
                return html(menu_page(&shared));
            }
            _ => return load_internal(rest),
        }
    }
    let c = shared.config();
    (shared.fetch)(&url, &c)
}

fn blocked_target(url: &str) -> String {
    let enc: String = url.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("duck://stagno/blocked?url={enc}")
}

pub struct Browser {
    window: Window,
    chrome: WebView,
    tabs: Vec<Tab>,
    current: usize,
    next_id: u64,
    proxy: EventLoopProxy<UserEvent>,
    shared: Arc<Shared>,
    #[cfg(target_os = "linux")]
    content_box: gtk::Box,
}

impl Browser {
    fn content_bounds(&self) -> Rect {
        let size = self.window.inner_size().to_logical::<f64>(self.window.scale_factor());
        Rect { position: LogicalPosition::new(0.0, CHROME_H).into(), size: LogicalSize::new(size.width, (size.height - CHROME_H).max(1.0)).into() }
    }

    fn new_tab(&mut self, url: &str) {
        let id = self.next_id;
        self.next_id += 1;
        let p = self.proxy.clone();
        let p_title = self.proxy.clone();
        let p_load = self.proxy.clone();
        let p_new = Mutex::new(self.proxy.clone());
        let p_nav = self.proxy.clone();
        let shared = self.shared.clone();
        let builder = WebViewBuilder::new()
            .with_url(url)
            .with_asynchronous_custom_protocol("duck".into(), move |_id, req, responder| {
                let (shared, p) = (shared.clone(), p.clone());
                let url = req.uri().to_string();
                std::thread::spawn(move || responder.respond(reply(serve(shared, p, url))));
            })
            .with_navigation_handler(move |url| {
                let low = url.to_lowercase();
                if low.starts_with("duck:") || low.starts_with("about:") || low.starts_with("data:") || low.starts_with("blob:") {
                    return true;
                }
                let _ = p_nav.send_event(UserEvent::Blocked(id, url));
                false
            })
            .with_new_window_req_handler(move |url, _| {
                let _ = p_new.lock().unwrap().send_event(UserEvent::NewTab(url));
                NewWindowResponse::Deny
            })
            .with_document_title_changed_handler(move |title| {
                let _ = p_title.send_event(UserEvent::Title(id, title));
            })
            .with_on_page_load_handler(move |e, url| {
                let _ = p_load.send_event(UserEvent::Url(id, url));
                let _ = p_load.send_event(UserEvent::Loading(id, matches!(e, PageLoadEvent::Started)));
            });
        #[cfg(target_os = "linux")]
        let view = {
            use wry::WebViewBuilderExtUnix;
            builder.build_gtk(&self.content_box)
        };
        #[cfg(not(target_os = "linux"))]
        let view = builder.with_bounds(self.content_bounds()).build_as_child(&self.window);
        let Ok(view) = view else { return };
        self.tabs.push(Tab { id, view, title: String::new(), url: url.into(), loading: true, zoom: 1.0 });
        self.select(self.tabs.len() - 1);
    }

    fn select(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.current = i;
        for (k, t) in self.tabs.iter().enumerate() {
            let _ = t.view.set_visible(k == i);
        }
        let _ = self.tabs[i].view.focus();
        self.refresh();
    }

    fn close(&mut self, i: usize) -> bool {
        if self.tabs.len() <= 1 {
            return false;
        }
        let i = i.min(self.tabs.len() - 1);
        let t = self.tabs.remove(i);
        drop(t);
        let next = if self.current >= self.tabs.len() { self.tabs.len() - 1 } else { self.current.min(self.tabs.len() - 1) };
        self.select(next);
        true
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.current]
    }

    fn go(&mut self, text: &str) {
        let target = match parse(text) {
            Address::Duck(u) | Address::Internal(u) => u,
            Address::Blocked(u) => blocked_target(&u),
            Address::Invalid => {
                let _ = self.chrome.evaluate_script(&format!("alert({})", json!(t("That doesn't look like a DuckNet address."))));
                return;
            }
        };
        let _ = self.tab().view.load_url(&target);
    }

    fn refresh(&self) {
        let words = json!({"back": t("Back"), "forward": t("Forward"), "reload": t("Reload"), "home": t("Home"), "menu": t("Menu"), "newtab": t("New tab"),
                           "close": t("Close tab"), "placeholder": t("Type a .duck name, e.g. pippo.duck")});
        let tabs: Vec<Value> = self.tabs.iter().map(|t| json!({"title": t.title, "url": t.url})).collect();
        let cur = self.tab();
        let address = if cur.url == HOME { String::new() } else { cur.url.clone() };
        let state = json!({"tabs": tabs, "current": self.current, "address": address, "loading": cur.loading, "words": words, "scheme": scheme()});
        let _ = self.chrome.evaluate_script(&format!("render({state})"));
        let title = if cur.title.is_empty() { "Stagno".to_string() } else { format!("{} — Stagno", cur.title) };
        self.window.set_title(&title);
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// true = quit
    fn handle(&mut self, e: UserEvent) -> bool {
        match e {
            UserEvent::Chrome(msg) => {
                let v: Value = serde_json::from_str(&msg).unwrap_or(Value::Null);
                let tab = v["tab"].as_i64();
                match v["op"].as_str().unwrap_or("") {
                    "ready" | "refresh" => self.refresh(),
                    "back" => { let _ = self.tab().view.evaluate_script("history.back()"); }
                    "forward" => { let _ = self.tab().view.evaluate_script("history.forward()"); }
                    "reload" => { let _ = self.tab().view.evaluate_script("location.reload()"); }
                    "home" => { let _ = self.tab().view.load_url(HOME); }
                    "go" => self.go(v["text"].as_str().unwrap_or("")),
                    "new" => self.new_tab(HOME),
                    "select" => self.select(tab.unwrap_or(0) as usize),
                    "close" => {
                        let i = tab.filter(|t| *t >= 0).map(|t| t as usize).unwrap_or(self.current);
                        if !self.close(i) {
                            return true;
                        }
                    }
                    "menu" | "settings" => { let _ = self.tab().view.load_url("duck://stagno/menu"); }
                    "quit" => return true,
                    _ => {}
                }
            }
            UserEvent::Title(id, title) => {
                if let Some(i) = self.index_of(id) {
                    self.tabs[i].title = title;
                    self.refresh();
                }
            }
            UserEvent::Url(id, url) => {
                if let Some(i) = self.index_of(id) {
                    self.tabs[i].url = url;
                    self.refresh();
                }
            }
            UserEvent::Loading(id, on) => {
                if let Some(i) = self.index_of(id) {
                    self.tabs[i].loading = on;
                    self.refresh();
                }
            }
            UserEvent::NewTab(url) => {
                let low = url.to_lowercase();
                let target = if low.starts_with("duck:") { url } else { blocked_target(&url) };
                self.new_tab(&target);
            }
            UserEvent::Blocked(id, url) => {
                if let Some(i) = self.index_of(id) {
                    let _ = self.tabs[i].view.load_url(&blocked_target(&url));
                }
            }
            UserEvent::Zoom(d) => {
                let i = self.current;
                let z = if d == 0.0 { 1.0 } else { (self.tabs[i].zoom + d).clamp(0.3, 3.0) };
                self.tabs[i].zoom = z;
                let _ = self.tabs[i].view.zoom(z);
            }
            UserEvent::CloseCurrent => {
                if !self.close(self.current) {
                    return true;
                }
            }
            UserEvent::Quit => return true,
        }
        false
    }
}

fn icon(svg: &[u8]) -> Option<Icon> {
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()).ok()?;
    let mut pix = resvg::tiny_skia::Pixmap::new(64, 64)?;
    let s = 64.0 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(s, s), &mut pix.as_mut());
    // tiny-skia = premultiplied ; icon wants straight alpha
    let rgba: Vec<u8> = pix.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }).collect();
    Icon::from_rgba(rgba, 64, 64).ok()
}

pub fn run(settings: Arc<dyn KeyValueStore>, fetch: Fetch, start: Vec<String>, svg: &[u8]) -> Result<(), String> {
    let lang = settings.get("language").filter(|l| l != "auto").unwrap_or_else(|| detect_language(&|k| std::env::var(k).ok()));
    set_language(&lang);
    set_scheme(&settings.get("theme").unwrap_or_default());
    let _ = language();
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new().with_title("Stagno").with_inner_size(LogicalSize::new(1100.0, 680.0)).with_min_inner_size(LogicalSize::new(560.0, 360.0))
        .with_window_icon(icon(svg)).build(&event_loop).map_err(|e| e.to_string())?;
    let p = proxy.clone();
    let chrome_builder = WebViewBuilder::new().with_html(CHROME).with_ipc_handler(move |req| {
        let _ = p.send_event(UserEvent::Chrome(req.body().clone()));
    });
    #[cfg(target_os = "linux")]
    let (chrome, content_box) = {
        use gtk::prelude::*;
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window.default_vbox().ok_or("no gtk box")?;
        let top = gtk::Box::new(gtk::Orientation::Vertical, 0);
        top.set_size_request(-1, CHROME_H as i32);
        vbox.pack_start(&top, false, false, 0);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        vbox.pack_start(&content, true, true, 0);
        vbox.show_all();
        (chrome_builder.build_gtk(&top).map_err(|e| e.to_string())?, content)
    };
    #[cfg(not(target_os = "linux"))]
    let chrome = {
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        chrome_builder.with_bounds(Rect { position: LogicalPosition::new(0.0, 0.0).into(), size: LogicalSize::new(size.width, CHROME_H).into() })
            .build_as_child(&window).map_err(|e| e.to_string())?
    };
    let mut b = Browser { window, chrome, tabs: vec![], current: 0, next_id: 1, proxy, shared: Arc::new(Shared { settings, fetch }),
                          #[cfg(target_os = "linux")] content_box };
    let start = if start.is_empty() { vec![HOME.to_string()] } else { start };
    for u in start {
        let target = match parse(&u) {
            Address::Duck(x) | Address::Internal(x) => x,
            Address::Blocked(x) => blocked_target(&x),
            Address::Invalid => HOME.into(),
        };
        b.new_tab(&target);
    }
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(e) => {
                if b.handle(e) {
                    *flow = ControlFlow::Exit;
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                #[cfg(not(target_os = "linux"))]
                {
                    let size = b.window.inner_size().to_logical::<f64>(b.window.scale_factor());
                    let _ = b.chrome.set_bounds(Rect { position: LogicalPosition::new(0.0, 0.0).into(), size: LogicalSize::new(size.width, CHROME_H).into() });
                    let r = b.content_bounds();
                    for t in &b.tabs {
                        let _ = t.view.set_bounds(r);
                    }
                }
            }
            _ => {}
        }
    });
}
