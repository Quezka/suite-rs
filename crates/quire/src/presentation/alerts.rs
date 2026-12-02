//! everything that taps the user on the shoulder while quire runs (window open | hidden in the tray):
//! event reminders, water, medicine, bedtime, digest (every 30 s), focus phase ends + do not disturb (every second)
//! (= python `reminders.py` + the timers in water/medicine/sleep/focus views and `main_window._digest`)

use super::format::{fmt_min, fmt_range};
use super::i18n::{t, tf};
use crate::application::planner::ItemKind;
use crate::application::reminders::Reminder;
use crate::application::services::Services;
use crate::domain::focus::Phase;

const EVERY: f64 = 30.0;

#[derive(Default)]
pub struct Alerts {
    next: f64,
    last_second: f64,
}

fn kind_name(k: ItemKind) -> String {
    t(match k {
        ItemKind::Class => "Class",
        ItemKind::Event => "Event",
        ItemKind::Routine => "Routine",
        ItemKind::Shift | ItemKind::WeeklyShift => "Work shift",
    })
}

pub fn reminder_title(r: &Reminder) -> String {
    if r.minutes_left <= 0 {
        tf("{title} starts now", &[("title", &r.item.title)])
    } else {
        tf("{title} in {minutes} min", &[("title", &r.item.title), ("minutes", &r.minutes_left.to_string())])
    }
}

pub fn reminder_body(r: &Reminder) -> String {
    let i = &r.item;
    // shift past midnight comes as its first part (ends 24:00): start only
    let when = if i.time.end >= 24 * 60 || i.is_milestone() { tf("from {time}", &[("time", &fmt_min(i.time.start))]) } else { fmt_range(&i.time) };
    let mut parts = vec![kind_name(i.kind), when];
    if !i.room.is_empty() {
        parts.push(i.room.clone());
    }
    let mut text = parts.join(" · ");
    if let Some(first) = i.details.trim().lines().next() {
        text = format!("{text}\n{first}");
    }
    text
}

impl Alerts {
    pub fn tick(&mut self, ctx: &egui::Context, s: &Services) {
        let now = ctx.input(|i| i.time);
        let notify = |title: &str, body: &str| s.notifier.notify(title, body);
        if now - self.last_second >= 1.0 {
            self.last_second = now;
            if s.focus.state().running {
                match s.focus.tick() {
                    Ok(Some(e)) if e.block_done => notify(&t("Focus block done"), &t("Well done. It's in your week now.")),
                    Ok(Some(e)) if e.phase == Phase::Work => notify(&t("Focus session done"), &if e.next_phase == Phase::LongBreak {
                        t("Nice work. Time for a long break.") } else { t("Nice work. Time for a short break.") }),
                    Ok(Some(_)) => notify(&t("Break's over"), &t("Ready for the next focus session?")),
                    _ => {}
                }
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if now < self.next {
            return;
        }
        self.next = now + EVERY;
        let _ = s.quiet.tick();
        for r in s.reminders.due().unwrap_or_default() {
            notify(&reminder_title(&r), &reminder_body(&r));
        }
        if let Ok(Some(line)) = s.water.reminder() {
            let (drunk, goal) = line.split_once('/').unwrap_or((&line, ""));
            notify(&t("Time for some water"), &tf("You've had {drunk} of {goal} ml today.", &[("drunk", drunk), ("goal", goal)]));
        }
        for d in s.medicine.due().unwrap_or_default() {
            let what = if d.dose.is_empty() { d.name.clone() } else { format!("{} · {}", d.name, d.dose) };
            notify(&t("Time for your medicine"), &tf("{what}, at {time}", &[("what", &what), ("time", &fmt_min(d.planned.max(0)))]));
        }
        if let Some(bedtime) = s.sleep.reminder() {
            notify(&t("Time to wind down"), &tf("Aim to be asleep by {time}.", &[("time", &fmt_min(bedtime))]));
        }
        if let Ok(Some(d)) = s.digest.due_now() {
            notify(&super::digest_text::title(&d), &super::digest_text::lines(&d).join("\n"));
        }
    }
}
