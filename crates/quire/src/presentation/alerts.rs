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
    /// android: alarms.json as last written (rewrite only on change)
    alarms_written: String,
    /// android: bedside.json (vesper clock feed) as last written
    bedside_written: String,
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
    /// android: next 3 days of reminders -> `alarms.json` ; java `Alarms` sets AlarmManager from it when the app pauses
    fn write_alarms(&mut self, s: &Services) {
        let Ok(coming) = s.reminders.coming(72) else { return };
        let mut list: Vec<serde_json::Value> = coming.iter().take(60).filter_map(|(at, r)| {
            use chrono::TimeZone;
            let ms = chrono::Local.from_local_datetime(at).earliest()?.timestamp_millis();
            Some(serde_json::json!({"at": ms, "title": reminder_title(r), "body": reminder_body(r)}))
        }).collect();
        // focus timer: its phase end, so it rings with the app closed (timer runs on the clock, not on frames)
        let focus = s.focus.state();
        if focus.running && focus.remaining_seconds > 1.0 {
            let ends = chrono::Local::now().timestamp_millis() + (focus.remaining_seconds * 1000.0) as i64;
            // whole seconds => same text each write (rewrites only when the phase changes)
            let ends = ends / 10_000 * 10_000;
            let (title, body) = if focus.phase == Phase::Work {
                (t("Focus session done"), t("Nice work. Time for a break."))
            } else {
                (t("Break's over"), t("Ready for the next focus session?"))
            };
            list.push(serde_json::json!({"at": ends, "title": title, "body": body}));
        }
        let text = serde_json::Value::Array(list).to_string();
        if text != self.alarms_written {
            super::files::write_android_file("alarms.json", &text);
            self.alarms_written = text;
        }
        let feed = super::bedside::snapshot(s);
        if feed != self.bedside_written {
            super::files::write_android_file("bedside.json", &feed);
            self.bedside_written = feed;
        }
    }

    pub fn tick(&mut self, ctx: &egui::Context, s: &Services) {
        let now = ctx.input(|i| i.time);
        let notify = |title: &str, body: &str| s.notifier.notify(title, body);
        if now - self.last_second >= 1.0 {
            self.last_second = now;
            if s.focus.state().running {
                let tick = s.focus.tick();
                // android: system alarm rings the phase end (also with the app closed) => not twice
                let tick = if cfg!(target_os = "android") { tick.map(|_| None) } else { tick };
                match tick {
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
            // android: system alarms show them (also with the app closed) => not twice
            if !cfg!(target_os = "android") {
                s.notifier.alert(&reminder_title(&r), &reminder_body(&r));
            }
        }
        if cfg!(target_os = "android") {
            self.write_alarms(s);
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
