//! main window: accounts + folders | conversations | reader ; compose, accounts, settings (= python `presentation/*`)
//! network on worker threads -> `Event` channel -> ui thread

use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use chrono::{Local, NaiveDateTime};
use egui::{Color32, Rect, Sense, Ui, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::forms as f;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::i18n::{t, tf};
use crate::application::errors::AppError;
use crate::application::ports::{KeyValueStore, PictureFetch};
use crate::application::records::*;
use crate::application::services::MailService;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HOMEPAGE: &str = "https://github.com/Quezka/missive";
const GAP: f32 = 10.0;
/// seconds to take a message back after Send
const SEND_DELAY: u64 = 8;
pub const CHECK_CHOICES: [i64; 6] = [2, 5, 10, 15, 30, 0];
const DEFAULT_CHECK: i64 = 5;

#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    AllInboxes,
    Folder(i64, String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Mail,
    Settings,
}

enum Event {
    Synced(Result<SyncReport, AppError>),
    Progress(String),
    Opened(u64, Result<MessageRecord, AppError>),
    Sent(DraftRecord, Result<(), AppError>),
    Pushed(Vec<String>),
    Checked(Result<AccountDraft, AppError>),
    Picture(String, Option<Vec<u8>>),
    Ahead,
}

#[derive(Clone)]
struct Compose {
    draft: DraftRecord,
    show_cc: bool,
    ask: Option<&'static str>,
}

#[derive(Clone, Default)]
struct AccountForm {
    draft: AccountDraft,
    host_edited: bool,
    smtp_edited: bool,
    show_server: bool,
    busy: bool,
    error: String,
}

pub struct MissiveWindow {
    pub svc: Arc<MailService>,
    settings: Box<dyn KeyValueStore>,
    pictures: Arc<dyn PictureFetch>,
    pub page: Page,
    pub scope: Scope,
    query: String,
    list: Vec<ThreadRecord>,
    list_dirty: bool,
    folders: Vec<FolderRecord>,
    accounts: Vec<AccountRecord>,
    selected: BTreeSet<String>,
    current: Option<String>,
    record: Option<MessageRecord>,
    reading: bool,
    load_images: bool,
    open_seq: u64,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    ctx: Option<egui::Context>,
    syncing: Option<Arc<AtomicBool>>,
    status: String,
    compose: Option<Compose>,
    pending: Option<(DraftRecord, Instant)>,
    account_form: Option<AccountForm>,
    remove: Option<i64>,
    problem: Option<String>,
    link: Option<String>,
    textures: HashMap<String, Option<egui::TextureHandle>>,
    next_check: Option<Instant>,
    pub demo: bool,
}

fn hex(c: &str) -> Color32 {
    f::hex_color(c).unwrap_or(Color32::from_rgb(0x5b, 0x5b, 0xd6))
}

/// today -> 14:05 ; this week -> Mon ; else 3 Dec
fn when(d: &NaiveDateTime) -> String {
    let now = Local::now().naive_local();
    if d.date() == now.date() {
        d.format("%H:%M").to_string()
    } else if (now.date() - d.date()).num_days() < 7 && d.date() < now.date() {
        t(&d.format("%a").to_string())
    } else if d.date().format("%Y").to_string() == now.format("%Y").to_string() {
        d.format("%-d %b").to_string()
    } else {
        d.format("%-d %b %Y").to_string()
    }
}

fn folder_glyph(role: &str) -> &'static str {
    match role {
        "inbox" => "mail",
        "sent" => "send",
        "drafts" => "edit",
        "trash" => "trash",
        "junk" => "alert",
        "archive" => "folder",
        _ => "folder",
    }
}

fn folder_title(f: &FolderRecord) -> String {
    match f.role.as_str() {
        "inbox" => t("Inbox"),
        "sent" => t("Sent"),
        "drafts" => t("Drafts"),
        "trash" => t("Trash"),
        "junk" => t("Junk"),
        "archive" if f.title.eq_ignore_ascii_case("archive") => t("Archive"),
        _ => f.title.clone(),
    }
}

impl MissiveWindow {
    pub fn new(svc: Arc<MailService>, settings: Box<dyn KeyValueStore>, pictures: Arc<dyn PictureFetch>, auto_sync: bool) -> Self {
        let (tx, rx) = channel();
        let mut w = MissiveWindow { svc, settings, pictures, page: Page::Mail, scope: Scope::AllInboxes, query: String::new(), list: vec![], list_dirty: true,
                                    folders: vec![], accounts: vec![], selected: BTreeSet::new(), current: None, record: None, reading: false, load_images: false,
                                    open_seq: 0, tx, rx, ctx: None, syncing: None, status: String::new(), compose: None, pending: None, account_form: None,
                                    remove: None, problem: None, link: None, textures: HashMap::new(), next_check: None, demo: false };
        w.refresh_folders();
        if auto_sync {
            w.next_check = Some(Instant::now() + Duration::from_millis(400));
        }
        w
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        self.settings.get(key)
    }

    fn check_minutes(&self) -> i64 {
        self.settings.get("mail.check_minutes").and_then(|v| v.parse().ok()).filter(|v| CHECK_CHOICES.contains(v)).unwrap_or(DEFAULT_CHECK)
    }

    fn spawn(&self, job: impl FnOnce(&MailService, &Sender<Event>) + Send + 'static) {
        let svc = self.svc.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            job(&svc, &tx);
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    fn refresh_folders(&mut self) {
        self.accounts = self.svc.accounts();
        self.folders = self.svc.folders();
        self.list_dirty = true;
    }

    fn reload_list(&mut self) {
        let (aid, folder) = match &self.scope {
            Scope::AllInboxes => (None, None),
            Scope::Folder(a, f) => (Some(*a), Some(f.clone())),
        };
        self.list = if matches!(self.scope, Scope::AllInboxes) && self.query.trim().is_empty() {
            let mut all: Vec<ThreadRecord> = self.folders.iter().filter(|f| f.role == "inbox").flat_map(|f| self.svc.threads(Some(f.account_id), Some(&f.name), "")).collect();
            all.sort_by(|a, b| b.latest.cmp(&a.latest));
            all
        } else {
            self.svc.threads(aid, folder.as_deref(), &self.query)
        };
        self.selected.retain(|id| self.list.iter().any(|t| &t.id == id));
        self.list_dirty = false;
    }

    // ---- actions ----

    pub fn sync(&mut self) {
        if self.syncing.is_some() || self.accounts.is_empty() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.syncing = Some(stop.clone());
        self.status = t("Checking for new mail…");
        self.spawn(move |svc, tx| {
            let tx2 = tx.clone();
            let r = svc.sync(None, |account, _folder, _new| {
                let _ = tx2.send(Event::Progress(tf("Checking {name}…", &[("name", account)])));
                !stop.load(Ordering::SeqCst)
            });
            let _ = tx.send(Event::Synced(r));
            if !stop.load(Ordering::SeqCst) {
                svc.prefetch(30, || stop.load(Ordering::SeqCst));
                let _ = tx.send(Event::Ahead);
            }
        });
    }

    fn open_thread(&mut self, t: &ThreadRecord) {
        self.current = Some(t.id.clone());
        let Some(key) = t.keys.last().cloned() else { return };
        self.open_key(key);
    }

    fn open_key(&mut self, key: Key) {
        self.open_seq += 1;
        let seq = self.open_seq;
        let load = self.load_images;
        if self.svc.opens_instantly(&key, load) {
            let r = self.svc.open(&key, load, true);
            self.opened(r);
        } else {
            self.reading = true;
            self.spawn(move |svc, tx| {
                let _ = tx.send(Event::Opened(seq, svc.open(&key, load, true)));
            });
        }
    }

    fn opened(&mut self, r: Result<MessageRecord, AppError>) {
        self.reading = false;
        match r {
            Ok(m) => {
                let keys: Vec<Key> = self.list.iter().find(|t| Some(&t.id) == self.current.as_ref()).map(|t| t.keys.clone()).unwrap_or_default();
                if let Some(updated) = self.svc.thread_for(&keys) {
                    if let Some(row) = self.list.iter_mut().find(|t| t.id == updated.id) {
                        *row = updated;
                    }
                }
                self.folders = self.svc.folders();
                if self.load_images {
                    self.fetch_pictures(&m.images);
                }
                self.record = Some(m);
                self.fetch_neighbours();
            }
            Err(e) => self.status = tf("Couldn't load this message: {why}", &[("why", e.message())]),
        }
    }

    /// next letters down the list, fetched ahead
    fn fetch_neighbours(&mut self) {
        let Some(i) = self.list.iter().position(|t| Some(&t.id) == self.current.as_ref()) else { return };
        let keys: Vec<Key> = self.list.iter().skip(i + 1).take(3).filter_map(|t| t.keys.last().cloned()).collect();
        if keys.iter().any(|k| self.svc.needs_fetch(k)) {
            self.spawn(move |svc, tx| {
                svc.fetch_ahead(&keys, || false);
                let _ = tx.send(Event::Ahead);
            });
        }
    }

    fn fetch_pictures(&mut self, urls: &[String]) {
        for u in urls {
            if self.textures.contains_key(u) {
                continue;
            }
            self.textures.insert(u.clone(), None);
            let (u, pics, tx, ctx) = (u.clone(), self.pictures.clone(), self.tx.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Event::Picture(u.clone(), pics.fetch(&u)));
                if let Some(c) = ctx {
                    c.request_repaint();
                }
            });
        }
    }

    fn selected_keys(&self) -> Vec<Key> {
        let ids: BTreeSet<&String> = if self.selected.is_empty() { self.current.iter().collect() } else { self.selected.iter().collect() };
        self.list.iter().filter(|t| ids.contains(&t.id)).flat_map(|t| t.keys.clone()).collect()
    }

    fn mark(&mut self, seen: bool) {
        let keys = self.selected_keys();
        let changed = self.svc.mark_seen(&keys, seen);
        self.after_change();
        if !changed.is_empty() && !self.demo {
            self.spawn(move |svc, tx| {
                let _ = tx.send(Event::Pushed(svc.push_seen(&changed, seen)));
            });
        }
    }

    fn delete_selected(&mut self) {
        let keys = self.selected_keys();
        if keys.is_empty() {
            return;
        }
        let plan = self.svc.delete(&keys);
        if self.record.as_ref().is_some_and(|r| keys.contains(&r.key())) {
            self.record = None;
            self.current = None;
        }
        self.selected.clear();
        self.after_change();
        if !self.demo {
            self.spawn(move |svc, tx| {
                let _ = tx.send(Event::Pushed(svc.push_delete(&plan)));
            });
        }
    }

    fn toggle_flag(&mut self) {
        let Some(r) = &self.record else { return };
        let key = r.key();
        match self.svc.toggle_flag(&key) {
            Ok(on) => {
                if let Some(r) = self.record.as_mut() {
                    r.flagged = on;
                }
                self.after_change();
            }
            Err(e) => self.problem = Some(e.message().into()),
        }
    }

    fn after_change(&mut self) {
        self.folders = self.svc.folders();
        self.list_dirty = true;
    }

    fn open_composer(&mut self, d: Result<DraftRecord, AppError>) {
        match d {
            Ok(draft) => {
                let show_cc = !draft.cc.is_empty() || !draft.bcc.is_empty();
                self.compose = Some(Compose { draft, show_cc, ask: None });
            }
            Err(e) => self.problem = Some(t(e.message())),
        }
    }

    fn compose_new(&mut self) {
        let aid = match &self.scope {
            Scope::Folder(a, _) => Some(*a),
            _ => None,
        };
        let d = self.svc.new_draft(aid);
        self.open_composer(d);
    }

    fn queue_send(&mut self, draft: DraftRecord) {
        if let Some((old, _)) = self.pending.take() {
            self.send_now(old);
        }
        self.pending = Some((draft, Instant::now() + Duration::from_secs(SEND_DELAY)));
    }

    fn send_now(&mut self, draft: DraftRecord) {
        self.status = t("Sending…");
        self.spawn(move |svc, tx| {
            let r = svc.send(&draft);
            let _ = tx.send(Event::Sent(draft, r));
        });
    }

    fn handle(&mut self, e: Event) {
        match e {
            Event::Progress(s) => self.status = s,
            Event::Synced(r) => {
                self.syncing = None;
                self.refresh_folders();
                match r {
                    Ok(rep) => {
                        let mut s = tf("Checked at {time}", &[("time", &Local::now().format("%H:%M").to_string())]);
                        if rep.new > 0 {
                            s = format!("{} · {s}", tf("{n} new message(s)", &[("n", &rep.new.to_string())]));
                        }
                        if !rep.problems.is_empty() {
                            s = format!("{s}\n{}", t("Some folders couldn't be read"));
                        }
                        self.status = s;
                    }
                    Err(e) => self.status = format!("{}\n{}", t("Couldn't check for new mail"), e.message()),
                }
            }
            Event::Opened(seq, r) => {
                if seq == self.open_seq {
                    self.opened(r);
                }
            }
            Event::Sent(draft, r) => match r {
                Ok(()) => {
                    self.status = t("Message sent");
                    self.refresh_folders();
                }
                Err(e) => {
                    self.status = t("Couldn't send the message");
                    self.problem = Some(tf("The message wasn't sent:\n\n{why}", &[("why", e.message())]));
                    self.compose = Some(Compose { show_cc: !draft.cc.is_empty() || !draft.bcc.is_empty(), draft, ask: None });
                }
            },
            Event::Pushed(problems) => {
                if !problems.is_empty() {
                    self.problem = Some(format!("{}\n\n{}", t("The server didn't take every change"), problems.join("\n")));
                }
            }
            Event::Checked(r) => {
                let Some(form) = self.account_form.as_mut() else { return };
                form.busy = false;
                match r.and_then(|d| self.svc.add_new_account(&d)) {
                    Ok(_) => {
                        self.account_form = None;
                        self.refresh_folders();
                        self.sync();
                    }
                    Err(e) => form.error = t(e.message()),
                }
            }
            Event::Picture(url, bytes) => {
                let tex = bytes.and_then(|b| image::load_from_memory(&b).ok()).and_then(|img| {
                    let rgba = img.to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba);
                    self.ctx.as_ref().map(|c| c.load_texture(url.clone(), ci, Default::default()))
                });
                self.textures.insert(url, tex);
            }
            Event::Ahead => self.list_dirty = true,
        }
    }

    // ---- frame ----

    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens) {
        if self.ctx.is_none() {
            self.ctx = Some(ui.ctx().clone());
        }
        while let Ok(e) = self.rx.try_recv() {
            self.handle(e);
        }
        if let Some(at) = self.next_check {
            if Instant::now() >= at {
                self.sync();
                let m = self.check_minutes();
                self.next_check = if m > 0 { Some(Instant::now() + Duration::from_secs(m as u64 * 60)) } else { None };
            } else {
                ui.ctx().request_repaint_after(at - Instant::now());
            }
        }
        if let Some((draft, at)) = self.pending.clone() {
            if Instant::now() >= at {
                self.pending = None;
                self.send_now(draft);
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
        }
        if self.list_dirty {
            self.reload_list();
        }
        self.keys(ui);
        egui::Frame::new().fill(th.bg).inner_margin(egui::Margin::same(GAP as i8)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let area = ui.available_rect_before_wrap();
            ui.allocate_rect(area, Sense::hover());
            let side_w = if area.width() >= 980.0 { 250.0 } else { 200.0 };
            let side = Rect::from_min_size(area.min, Vec2::new(side_w, area.height()));
            let rest = Rect::from_min_max(egui::pos2(side.right() + GAP, area.top()), area.max);
            place(ui, side, |ui| self.sidebar(ui, th));
            match self.page {
                Page::Settings => {
                    // no panel fill <- surface on surface hid the cards
                    place(ui, rest.shrink2(Vec2::new(10.0, 4.0)), |ui| self.settings_page(ui, th));
                }
                Page::Mail => {
                    let list_w = (rest.width() * 0.4).clamp(300.0, 460.0);
                    let list = Rect::from_min_size(rest.min, Vec2::new(list_w, rest.height()));
                    let reader = Rect::from_min_max(egui::pos2(list.right() + GAP, rest.top()), rest.max);
                    for r in [list, reader] {
                        ui.painter().rect_filled(r, 20.0, th.surface);
                    }
                    place(ui, list.shrink2(Vec2::new(10.0, 14.0)), |ui| self.thread_list(ui, th));
                    place(ui, reader.shrink(20.0), |ui| self.reader(ui, th));
                }
            }
        });
        self.undo_bar(ui, th);
        self.dialogs(ui.ctx(), th);
    }

    fn sidebar(&mut self, ui: &mut Ui, th: &Tokens) {
        ui.horizontal(|ui| {
            ui.label(w::text("Missive", 26.0, th.text, Weight::Bold));
        });
        ui.add_space(8.0);
        if !self.accounts.is_empty() && w::button(ui, th, &t("New message"), Some("edit"), Kind::Filled, 46.0) {
            self.compose_new();
        }
        ui.add_space(8.0);
        let foot = 120.0;
        egui::ScrollArea::vertical().id_salt("nav").max_height((ui.available_height() - foot).max(80.0)).auto_shrink([false, true]).show(ui, |ui| {
            let unread_all: usize = self.folders.iter().filter(|f| f.role == "inbox").map(|f| f.unread).sum();
            let label = if unread_all > 0 { format!("{}  ·  {unread_all}", t("All inboxes")) } else { t("All inboxes") };
            if w::sidebar_item(ui, th, "mail", &label, self.page == Page::Mail && self.scope == Scope::AllInboxes) {
                self.go(Scope::AllInboxes);
            }
            for a in self.accounts.clone() {
                ui.add_space(10.0);
                let head = ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 6.0, hex(&a.color));
                    ui.label(w::text(&a.name, 15.0, th.muted, Weight::SemiBold));
                }).response.interact(Sense::click());
                f::context_menu(th, &head, |ui| {
                    if f::menu_item(ui, th, Some("delete"), &t("Remove…"), true) {
                        self.remove = Some(a.id);
                    }
                });
                for fo in self.folders.clone().iter().filter(|f| f.account_id == a.id) {
                    let scope = Scope::Folder(a.id, fo.name.clone());
                    let name = if fo.unread > 0 { format!("{}  ·  {}", folder_title(fo), fo.unread) } else { folder_title(fo) };
                    if w::sidebar_item(ui, th, folder_glyph(&fo.role), &name, self.page == Page::Mail && self.scope == scope) {
                        self.go(scope);
                    }
                }
            }
            if self.accounts.is_empty() {
                ui.label(w::text(t("No account yet."), 16.0, th.muted, Weight::Regular));
            }
        });
        ui.add_space(6.0);
        if !self.status.is_empty() {
            ui.label(w::text(&self.status, 14.0, th.muted, Weight::Regular));
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                if f::inline_button(ui, th, &t("Add account"), Kind::Tonal) {
                    self.add_account();
                }
                if tip_icon(ui, th, "settings", th.text, &t("Settings")) {
                    self.page = if self.page == Page::Settings { Page::Mail } else { Page::Settings };
                }
            });
        });
    }

    fn go(&mut self, scope: Scope) {
        self.page = Page::Mail;
        if self.scope != scope {
            self.scope = scope;
            self.selected.clear();
            self.list_dirty = true;
        }
    }

    fn add_account(&mut self) {
        self.account_form = Some(AccountForm { draft: AccountDraft { port: 993, smtp_port: 587, auth: "password".into(), ..Default::default() }, ..Default::default() });
    }

    fn scope_title(&self) -> String {
        match &self.scope {
            Scope::AllInboxes => t("All inboxes"),
            Scope::Folder(a, n) => {
                let f = self.folders.iter().find(|f| f.account_id == *a && &f.name == n);
                let acc = self.accounts.iter().find(|x| x.id == *a).map(|x| x.name.clone()).unwrap_or_default();
                format!("{} · {acc}", f.map(folder_title).unwrap_or_else(|| n.clone()))
            }
        }
    }

    fn thread_list(&mut self, ui: &mut Ui, th: &Tokens) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(w::text(self.scope_title(), 20.0, th.text, Weight::Bold));
                let unread: usize = self.list.iter().map(|t| t.unread).sum();
                ui.label(w::text(if unread > 0 { tf("{n} unread", &[("n", &unread.to_string())]) } else { t("Nothing unread") }, 15.0, th.muted, Weight::Medium));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if tip_icon(ui, th, "refresh", th.text, &t("Check now")) {
                    self.sync();
                }
                if tip_icon(ui, th, "checklist", th.text, &t("Select all")) {
                    self.selected = self.list.iter().map(|t| t.id.clone()).collect();
                }
            });
        });
        if self.syncing.is_some() {
            w::indeterminate(ui, th);
        }
        let search = f::search(ui, th, &mut self.query, &t("Search mail…"));
        if search.changed() {
            self.list_dirty = true;
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
            search.request_focus();
        }
        if !self.selected.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(w::text(tf("{n} conversations selected", &[("n", &self.selected.len().to_string())]), 15.0, th.accent, Weight::SemiBold));
                if w::tool_button(ui, th, Some("check"), &t("Mark as read"), false).clicked() {
                    self.mark(true);
                }
                if w::tool_button(ui, th, Some("mail"), &t("Mark as unread"), false).clicked() {
                    self.mark(false);
                }
                if w::tool_button(ui, th, Some("delete"), &t("Delete"), false).clicked() {
                    self.delete_selected();
                }
                if w::tool_button(ui, th, Some("x"), "", false).on_hover_text(t("Clear the selection (Esc)")).clicked() {
                    self.selected.clear();
                }
            });
        }
        ui.add_space(4.0);
        if self.list.is_empty() {
            ui.add_space(30.0);
            let action = if self.accounts.is_empty() { None } else { Some(t("Check now")) };
            if w::empty_state(ui, th, "folder", &t("Nothing here yet"), action.as_deref()) {
                self.sync();
            }
            return;
        }
        let rows = self.list.clone();
        let all_view = self.scope == Scope::AllInboxes;
        let colors: HashMap<i64, Color32> = self.accounts.iter().map(|a| (a.id, hex(&a.color))).collect();
        let mut clicked: Option<(ThreadRecord, bool)> = None;
        let mut menu: Option<(&'static str, ThreadRecord)> = None;
        egui::ScrollArea::vertical().id_salt("threads").auto_shrink([false, false]).show_rows(ui, 88.0, rows.len(), |ui, range| {
            for t in &rows[range] {
                let chosen = self.selected.contains(&t.id) || Some(&t.id) == self.current.as_ref();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 84.0), Sense::click());
                let p = ui.painter_at(rect);
                w::row_fill(ui, th, rect, &resp, chosen);
                let left = rect.left() + 12.0;
                if all_view {
                    p.rect_filled(Rect::from_min_size(egui::pos2(rect.left() + 3.0, rect.top() + 14.0), Vec2::new(3.0, 56.0)), 2.0, colors.get(&t.account_id).copied().unwrap_or(th.accent));
                }
                // marks column @ right, row of subject: unread dot, then flag, clip leftwards ; text stops before it
                let mark_y = rect.top() + 46.0;
                let mut gx = rect.right() - 14.0;
                let mut marks = 0.0;
                if t.unread > 0 {
                    p.circle_filled(egui::pos2(gx, mark_y), 5.0, th.accent);
                    gx -= 22.0;
                    marks += 22.0;
                }
                if t.flagged {
                    quezka_kit::icons::icon(&p, Rect::from_center_size(egui::pos2(gx, mark_y), Vec2::splat(18.0)), "flag-fill", true, th.danger);
                    gx -= 22.0;
                    marks += 22.0;
                }
                if t.has_attachments {
                    quezka_kit::icons::icon(&p, Rect::from_center_size(egui::pos2(gx, mark_y), Vec2::splat(18.0)), "link", false, th.muted);
                    marks += 22.0;
                }
                let text_w = rect.width() - 30.0 - marks;
                let bold = if t.unread > 0 { Weight::Bold } else { Weight::Medium };
                let date = when(&t.latest);
                let date_g = p.layout_no_wrap(date, Weight::Medium.font(14.0), th.muted);
                let dw = date_g.size().x;
                p.galley(egui::pos2(rect.right() - 12.0 - dw, rect.top() + 10.0), date_g, th.muted);
                let people = if t.count > 1 { format!("{} ({})", t.people, t.count) } else { t.people.clone() };
                let pg = w::fit(ui, &people, 16.0, 16.0, bold, th.text, rect.width() - dw - 40.0);
                p.galley(egui::pos2(left, rect.top() + 9.0), pg, th.text);
                let sg = w::fit(ui, &t.subject, 15.0, 15.0, if t.unread > 0 { Weight::SemiBold } else { Weight::Regular }, th.text, text_w);
                p.galley(egui::pos2(left, rect.top() + 34.0), sg, th.text);
                let ng = w::fit(ui, &t.snippet, 14.0, 14.0, Weight::Regular, th.muted, rect.width() - 30.0);
                p.galley(egui::pos2(left, rect.top() + 58.0), ng, th.muted);
                if resp.clicked() {
                    clicked = Some((t.clone(), ui.input(|i| i.modifiers.command || i.modifiers.shift)));
                }
                f::context_menu(th, &resp, |ui| {
                    if f::menu_item(ui, th, Some("check"), &t_("Mark as read"), false) {
                        menu = Some(("read", t.clone()));
                    }
                    if f::menu_item(ui, th, Some("mail"), &t_("Mark as unread"), false) {
                        menu = Some(("unread", t.clone()));
                    }
                    if f::menu_item(ui, th, Some("delete"), &t_("Delete"), true) {
                        menu = Some(("delete", t.clone()));
                    }
                });
            }
        });
        if let Some((row, add)) = clicked {
            if add {
                if !self.selected.remove(&row.id) {
                    self.selected.insert(row.id.clone());
                }
            } else {
                self.selected.clear();
                self.open_thread(&row);
            }
        }
        if let Some((what, row)) = menu {
            if !self.selected.contains(&row.id) {
                self.selected = BTreeSet::from([row.id.clone()]);
            }
            match what {
                "read" => self.mark(true),
                "unread" => self.mark(false),
                _ => self.delete_selected(),
            }
            self.selected.clear();
        }
    }

    fn reader(&mut self, ui: &mut Ui, th: &Tokens) {
        let Some(m) = self.record.clone() else {
            ui.add_space(ui.available_height() * 0.3);
            ui.vertical_centered(|ui| {
                if self.accounts.is_empty() {
                    ui.label(w::text(t("Welcome to Missive"), 24.0, th.text, Weight::Bold));
                    ui.label(w::text(t("Gmail, Outlook, iCloud and any other IMAP mailbox"), 15.0, th.muted, Weight::Regular));
                    ui.add_space(10.0);
                    if f::inline_button(ui, th, &t("Add account"), Kind::Filled) {
                        self.add_account();
                    }
                } else {
                    w::empty_state(ui, th, "file-text", &if self.reading { t("Loading…") } else { t("Select a message to read it.") }, None);
                }
            });
            return;
        };
        let key = m.key();
        ui.horizontal_wrapped(|ui| {
            if f::inline_button(ui, th, &t("Reply"), Kind::Tonal) {
                let d = self.svc.reply_draft(&key, false);
                self.open_composer(d);
            }
            if f::inline_button(ui, th, &t("Reply to all"), Kind::Tonal) {
                let d = self.svc.reply_draft(&key, true);
                self.open_composer(d);
            }
            if f::inline_button(ui, th, &t("Forward"), Kind::Tonal) {
                let d = self.svc.forward_draft(&key);
                self.open_composer(d);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if tip_icon(ui, th, "delete", th.danger, &t("Delete")) {
                    self.selected.clear();
                    self.delete_selected();
                }
                if tip_icon(ui, th, "mail", th.text, &t("Mark as unread")) {
                    self.selected.clear();
                    self.mark(false);
                    self.record = None;
                    self.current = None;
                }
                if tip_icon(ui, th, if m.flagged { "flag-fill" } else { "flag" }, if m.flagged { th.danger } else { th.text },
                            &if m.flagged { t("Unflag") } else { t("Flag this message") }) {
                    self.toggle_flag();
                }
            });
        });
        ui.add_space(6.0);
        ui.label(w::text(&m.subject, 24.0, th.text, Weight::Bold));
        ui.horizontal_wrapped(|ui| {
            ui.label(w::text(&m.sender, 15.0, th.text, Weight::SemiBold));
            ui.label(w::text(format!("<{}>", m.sender_email), 15.0, th.muted, Weight::Regular));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(w::text(m.sent.format("%-d %b %Y, %H:%M").to_string(), 14.0, th.muted, Weight::Medium));
            });
        });
        if !m.to.is_empty() {
            ui.label(w::text(tf("To: {to}", &[("to", &m.to)]), 14.0, th.muted, Weight::Regular));
        }
        if m.blocked_images > 0 && !self.load_images {
            ui.add_space(6.0);
            if w::banner(ui, th, "image", &tf("{n} remote picture(s) not loaded, so the sender can't tell you opened this.", &[("n", &m.blocked_images.to_string())]), "",
                         Some(&t("Load pictures"))) {
                self.load_images = true;
                self.open_key(key.clone());
            }
        }
        ui.separator();
        egui::ScrollArea::vertical().id_salt(("body", &key.1, key.2)).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(900.0));
            self.blocks(ui, th, &m.blocks);
        });
    }

    fn blocks(&mut self, ui: &mut Ui, th: &Tokens, blocks: &[Block]) {
        for b in blocks {
            let indent = 18.0 * b.quote as f32 + 20.0 * b.list_depth.saturating_sub(u8::from(b.bullet.is_empty() && b.list_depth > 0)) as f32;
            match &b.kind {
                BlockKind::Rule => {
                    ui.separator();
                }
                BlockKind::Image(src, alt) => self.image(ui, th, src, alt),
                kind => {
                    let size = match kind {
                        BlockKind::Heading(1) => 24.0,
                        BlockKind::Heading(2) => 21.0,
                        BlockKind::Heading(_) => 18.0,
                        _ => 16.0,
                    };
                    let heading = matches!(kind, BlockKind::Heading(_));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(indent);
                        if b.quote > 0 {
                            let r = ui.cursor();
                            ui.painter().vline(r.left() - 8.0, r.top()..=r.top() + size * 1.4, egui::Stroke::new(2.0, th.border));
                        }
                        if !b.bullet.is_empty() {
                            ui.label(w::text(format!("{}  ", b.bullet), size, th.muted, Weight::Medium));
                        }
                        for r in &b.runs {
                            let mut rt = egui::RichText::new(&r.text).size(if r.small { size - 3.0 } else { size });
                            rt = rt.color(if b.quote > 0 { th.muted } else { th.text });
                            if r.bold || heading {
                                rt = rt.strong();
                            }
                            if r.italic {
                                rt = rt.italics();
                            }
                            if r.strike {
                                rt = rt.strikethrough();
                            }
                            if r.mono || b.pre {
                                rt = rt.monospace();
                            }
                            match &r.link {
                                Some(url) => {
                                    if ui.add(egui::Label::new(rt.color(th.accent).underline()).sense(Sense::click())).on_hover_text(url).clicked() {
                                        self.link = Some(url.clone());
                                    }
                                }
                                None => {
                                    if r.underline {
                                        rt = rt.underline();
                                    }
                                    ui.add(egui::Label::new(rt).wrap());
                                }
                            }
                        }
                    });
                    ui.add_space(if heading { 8.0 } else { 6.0 });
                }
            }
        }
    }

    fn image(&mut self, ui: &mut Ui, th: &Tokens, src: &str, alt: &str) {
        if !self.textures.contains_key(src) {
            if let Some(data) = src.strip_prefix("data:").and_then(|s| s.split_once(";base64,")).map(|(_, d)| d) {
                let clean: String = data.chars().filter(|c| !c.is_whitespace()).collect();
                let tex = base64::engine::general_purpose::STANDARD.decode(clean).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|img| {
                    let rgba = img.to_rgba8();
                    let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba);
                    ui.ctx().load_texture(format!("inline-{}", src.len()), ci, Default::default())
                });
                self.textures.insert(src.to_string(), tex);
            } else {
                self.fetch_pictures(&[src.to_string()]);
            }
        }
        match self.textures.get(src).cloned().flatten() {
            Some(tex) => {
                let s = tex.size_vec2();
                if s.x <= 2.0 && s.y <= 2.0 {
                    return; // tracking pixel
                }
                let wdt = s.x.min(ui.available_width());
                ui.image((tex.id(), Vec2::new(wdt, wdt * s.y / s.x)));
            }
            None => {
                ui.label(w::text(if alt.is_empty() { "[image]".to_string() } else { format!("[image: {alt}]") }, 14.0, th.muted, Weight::Regular));
            }
        }
    }

    fn undo_bar(&mut self, ui: &mut Ui, th: &Tokens) {
        let Some((draft, at)) = self.pending.clone() else { return };
        let left = at.saturating_duration_since(Instant::now()).as_secs() + 1;
        let to = draft.to.split(',').next().unwrap_or("").trim().to_string();
        let to = if to.is_empty() { draft.cc.clone() } else { to };
        egui::Area::new(egui::Id::new("undo-send")).anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -24.0)).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
            egui::Frame::new().fill(th.raised).corner_radius(14.0).inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(w::text(tf("Sending to {to} in {n} s…", &[("to", &to), ("n", &left.to_string())]), 15.0, th.text, Weight::Medium));
                    if f::inline_button(ui, th, &t("Undo"), Kind::Tonal) {
                        self.pending = None;
                        self.status = t("Not sent");
                        self.open_composer(Ok(draft.clone()));
                    }
                });
            });
        });
    }

    // ---- settings ----

    fn settings_page(&mut self, ui: &mut Ui, th: &Tokens) {
        // header + cards share one width <- Back button sat @ panel edge, cards @ 760
        ui.set_max_width(ui.available_width().min(760.0));
        ui.horizontal(|ui| {
            ui.label(w::text(t("Settings"), 26.0, th.text, Weight::Bold));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if f::inline_button(ui, th, &t("Back to the mail (Esc)"), Kind::Text) {
                    self.page = Page::Mail;
                }
            });
        });
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(760.0)); // bare val widens narrow window
            w::settings_card(ui, th, Some(&t("Accounts")), |ui| {
                for a in self.accounts.clone() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 6.0, hex(&a.color));
                        ui.label(w::text(format!("{} · {}", a.name, a.address), 16.0, th.text, Weight::Medium));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if f::inline_button(ui, th, &t("Remove…"), Kind::Text) {
                                self.remove = Some(a.id);
                            }
                        });
                    });
                }
                if f::inline_button(ui, th, &t("Add account"), Kind::Tonal) {
                    self.add_account();
                }
            });
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Mail")), |ui| {
                ui.label(w::text(t("Check for new mail"), 16.0, th.text, Weight::Medium));
                ui.add_space(4.0);
                let cur = self.check_minutes();
                let name = |m: i64| if m == 0 { t("Only when I press refresh") } else { tf("Every {n} minutes", &[("n", &m.to_string())]) };
                let mut chosen = None;
                f::select(ui, th, "check-minutes", &name(cur), 0.0, |ui| {
                    for m in CHECK_CHOICES {
                        if f::select_item(ui, th, &name(m), cur == m) {
                            chosen = Some(m);
                        }
                    }
                });
                if let Some(m) = chosen {
                    self.settings.set("mail.check_minutes", Some(&m.to_string()));
                    self.next_check = if m > 0 { Some(Instant::now() + Duration::from_secs(m as u64 * 60)) } else { None };
                }
            });
            ui.add_space(GAP);
            let s = &self.settings;
            w::settings_card(ui, th, Some(&t("Appearance")), |ui| {
                let modes = ["system", "light", "dark"];
                let current = s.get("ui.theme").unwrap_or_else(|| "system".into());
                let names = [t("Automatic"), t("Light"), t("Dark")];
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, modes.iter().position(|m| *m == current).unwrap_or(0)) {
                    s.set("ui.theme", Some(modes[i]));
                }
                let contrast = s.get("ui.contrast").as_deref() == Some("1");
                if w::switch_row(ui, th, &t("High contrast (black and white, thick lines)"), contrast) {
                    s.set("ui.contrast", Some(if contrast { "0" } else { "1" }));
                }
                ui.add_space(6.0);
                ui.label(w::text(t("Interface size"), 16.0, th.text, Weight::Medium));
                let current = s.get("ui.scale").unwrap_or_else(|| "auto".into());
                ui.horizontal_wrapped(|ui| {
                    for v in ["auto", "80", "90", "100", "115", "130", "150", "175", "200"] {
                        let label = if v == "auto" { t("Automatic") } else { format!("{v}%") };
                        if w::filter_chip(ui, th, &label, current == v) {
                            s.set("ui.scale", Some(v));
                        }
                    }
                });
            });
            ui.add_space(GAP);
            w::settings_card(ui, th, Some(&t("Interface language")), |ui| {
                let codes = ["", "en", "it", "ru"];
                let names = [t("System"), "English".into(), "Italiano".into(), "Русский".into()];
                let current = s.get("ui.language").unwrap_or_default();
                let refs: Vec<&str> = names.iter().map(String::as_str).collect();
                if let Some(i) = w::segmented(ui, th, &refs, codes.iter().position(|c| *c == current).unwrap_or(0)) {
                    s.set("ui.language", Some(codes[i]));
                    let lang = quezka_kit::i18n::Lang::from_code(codes[i]).unwrap_or_else(|| quezka_kit::i18n::init("MISSIVE_LANG", ""));
                    quezka_kit::i18n::set_language(lang);
                }
            });
            ui.add_space(GAP);
            ui.label(w::text(tf("{app} {version}", &[("app", "Missive"), ("version", VERSION)]), 14.0, th.muted, Weight::Medium));
            if ui.link(t("Open the project page")).clicked() {
                let _ = open::that(HOMEPAGE);
            }
        });
    }

    // ---- dialogs ----

    fn dialogs(&mut self, ctx: &egui::Context, th: &Tokens) {
        if let Some(text) = self.problem.clone() {
            let out = f::dialog(ctx, th, egui::Id::new("missive-problem"), &t("Something went wrong"), |ui| {
                ui.label(w::text(&text, 16.0, th.text, Weight::Regular));
                if f::dialog_buttons(ui, th, &[("OK", Kind::Filled)]).is_some() {
                    self.problem = None;
                }
            });
            if out.dismissed {
                self.problem = None;
            }
        }
        if let Some(url) = self.link.clone() {
            let out = f::dialog(ctx, th, egui::Id::new("missive-link"), "Missive", |ui| {
                ui.label(w::text(tf("Open this link?\n\n{url}", &[("url", &url)]), 15.0, th.text, Weight::Regular));
                if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Discard"), Kind::Text), ("OK", Kind::Filled)]) {
                    if i == 1 {
                        if let Some(addr) = url.strip_prefix("mailto:") {
                            let to = addr.split('?').next().unwrap_or("").to_string();
                            if let Ok(mut d) = self.svc.new_draft(None) {
                                d.to = to;
                                self.compose = Some(Compose { draft: d, show_cc: false, ask: None });
                            }
                        } else {
                            let _ = open::that(&url);
                        }
                    }
                    self.link = None;
                }
            });
            if out.dismissed {
                self.link = None;
            }
        }
        if let Some(id) = self.remove {
            let name = self.accounts.iter().find(|a| a.id == id).map(|a| format!("{} · {}", a.name, a.address)).unwrap_or_default();
            let out = f::dialog(ctx, th, egui::Id::new("missive-remove"), &name, |ui| {
                ui.label(w::text(t("Removing an account only forgets it here: nothing changes on the mail server."), 16.0, th.text, Weight::Regular));
                if let Some(i) = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&t("Remove…").trim_end_matches('…').to_string(), Kind::Danger)]) {
                    if i == 1 {
                        if let Err(e) = self.svc.remove_account(id) {
                            self.problem = Some(e.message().into());
                        }
                        if matches!(&self.scope, Scope::Folder(a, _) if *a == id) {
                            self.scope = Scope::AllInboxes;
                        }
                        self.record = None;
                        self.current = None;
                        self.refresh_folders();
                    }
                    self.remove = None;
                }
            });
            if out.dismissed {
                self.remove = None;
            }
        }
        self.compose_dialog(ctx, th);
        self.account_dialog(ctx, th);
    }

    fn compose_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut c) = self.compose.take() else { return };
        let mut keep = true;
        let accounts = self.accounts.clone();
        let mut pressed = None;
        let mut send_keys = false;
        // buttons in pinned footer <- inside scroll body they were cut off under the text box
        let title = t("New message");
        let out = f::Dialog::new(egui::Id::new("missive-compose"), &title).max_width(620.0).show_with_footer(ctx, th, |ui| {
            ui.set_min_width(560.0_f32.min(ui.ctx().content_rect().width() - 80.0));
            if accounts.len() > 1 {
                let cur = accounts.iter().find(|a| a.id == c.draft.account_id).map(|a| format!("{} <{}>", a.name, a.address)).unwrap_or_default();
                ui.label(w::text(t("From"), 14.0, th.muted, Weight::SemiBold));
                ui.add_space(4.0);
                f::select(ui, th, "from", &cur, 0.0, |ui| {
                    for a in &accounts {
                        if f::select_item(ui, th, &(format!("{} <{}>", a.name, a.address)), a.id == c.draft.account_id) {
                            c.draft.account_id = a.id;
                        }
                    }
                });
            }
            f::field(ui, th, &t("To"), &mut c.draft.to, &t("Names or addresses, separated by commas"));
            if c.show_cc {
                f::field(ui, th, &t("Cc"), &mut c.draft.cc, "");
                f::field(ui, th, &t("Bcc"), &mut c.draft.bcc, "");
            } else if f::inline_button(ui, th, &t("Cc and Bcc"), Kind::Text) {
                c.show_cc = true;
            }
            f::field(ui, th, &t("Subject"), &mut c.draft.subject, "");
            f::area(ui, th, "", &mut c.draft.text, "", 9);
            ui.label(w::text(t("Ctrl+Enter sends"), 14.0, th.muted, Weight::Regular));
            if let Some(q) = c.ask {
                ui.label(w::text(t(q), 15.0, th.danger, Weight::SemiBold));
            }
            send_keys = ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
        }, |ui| {
            pressed = f::dialog_buttons(ui, th, &[(&t("Discard"), Kind::Text), (&t("Send"), Kind::Filled)]);
        });
        if pressed == Some(0) {
            keep = false;
        }
        if pressed == Some(1) || send_keys {
            match self.svc.check_draft(&c.draft) {
                Err(e) => self.problem = Some(t(e.message())),
                Ok(()) => {
                    let question = if c.draft.subject.trim().is_empty() && c.draft.text.trim().is_empty() {
                        Some("Send an empty message?")
                    } else if c.draft.subject.trim().is_empty() {
                        Some("Send without a subject?")
                    } else {
                        None
                    };
                    if question.is_some() && c.ask != question {
                        c.ask = question;
                    } else {
                        keep = false;
                        self.queue_send(c.draft.clone());
                    }
                }
            }
        }
        if keep && !out.dismissed {
            self.compose = Some(c);
        }
    }

    fn account_dialog(&mut self, ctx: &egui::Context, th: &Tokens) {
        let Some(mut a) = self.account_form.take() else { return };
        let mut keep = true;
        let out = f::dialog(ctx, th, egui::Id::new("missive-account"), &t("Add a mail account"), |ui| {
            ui.set_min_width(480.0_f32.min(ui.ctx().content_rect().width() - 80.0));
            let before = (a.draft.address.clone(), a.draft.auth.clone());
            f::field(ui, th, &t("Email address"), &mut a.draft.address, "name@example.org");
            ui.label(w::text(t("Sign in with"), 14.0, th.muted, Weight::SemiBold));
            ui.add_space(4.0);
            let methods = ["password", "google", "microsoft"];
            let names = [t("Password"), t("Google"), "Microsoft".to_string()];
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(i) = w::segmented(ui, th, &refs, methods.iter().position(|m| *m == a.draft.auth).unwrap_or(0)) {
                a.draft.auth = methods[i].into();
            }
            let oauth = a.draft.auth != "password";
            if !oauth {
                ui.add_space(8.0);
                f::password(ui, th, &t("Password"), &mut a.draft.password, "");
            }
            f::field(ui, th, &t("Name"), &mut a.draft.name, &t("Home, School, Work…"));
            let guess = self.svc.guess_server(&a.draft.address);
            if before != (a.draft.address.clone(), a.draft.auth.clone()) {
                if !a.host_edited {
                    a.draft.host = if oauth { self.svc.oauth_host(&a.draft.auth) } else { guess.as_ref().map(|g| g.host.clone()).unwrap_or_default() };
                    a.draft.port = if oauth { 993 } else { guess.as_ref().map_or(993, |g| g.port) };
                }
                if !a.smtp_edited && guess.is_some() {
                    let (h, p) = self.svc.smtp_server(&a.draft.address, &a.draft.auth);
                    a.draft.smtp_host = h;
                    a.draft.smtp_port = p;
                }
            }
            let hint = if oauth && !self.svc.oauth_available(&a.draft.auth) {
                t("This sign-in isn't set up yet: add its client ID (see docs/OAUTH.md).")
            } else if oauth {
                t("Your browser opens so you can approve Missive. No password is typed or kept here.")
            } else if guess.as_ref().is_some_and(|g| g.oauth == "microsoft") {
                t("Outlook and Hotmail no longer accept passwords for mail programs: sign in with Microsoft instead.")
            } else if guess.as_ref().is_some_and(|g| g.app_password) {
                t("This provider asks for an app password, made in your account's security settings, instead of your normal password.")
            } else {
                String::new()
            };
            if a.busy && oauth {
                ui.label(w::text(t("Approve Missive in the browser window that just opened."), 15.0, th.accent, Weight::Medium));
            } else if !hint.is_empty() {
                ui.label(w::text(hint, 15.0, th.muted, Weight::Regular));
            }
            if f::inline_button(ui, th, &t("Server settings"), Kind::Text) {
                a.show_server = !a.show_server;
            }
            if a.show_server {
                if f::field(ui, th, &t("Server"), &mut a.draft.host, "imap.example.org").changed() {
                    a.host_edited = true;
                }
                // ports = kit fields (text <-> number) <- raw DragValue tiny + off-suite
                ui.columns(2, |cols| {
                    if let Some(v) = port_field(&mut cols[0], th, &t("Port"), a.draft.port) {
                        a.draft.port = v;
                    }
                    if let Some(v) = port_field(&mut cols[1], th, &t("Outgoing port"), a.draft.smtp_port) {
                        a.draft.smtp_port = v;
                        a.smtp_edited = true;
                    }
                });
                f::field(ui, th, &t("Username"), &mut a.draft.username, &t("Same as the address"));
                if f::field(ui, th, &t("Outgoing server"), &mut a.draft.smtp_host, "smtp.example.org").changed() {
                    a.smtp_edited = true;
                }
            }
            ui.label(w::text(t("Missive reads your mail without changing it and sends only what you write yourself. Your password stays in the system keyring."), 14.0,
                             th.muted, Weight::Regular));
            if !a.error.is_empty() {
                ui.label(w::text(&a.error, 14.0, th.danger, Weight::SemiBold));
            }
            let ready = guess.is_some() && if oauth { self.svc.oauth_available(&a.draft.auth) } else { !a.draft.password.is_empty() } && !a.busy;
            let label = if a.busy {
                if oauth { t("Waiting for your browser…") } else { t("Checking…") }
            } else {
                match a.draft.auth.as_str() {
                    "google" => t("Sign in with Google"),
                    "microsoft" => t("Sign in with Microsoft"),
                    _ => t("Add account"),
                }
            };
            let pressed = f::dialog_buttons(ui, th, &[(&t("Cancel"), Kind::Text), (&label, if ready { Kind::Filled } else { Kind::Tonal })]);
            if pressed == Some(0) {
                if a.busy {
                    self.svc.cancel_authorization();
                }
                keep = false;
            }
            if pressed == Some(1) && ready {
                a.busy = true;
                a.error.clear();
                let mut d = a.draft.clone();
                if d.host.trim().is_empty() {
                    d.host = guess.as_ref().map(|g| g.host.clone()).unwrap_or_default();
                }
                if d.username.trim().is_empty() {
                    d.username = d.address.trim().to_string();
                }
                self.spawn(move |svc, tx| {
                    let r = (|| {
                        if d.auth != "password" {
                            d.password = svc.authorize(&d.auth, &d.address)?;
                        }
                        svc.check_account(&d)?;
                        Ok(d)
                    })();
                    let _ = tx.send(Event::Checked(r));
                });
            }
        });
        if out.dismissed && a.busy {
            self.svc.cancel_authorization();
        }
        if keep && !out.dismissed {
            self.account_form = Some(a);
        }
    }

    fn keys(&mut self, ui: &Ui) {
        use egui::{Key, Modifiers};
        let ctx = ui.ctx().clone();
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::COMMAND, Key::Comma) {
            self.page = Page::Settings;
        }
        if pressed(Modifiers::COMMAND, Key::R) || pressed(Modifiers::NONE, Key::F5) {
            self.sync();
        }
        if pressed(Modifiers::COMMAND, Key::N) && !self.accounts.is_empty() {
            self.compose_new();
        }
        if ctx.egui_wants_keyboard_input() || self.compose.is_some() || self.account_form.is_some() {
            return;
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            if self.page == Page::Settings {
                self.page = Page::Mail;
            } else {
                self.selected.clear();
            }
        }
        if self.page != Page::Mail {
            return;
        }
        if pressed(Modifiers::COMMAND, Key::A) {
            self.selected = self.list.iter().map(|t| t.id.clone()).collect();
        }
        if pressed(Modifiers::NONE, Key::Delete) {
            self.delete_selected();
        }
        let step = if pressed(Modifiers::NONE, Key::ArrowDown) || pressed(Modifiers::NONE, Key::J) {
            1
        } else if pressed(Modifiers::NONE, Key::ArrowUp) || pressed(Modifiers::NONE, Key::K) {
            -1
        } else {
            0
        };
        if step != 0 && !self.list.is_empty() {
            let i = self.list.iter().position(|t| Some(&t.id) == self.current.as_ref()).map_or(0, |i| (i as i64 + step).clamp(0, self.list.len() as i64 - 1) as usize);
            let row = self.list[i].clone();
            self.selected.clear();
            self.open_thread(&row);
        }
        if let Some(r) = &self.record {
            let key = r.key();
            if pressed(Modifiers::NONE, Key::R) {
                let d = self.svc.reply_draft(&key, false);
                self.open_composer(d);
            }
            if pressed(Modifiers::SHIFT, Key::R) {
                let d = self.svc.reply_draft(&key, true);
                self.open_composer(d);
            }
            if pressed(Modifiers::NONE, Key::F) {
                let d = self.svc.forward_draft(&key);
                self.open_composer(d);
            }
        }
    }

    pub fn close(&self) {
        if let Some(s) = &self.syncing {
            s.store(true, Ordering::SeqCst);
        }
        if let Some((d, _)) = &self.pending {
            // a message waiting out its undo time goes now
            let _ = self.svc.send(d);
        }
        self.svc.close();
    }

    /// screenshots: reply window open
    pub fn compose_reply(&mut self) {
        if let Some(k) = self.record.as_ref().map(|r| r.key()) {
            let d = self.svc.reply_draft(&k, false);
            self.open_composer(d);
        }
    }

    pub fn open_account_form(&mut self) {
        self.add_account();
    }

    /// screenshots: open first conversation now
    pub fn open_first(&mut self) {
        self.reload_list();
        if let Some(t) = self.list.first().cloned() {
            self.current = Some(t.id.clone());
            if let Some(k) = t.keys.last() {
                let r = self.svc.open(k, false, true);
                self.opened(r);
            }
        }
    }
}

fn t_(s: &str) -> String {
    t(s)
}

fn place<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), add).inner
}

/// icon button + tooltip ; kit `icon_button` has no tip arg
fn tip_icon(ui: &mut Ui, th: &Tokens, glyph: &'static str, ink: Color32, tip: &str) -> bool {
    let out = ui.scope(|ui| w::icon_button(ui, th, glyph, ink));
    if out.response.contains_pointer() {
        out.response.show_tooltip_text(tip);
    }
    out.inner
}

/// port as kit text field ; Some = valid new port typed
fn port_field(ui: &mut Ui, th: &Tokens, label: &str, port: i64) -> Option<i64> {
    let mut text = port.to_string();
    let changed = f::field(ui, th, label, &mut text, "").changed();
    text.trim().parse::<i64>().ok().filter(|v| changed && (1..=65535).contains(v))
}
