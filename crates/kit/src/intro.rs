//! Start-up screen for the Rust apps (the Python apps' `quezka_ui.splash`): a card in the app's plain colour with
//! its icon, name and tagline over the window for the first moment, then a fade into the app.
//! Call `intro.show(ctx)` at the END of the app's `ui()` (it paints on top).

use egui::{Align2, Color32, Id, Order, Rect, Vec2};

use crate::fonts::Weight;

const HOLD: f64 = 0.7; // seconds fully shown
const FADE: f64 = 0.35;

pub struct Intro {
    name: &'static str,
    tagline: String,
    colour: Color32,
    icon: Option<(&'static str, &'static [u8])>,
    started: Option<f64>,
    done: bool,
}

impl Intro {
    /// `icon` = (cache key, svg bytes). `off` = no intro (screenshots, started hidden at login).
    pub fn new(name: &'static str, tagline: impl Into<String>, colour: Color32, icon: Option<(&'static str, &'static [u8])>, off: bool) -> Self {
        Self { name, tagline: tagline.into(), colour, icon, started: None, done: off }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if self.done {
            return;
        }
        let now = ctx.input(|i| i.time);
        let start = *self.started.get_or_insert(now);
        let t = now - start;
        if t >= HOLD + FADE {
            self.done = true;
            return;
        }
        let alpha = if t < HOLD { 1.0 } else { 1.0 - ((t - HOLD) / FADE) as f32 };
        let screen = ctx.content_rect();
        egui::Area::new(Id::NULL.with("quezka-intro")).order(Order::Tooltip).fixed_pos(screen.min).fade_in(false).show(ctx, |ui| {
            let p = ui.painter();
            let fade = |c: Color32| c.gamma_multiply(alpha);
            p.rect_filled(screen, 0.0, fade(darker(self.colour)));
            let icon = Rect::from_center_size(screen.center() - Vec2::new(0.0, 60.0), Vec2::splat(120.0));
            if let Some((key, svg)) = self.icon {
                if alpha > 0.98 {
                    crate::icons::picture(p, icon, key, svg); // textures can't fade: drawn only while solid
                }
            }
            p.text(screen.center() + Vec2::new(0.0, 30.0), Align2::CENTER_TOP, self.name, Weight::Bold.font(40.0), fade(Color32::WHITE));
            p.text(screen.center() + Vec2::new(0.0, 84.0), Align2::CENTER_TOP, &self.tagline, Weight::Medium.font(17.0),
                   fade(Color32::from_white_alpha(220)));
        });
        ctx.request_repaint();
    }
}

fn darker(c: Color32) -> Color32 {
    // = Qt `darker(135)`: deep enough for white text, still the app's colour
    let f = |v: u8| (v as f32 / 1.35) as u8;
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}
