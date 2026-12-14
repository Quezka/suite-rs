//! bits every quire screen uses: change counter (reload only after writes), page header, notice line

use std::cell::Cell;
use std::rc::Rc;

use egui::Ui;
use quezka_kit::fonts::Weight;
use quezka_kit::widgets as w;
use quezka_kit::Tokens;

use crate::application::bus::ChangeBus;

/// counts bus publishes -> screens cache data per count (no sqlite query per frame)
#[derive(Clone, Default)]
pub struct Changes(Rc<Cell<u64>>);

impl Changes {
    pub fn watch(bus: &ChangeBus) -> Self {
        let c = Changes::default();
        let inner = c.0.clone();
        bus.subscribe(move |_| inner.set(inner.get() + 1));
        c
    }
    pub fn count(&self) -> u64 {
        self.0.get()
    }
    /// force reload (day changed, clock minute)
    pub fn bump(&self) {
        self.0.set(self.0.get() + 1);
    }
}

pub fn page_title(ui: &mut Ui, th: &Tokens, title: &str, subtitle: &str) {
    ui.label(w::text(title, 26.0, th.text, Weight::Bold));
    if !subtitle.is_empty() {
        ui.label(w::text(subtitle, 15.0, th.muted, Weight::Medium));
    }
}

/// page header row (title left, actions right) ; phone width (< 560) -> actions under the title
pub fn header_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if ui.available_width() < 560.0 {
        let w = ui.available_width();
        ui.allocate_ui_with_layout(egui::vec2(w, 120.0), egui::Layout::top_down(egui::Align::Min), add).inner
    } else {
        ui.horizontal(add).inner
    }
}

/// one line: what happened (+ undo button outside); empty = hidden
#[derive(Default)]
pub struct Notice {
    pub text: String,
    pub error: bool,
}

impl Notice {
    pub fn say(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.error = false;
    }
    pub fn fail(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.error = true;
    }
    /// draws line; true = user closed it
    pub fn ui(&mut self, ui: &mut Ui, th: &Tokens) {
        if self.text.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let ink = if self.error { th.danger } else { th.muted };
            ui.label(w::text(&self.text, 15.0, ink, Weight::Medium));
            if quezka_kit::forms::inline_button(ui, th, &super::i18n::t("OK"), w::Kind::Text) {
                self.text.clear();
            }
        });
    }
}

/// kit field (no label) of fixed `width` <- kit field fills row ; use inside `horizontal*` rows
pub fn sized_field(ui: &mut Ui, th: &Tokens, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let width = width.min(ui.available_width().max(80.0));
    ui.allocate_ui_with_layout(egui::Vec2::new(width, quezka_kit::forms::FIELD_HEIGHT + 8.0), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(width);
        quezka_kit::forms::field(ui, th, "", value, hint)
    }).inner
}
