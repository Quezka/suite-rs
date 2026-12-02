//! digest as short spoken sentences (= python `presentation/digest.py`), for the notification + Today's Digest button

use super::format::fmt_min;
use super::i18n::{t, tf};
use crate::application::digest::Digest;

pub fn title(d: &Digest) -> String {
    if d.morning { t("Good morning") } else { t("Good evening") }
}

/// "a" | "a and b" | "a, b and c"
fn join(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => tf("{first} and {last}", &[("first", &rest.join(", ")), ("last", last)]),
    }
}

pub fn lines(d: &Digest) -> Vec<String> {
    let m = d.morning;
    let mut out = vec![if m { t("Here's your day.") } else { t("Here's a look at tomorrow.") }];
    if d.items.is_empty() && d.all_day.is_empty() {
        out.push(if m { t("Nothing planned today: the day is yours.") } else { t("Nothing planned tomorrow: a free day.") });
    }
    for x in &d.all_day {
        out.push(tf("All day long: {title}.", &[("title", x)]));
    }
    match d.items.as_slice() {
        [] => {}
        [(min, x)] => out.push(tf("Just one thing: {title} at {time}.", &[("title", x), ("time", &fmt_min(*min))])),
        [(fm, fx), middle @ .., (lm, lx)] => {
            out.push(tf("First, at {time}: {title}.", &[("time", &fmt_min(*fm)), ("title", fx)]));
            for (mm, mx) in middle {
                out.push(tf("Then at {time}: {title}.", &[("time", &fmt_min(*mm)), ("title", mx)]));
            }
            out.push(tf("And last, at {time}: {title}.", &[("time", &fmt_min(*lm)), ("title", lx)]));
        }
    }
    if d.more > 0 {
        out.push(tf("Plus {n} more after that.", &[("n", &d.more.to_string())]));
    }
    if !d.routines.is_empty() {
        let r: Vec<String> = d.routines.iter().map(|(mm, x)| tf("{title} at {time}", &[("title", x), ("time", &fmt_min(*mm))])).collect();
        out.push(tf("Your usual routines too: {list}.", &[("list", &join(&r))]));
    }
    if !d.meals.is_empty() {
        let slot = |s: &str| match s {
            "breakfast" => t("for breakfast"),
            "lunch" => t("for lunch"),
            "dinner" => t("for dinner"),
            "snack" => t("as a snack"),
            _ => String::new(),
        };
        let meals: Vec<String> = d.meals.iter().map(|(s, x)| format!("{x} {}", slot(s)).trim().to_string()).collect();
        out.push(tf("To eat: {list}.", &[("list", &join(&meals))]));
    }
    if !d.prep.is_empty() {
        out.push(tf("Cook ahead today: {list}.", &[("list", &join(&d.prep))]));
    }
    match d.due.as_slice() {
        [] => {}
        [one] => out.push(tf("Don't forget: {task}.", &[("task", one)])),
        many => out.push(tf("Things to get done: {list}.", &[("list", &join(many))])),
    }
    match d.overdue {
        0 => {}
        1 => out.push(t("One task is running late. Just start it, even for five minutes.")),
        n => out.push(tf("{n} tasks are running late. No pressure: pick one and just start.", &[("n", &n.to_string())])),
    }
    match d.ideas.as_slice() {
        [] => {}
        [one] => out.push(tf("You had an idea: {idea}.", &[("idea", one)])),
        many => out.push(tf("You had a few ideas: {list}.", &[("list", &join(many))])),
    }
    if !d.idea_back.is_empty() {
        out.push(tf("Remember this one? {idea}", &[("idea", &d.idea_back)]));
    }
    out.push(if m { t("Have a good day!") } else { t("Sleep well.") });
    out
}
