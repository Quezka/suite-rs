//! One window: a rail (or a top row when narrow) picks Top stories, Blindspots, Markets or Sources;
//! fetching runs on a worker thread so the window stays live. Material 3, no glass.

use std::sync::mpsc::{channel, Receiver, Sender};

use egui::{Align, Layout, Vec2};
use quezka_kit::fonts::Weight;
use quezka_kit::theme::GAP;
use quezka_kit::widgets::{self as w, Kind};
use quezka_kit::Tokens;

use super::i18n::{t, tf};
use crate::application::{ticker_source, News, Report};

/// Pull the feeds again when the newest we have is older than this (also on open).
const REFRESH_EVERY: i64 = 30 * 60;
const SIDEBAR: f32 = 250.0;
use crate::domain::{ago, Lean, Quote, Side, Span, Story, Ticker, OVERVIEW};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Stories,
    Blindspots,
    Markets,
    Sources,
}

const TABS: [(Tab, &str, &str); 4] = [
    (Tab::Stories, "list", "Top stories"),
    (Tab::Blindspots, "eye", "Blindspots"),
    (Tab::Markets, "bolt", "Markets"),
    (Tab::Sources, "tag", "Sources"),
];

enum Event {
    Fetched(Vec<crate::domain::Article>, Report),
    Quotes(Vec<Quote>, Span),
}

/// Prices again after this long on Markets (seconds).
const QUOTES_EVERY: f64 = 5.0 * 60.0;

pub struct TidingsWindow {
    news: News,
    tab: Tab,
    language: Option<String>,
    refreshing: bool,
    message: String,
    add_symbol: String,
    add_name: String,
    src_name: String,
    src_feed: String,
    sender: Sender<Event>,
    events: Receiver<Event>,
    first: bool,
    demo: bool,
    /// story titles the reader has opened to see the articles
    open_stories: std::collections::HashSet<String>,
    quotes: std::collections::HashMap<String, Quote>,
    span: Span,
    quoting: bool,
    /// span + when (egui time) the quotes were asked for
    quoted: Option<(Span, f64)>,
}

impl TidingsWindow {
    pub fn new(news: News, demo: bool) -> Self {
        let (sender, events) = channel();
        Self {
            news, tab: Tab::Stories, language: None, refreshing: false, message: String::new(),
            add_symbol: String::new(), add_name: String::new(), src_name: String::new(), src_feed: String::new(),
            sender, events, first: true, demo, open_stories: std::collections::HashSet::new(),
            quotes: std::collections::HashMap::new(), span: Span::Month, quoting: false, quoted: None,
        }
    }

    pub fn open(&mut self, tab: &str) {
        self.tab = match tab {
            "blindspots" => Tab::Blindspots,
            "markets" => Tab::Markets,
            "sources" => Tab::Sources,
            _ => Tab::Stories,
        };
    }

    /// Screenshots: load the demo data now so the window isn't empty.
    pub fn settle(&mut self) {
        if self.demo && self.news.articles.is_empty() {
            let (fresh, _) = News::fetch_all(self.news.feeds().as_ref(), &self.news.jobs());
            self.news.merge(fresh);
            let symbols = self.news.quote_symbols();
            for q in News::fetch_quotes(self.news.feeds().as_ref(), &symbols, self.span) {
                self.quotes.insert(q.symbol.clone(), q);
            }
        }
        self.first = false;
    }

    fn fetch_quotes(&mut self, now: f64) {
        if self.quoting {
            return;
        }
        self.quoting = true;
        self.quoted = Some((self.span, now));
        let (feeds, symbols, span, tx) = (self.news.feeds(), self.news.quote_symbols(), self.span, self.sender.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Quotes(News::fetch_quotes(feeds.as_ref(), &symbols, span), span));
        });
    }

    fn refresh(&mut self) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.message.clear();
        let (feeds, jobs, tx) = (self.news.feeds(), self.news.jobs(), self.sender.clone());
        std::thread::spawn(move || {
            let (fresh, report) = News::fetch_all(feeds.as_ref(), &jobs);
            let _ = tx.send(Event::Fetched(fresh, report));
        });
    }

    fn pump(&mut self, ctx: &egui::Context) {
        if self.first {
            self.first = false;
            self.refresh(); // on open: fill an empty list, or freshen a stale one
        } else if !self.refreshing && self.news.now() - self.news.newest() > REFRESH_EVERY {
            self.refresh(); // every half hour while it's open
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(60));
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Fetched(fresh, report) => {
                    self.news.merge(fresh);
                    self.refreshing = false;
                    self.message = if report.failed.is_empty() {
                        t("Added the latest news.")
                    } else {
                        tf("Couldn't reach: {names}", &[("names", &report.failed.join(", "))])
                    };
                }
                Event::Quotes(list, span) => {
                    self.quoting = false;
                    if span == self.span {
                        for q in list {
                            self.quotes.insert(q.symbol.clone(), q);
                        }
                    }
                }
            }
        }
        if self.tab == Tab::Markets && !self.demo {
            let now = ctx.input(|i| i.time);
            let stale = match self.quoted { Some((s, at)) => s != self.span || now - at > QUOTES_EVERY, None => true };
            if stale {
                self.fetch_quotes(now);
            }
        }
        if self.quoting {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.refreshing {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    pub fn ui(&mut self, root: &mut egui::Ui, th: &Tokens) {
        self.pump(root.ctx());
        let narrow = root.available_width() < 720.0;
        if !narrow {
            // same frame as tether/quay: tinted sidebar (drag its edge), page title, GAP margins
            egui::Panel::left("tidings-sidebar").default_size(SIDEBAR).size_range(180.0..=380.0).resizable(true)
                .frame(egui::Frame::new().fill(th.sidebar).inner_margin(egui::Margin::same(GAP as i8 + 4)))
                .show(root, |ui| {
                    ui.add_space(GAP);
                    ui.label(w::text("Tidings", 26.0, th.text, Weight::Bold));
                    ui.add_space(GAP);
                    for (tab, glyph, name) in TABS {
                        if w::sidebar_item(ui, th, glyph, &t(name), self.tab == tab) {
                            self.tab = tab;
                        }
                    }
                });
        }
        let margin = if narrow { GAP as i8 } else { GAP as i8 * 2 };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(th.bg).inner_margin(egui::Margin::same(margin)))
            .show(root, |ui| {
                if !narrow {
                    let name = TABS.iter().find(|(x, _, _)| *x == self.tab).map(|(_, _, n)| t(n)).unwrap_or_default();
                    ui.label(w::text(name, 24.0, th.text, Weight::Bold));
                }
                self.header(ui, th, narrow);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_space(6.0);
                    match self.tab {
                        Tab::Stories => self.stories(ui, th, false),
                        Tab::Blindspots => self.stories(ui, th, true),
                        Tab::Markets => self.markets(ui, th),
                        Tab::Sources => self.sources(ui, th),
                    }
                    ui.add_space(40.0);
                });
            });
    }

    fn header(&mut self, ui: &mut egui::Ui, th: &Tokens, narrow: bool) {
        if narrow {
            let names: Vec<String> = TABS.iter().map(|(_, _, n)| t(n)).collect();
            let at = TABS.iter().position(|(x, _, _)| *x == self.tab).unwrap_or(0);
            if let Some(i) = w::segmented(ui, th, &names.iter().map(String::as_str).collect::<Vec<_>>(), at) {
                self.tab = TABS[i].0;
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if matches!(self.tab, Tab::Stories | Tab::Blindspots) {
                let langs = [("", "All languages"), ("en", "English"), ("it", "Italian"), ("ru", "Russian")];
                let at = langs.iter().position(|(c, _)| self.language.as_deref() == (if c.is_empty() { None } else { Some(*c) })).unwrap_or(0);
                let names: Vec<String> = langs.iter().map(|(_, n)| t(n)).collect();
                // 520 <- it "Tutte le lingue" shrank to 12 pt @ 420
                ui.allocate_ui_with_layout(Vec2::new(520.0_f32.min(ui.available_width() - 170.0).max(240.0), 48.0), Layout::left_to_right(Align::Center), |ui| {
                    if let Some(i) = w::segmented(ui, th, &names.iter().map(String::as_str).collect::<Vec<_>>(), at) {
                        self.language = (!langs[i].0.is_empty()).then(|| langs[i].0.to_string());
                    }
                });
            }
            if self.tab == Tab::Markets {
        // span for every chart
                let names: Vec<&str> = Span::ALL.iter().map(|s| s.label()).collect();
                let at = Span::ALL.iter().position(|s| *s == self.span).unwrap_or(2);
                ui.allocate_ui_with_layout(Vec2::new(420.0_f32.min(ui.available_width()), 48.0), Layout::left_to_right(Align::Center), |ui| {
                    if let Some(i) = w::segmented(ui, th, &names, at) {
                        if Span::ALL[i] != self.span {
                            self.span = Span::ALL[i];
                            if self.demo {
                                let symbols = self.news.quote_symbols();
                                for q in News::fetch_quotes(self.news.feeds().as_ref(), &symbols, self.span) {
                                    self.quotes.insert(q.symbol.clone(), q);
                                }
                            }
                        }
                    }
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.refreshing { t("Refreshing…") } else { t("Refresh") };
                ui.allocate_ui_with_layout(Vec2::new(150.0, 44.0), Layout::top_down(Align::Center), |ui| {
                    if w::button(ui, th, &label, Some("refresh"), Kind::Tonal, 42.0) && !self.refreshing {
                        self.refresh();
                    }
                });
            });
        });
        if !self.message.is_empty() {
            w::body(ui, th, &self.message);
        }
    }

    fn stories(&mut self, ui: &mut egui::Ui, th: &Tokens, blindspots_only: bool) {
        let lang = self.language.clone();
        let stories = if blindspots_only { self.news.blindspots(lang.as_deref()) } else { self.news.stories(lang.as_deref()) };
        if stories.is_empty() {
            let (glyph, line) = if blindspots_only { ("eye", t("No blindspots right now. Every story here has both sides.")) }
                else { ("list", t("No stories yet. Press Refresh to pull the latest news.")) };
            if w::empty_state(ui, th, glyph, &line, (!self.refreshing).then(|| t("Refresh")).as_deref()) {
                self.refresh();
            }
            return;
        }
        let now = self.news.now();
        // gather each story's articles up front (name, title, link, time), so the card can list and open them
        let rows: Vec<Vec<(String, String, String, i64)>> = stories.iter().map(|story| {
            let mut r: Vec<_> = story.articles.iter().filter_map(|&i| self.news.articles.get(i)).map(|a| {
                (self.source_name(&a.source), a.title.clone(), a.link.clone(), a.published)
            }).collect();
            r.sort_by_key(|x| -x.3);
            r
        }).collect();
        for (story, articles) in stories.iter().zip(rows) {
            self.story_card(ui, th, story, now, &articles);
            ui.add_space(10.0);
        }
    }

    fn story_card(&mut self, ui: &mut egui::Ui, th: &Tokens, story: &Story, now: i64, articles: &[(String, String, String, i64)]) {
        let open = self.open_stories.contains(&story.title);
        let mut toggle = false;
        w::card(ui, th, |ui| {
            // the title is a button: tap to see (and open) the sources covering it
            let title = ui.add(egui::Label::new(w::text(&story.title, 18.0, th.text, Weight::SemiBold)).sense(egui::Sense::click()));
            if title.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            if title.clicked() { toggle = true; }
            ui.add_space(6.0);
            coverage_bar(ui, th, story);
            ui.add_space(6.0);
            let (u, unit) = ago(now, story.newest);
            let count = tf("{n} sources", &[("n", &story.sources.to_string())]);
            w::small(ui, th, &tf("{n} · {u} {unit} ago", &[("n", &count), ("u", &u.to_string()), ("unit", &t(unit))]));
            if let Some(side) = story.blindspot() {
                ui.add_space(4.0);
                let text = if side == Side::Right { t("The right isn't covering this") } else { t("The left isn't covering this") };
                w::status_chip(ui, &text, th.warning, ui.available_width());
            }
            if open {
                ui.add_space(8.0);
                for (name, headline, link, at) in articles {
                    let (au, aunit) = ago(now, *at);
                    let row = ui.add(egui::Label::new(w::text(tf("{n} · {u} {unit} ago", &[("n", name), ("u", &au.to_string()), ("unit", &t(aunit))]), 14.0, th.muted, Weight::Bold)).sense(egui::Sense::click()));
                    let line = ui.add(egui::Label::new(w::text(headline, 16.0, th.accent, Weight::Medium)).sense(egui::Sense::click()).wrap());
                    if row.hovered() || line.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                    if (row.clicked() || line.clicked()) && !link.is_empty() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(link));
                    }
                    ui.add_space(6.0);
                }
            } else {
                ui.add_space(2.0);
                w::small(ui, th, &t("Tap the headline to see and open the sources."));
            }
        });
        if toggle {
            if open { self.open_stories.remove(&story.title); } else { self.open_stories.insert(story.title.clone()); }
        }
    }

    fn markets(&mut self, ui: &mut egui::Ui, th: &Tokens) {
        // overview: indices, a rate, bitcoin
        let cols = ((ui.available_width() / 330.0).floor() as usize).clamp(1, 3); // price + change fit on one line
        for row in OVERVIEW.chunks(cols) {
            ui.columns(cols, |c| {
                for (col, (symbol, name)) in c.iter_mut().zip(row) {
                    let q = self.quotes.get(*symbol).cloned();
                    w::card(col, th, |ui| {
                        ui.label(w::text(*name, 14.0, th.muted, Weight::Bold));
                        match &q {
                            Some(q) => {
                                price_line(ui, th, q, self.span, 20.0);
                                chart(ui, th, q, self.span, 56.0, false);
                            }
                            None => w::small(ui, th, &if self.quoting { t("Loading…") } else { t("No price right now.") }),
                        }
                    });
                }
            });
            ui.add_space(GAP);
        }
        ui.add_space(GAP);
        ui.add_space(GAP);
        let watchlist = self.news.watchlist.clone();
        if watchlist.is_empty() {
            w::empty_state(ui, th, "bolt", &t("No stocks yet. Add one below to see its price and news."), None);
        }
        let now = self.news.now();
        let mut unfollow = None;
        for ticker in watchlist.iter() {
            self.ticker_card(ui, th, ticker, now, &mut unfollow);
            ui.add_space(10.0);
        }
        if let Some(sym) = unfollow {
            self.news.unfollow(&sym);
        }
        ui.add_space(GAP);
        w::settings_card(ui, th, Some(&t("Follow a stock")), |ui| {
            quezka_kit::forms::field(ui, th, &t("Symbol (AAPL)"), &mut self.add_symbol, "AAPL");
            quezka_kit::forms::field(ui, th, &t("Name (Apple)"), &mut self.add_name, "Apple");
            if w::button(ui, th, &t("Follow"), Some("add"), Kind::Filled, 42.0) {
                match self.news.follow(&self.add_symbol.clone(), &self.add_name.clone()) {
                    Ok(()) => { self.add_symbol.clear(); self.add_name.clear(); self.message.clear(); self.refresh(); }
                    Err(e) => self.message = t(e),
                }
            }
        });
    }

    fn ticker_card(&self, ui: &mut egui::Ui, th: &Tokens, ticker: &Ticker, now: i64, unfollow: &mut Option<String>) {
        w::card(ui, th, |ui| {
            ui.horizontal(|ui| {
                let heading = if ticker.name.is_empty() { ticker.symbol.clone() } else { format!("{} · {}", ticker.symbol, ticker.name) };
                ui.label(w::text(heading, 18.0, th.text, Weight::Bold));
                if let Some(q) = self.quotes.get(&ticker.symbol) {
                    ui.add_space(12.0);
                    price_line(ui, th, q, self.span, 18.0);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if quezka_kit::forms::inline_button(ui, th, &t("Unfollow"), Kind::Text) {
                        *unfollow = Some(ticker.symbol.clone());
                    }
                });
            });
            if let Some(q) = self.quotes.get(&ticker.symbol) {
                ui.add_space(6.0);
                chart(ui, th, q, self.span, 170.0, true);
            }
            let news = self.news.market_news(ticker);
            if news.is_empty() {
                w::small(ui, th, &t("No news yet for the stocks you follow. Press Refresh."));
            }
            for article in news.iter().take(6) {
                ui.add_space(6.0);
                ui.label(w::text(&article.title, 15.0, th.text, Weight::Medium));
                if article.published > 0 {
                    let (u, unit) = ago(now, article.published);
                    let from = if article.source == ticker_source(&ticker.symbol) { String::new() } else { String::new() };
                    let _ = from;
                    w::small(ui, th, &tf("{n} · {u} {unit} ago", &[("n", &self.source_name(&article.source)), ("u", &u.to_string()), ("unit", &t(unit))]));
                }
            }
        });
    }

    fn source_name(&self, id: &str) -> String {
        if let Some(sym) = id.strip_prefix("ticker:") {
            return sym.to_string();
        }
        self.news.source(id).map(|s| s.name.clone()).unwrap_or_else(|| id.to_string())
    }

    fn sources(&mut self, ui: &mut egui::Ui, th: &Tokens) {
        // no arrow glyph <- manrope lacks it => box
        w::body(ui, th, &t("Where news groups and blindspots come from: each source's lean, left to right, and whether it is on."));
        ui.add_space(GAP);
        w::settings_card(ui, th, Some(&t("Add a source")), |ui| {
            quezka_kit::forms::field(ui, th, &t("Name"), &mut self.src_name, "");
            quezka_kit::forms::field(ui, th, &t("Feed address (https://…)"), &mut self.src_feed, "https://");
            if w::button(ui, th, &t("Add"), Some("add"), Kind::Filled, 42.0) {
                let lang = self.language.clone().unwrap_or_else(|| "en".into());
                match self.news.add_source(&self.src_name.clone(), &self.src_feed.clone(), &lang) {
                    Ok(()) => { self.src_name.clear(); self.src_feed.clear(); self.message.clear(); }
                    Err(e) => self.message = t(e),
                }
            }
        });
        ui.add_space(GAP);
        let sources = self.news.sources.clone();
        let leans = [Lean::Left, Lean::CenterLeft, Lean::Center, Lean::CenterRight, Lean::Right];
        for src in &sources {
            w::card(ui, th, |ui| {
                ui.horizontal(|ui| {
                    ui.label(w::text(&src.name, 17.0, th.text, Weight::SemiBold));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::switch(ui, th, src.on) {
                            self.news.set_on(&src.id, !src.on);
                        }
                    });
                });
                ui.add_space(4.0);
                let at = leans.iter().position(|l| *l == src.lean).unwrap_or(2);
                let labels = [t("Left"), t("Center-left"), t("Center"), t("Center-right"), t("Right")];
                // own id per source <- all cards share the same option labels
                let chosen = ui.push_id(&src.id, |ui| w::segmented(ui, th, &labels.iter().map(String::as_str).collect::<Vec<_>>(), at)).inner;
                if let Some(i) = chosen {
                    self.news.set_lean(&src.id, leans[i]);
                }
            });
            ui.add_space(8.0);
        }
    }
}

/// A Left / Center / Right bar, each band sized to how many sources cover it.
fn coverage_bar(ui: &mut egui::Ui, th: &Tokens, story: &Story) {
    let total = (story.left + story.center + story.right).max(1) as f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, egui::CornerRadius::same(5), th.hover);
    let mut x = rect.left();
    for (count, colour) in [(story.left, lean_colour(th, Side::Left)), (story.center, lean_colour(th, Side::Center)), (story.right, lean_colour(th, Side::Right))] {
        if count == 0 {
            continue;
        }
        let w = rect.width() * count as f32 / total;
        let band = egui::Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(w, rect.height()));
        painter.rect_filled(band, egui::CornerRadius::same(5), colour);
        x += w;
    }
}

fn lean_colour(th: &Tokens, side: Side) -> egui::Color32 {
    match side {
        Side::Left => egui::Color32::from_rgb(0x3b, 0x82, 0xf6),
        Side::Center => th.muted,
        Side::Right => egui::Color32::from_rgb(0xef, 0x44, 0x44),
    }
}

fn money(v: f64) -> String {
    if v.abs() >= 1000.0 { format!("{v:.0}") } else if v.abs() >= 10.0 { format!("{v:.2}") } else { format!("{v:.4}") }
}

/// Price · change over the span, coloured up/down.
fn price_line(ui: &mut egui::Ui, th: &Tokens, q: &Quote, span: Span, size: f32) {
    let (abs, pct) = q.change(span);
    let colour = if abs >= 0.0 { th.success } else { th.danger };
    let sign = if abs >= 0.0 { "+" } else { "" };
    ui.horizontal(|ui| {
        ui.label(w::text(format!("{} {}", money(q.price), q.currency), size, th.text, Weight::Bold));
        ui.label(w::text(format!("{sign}{} ({sign}{pct:.2}%)", money(abs)), size * 0.75, colour, Weight::Bold));
    });
}

/// Line chart of the closes; `detail` = hover readout + low/high labels. Plain line, no fill wash.
fn chart(ui: &mut egui::Ui, th: &Tokens, q: &Quote, span: Span, height: f32, detail: bool) {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), egui::Sense::hover());
    if q.points.len() < 2 {
        return;
    }
    let (lo, hi) = q.low_high();
    let (t0, t1) = (q.points[0].0 as f64, q.points[q.points.len() - 1].0 as f64);
    let inner = rect.shrink2(Vec2::new(2.0, if detail { 14.0 } else { 4.0 }));
    let pos = |t: i64, v: f64| egui::pos2(
        inner.left() + ((t as f64 - t0) / (t1 - t0).max(1.0)) as f32 * inner.width(),
        inner.bottom() - ((v - lo) / (hi - lo).max(1e-9)) as f32 * inner.height(),
    );
    let (abs, _) = q.change(span);
    let colour = if abs >= 0.0 { th.success } else { th.danger };
    let painter = ui.painter_at(rect);
    // baseline: where the span started
    let base = q.points[0].1;
    let y = pos(q.points[0].0, base).y;
    painter.line_segment([egui::pos2(inner.left(), y), egui::pos2(inner.right(), y)], egui::Stroke::new(1.0, th.border));
    let line: Vec<egui::Pos2> = q.points.iter().map(|p| pos(p.0, p.1)).collect();
    painter.add(egui::Shape::line(line, egui::Stroke::new(if detail { 2.5 } else { 2.0 }, colour)));
    if !detail {
        return;
    }
    let font = Weight::Medium.font(14.0);
    painter.text(egui::pos2(rect.right(), rect.top()), egui::Align2::RIGHT_TOP, money(hi), font.clone(), th.muted);
    painter.text(egui::pos2(rect.right(), rect.bottom()), egui::Align2::RIGHT_BOTTOM, money(lo), font.clone(), th.muted);
    if let Some(at) = response.hover_pos() {
        let x = ((at.x - inner.left()) / inner.width()).clamp(0.0, 1.0) as f64 * (t1 - t0) + t0;
        if let Some(p) = q.points.iter().min_by_key(|p| ((p.0 as f64 - x).abs()) as i64) {
            let dot = pos(p.0, p.1);
            painter.line_segment([egui::pos2(dot.x, rect.top()), egui::pos2(dot.x, rect.bottom())], egui::Stroke::new(1.0, th.muted));
            painter.circle_filled(dot, 4.5, colour);
            let when = when_label(p.0, span);
            painter.text(egui::pos2(dot.x.clamp(rect.left() + 60.0, rect.right() - 60.0), rect.top()), egui::Align2::CENTER_TOP,
                         format!("{} · {when}", money(p.1)), Weight::Bold.font(14.0), th.text);
        }
    }
}

/// "14:30" for intraday spans, "16/11/2026" otherwise (UTC; the chart is about shape, not the minute).
fn when_label(unix: i64, span: Span) -> String {
    let days = unix.div_euclid(86400);
    let secs = unix.rem_euclid(86400);
    if matches!(span, Span::Day | Span::Week) {
        return format!("{:02}:{:02}", secs / 3600, secs % 3600 / 60);
    }
    // civil date from days since 1970 (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d:02}/{m:02}/{y}")
}
