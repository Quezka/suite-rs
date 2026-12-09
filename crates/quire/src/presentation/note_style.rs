//! notes editor shows markdown formatted while you type (= python `note_editor.py` look, phone `BlockEditor`):
//! line by line, text kept as is (cursor positions stay exact); headings big, done items muted
//! marks: faded on the cursor's line, ~invisible elsewhere (tiny + transparent: still there => cursor mapping exact)

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Stroke};
use quezka_kit::fonts::Weight;
use quezka_kit::Tokens;

const BODY: f32 = 16.0;

/// (mark, rest, size, weight, done) for one line
fn line_kind(l: &str) -> (usize, f32, Weight, bool) {
    for (p, size) in [("### ", 18.0), ("## ", 21.0), ("# ", 25.0)] {
        if l.starts_with(p) {
            return (p.len(), size, Weight::Bold, false);
        }
    }
    for p in ["- [x] ", "- [X] "] {
        if l.starts_with(p) {
            return (p.len(), BODY, Weight::Regular, true);
        }
    }
    for p in ["- [ ] ", "- ", "* ", "> "] {
        if l.starts_with(p) {
            return (p.len(), BODY, Weight::Regular, false);
        }
    }
    let digits = l.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && l[digits..].starts_with(". ") {
        return (digits + 2, BODY, Weight::Regular, false);
    }
    (0, BODY, Weight::Regular, false)
}

/// inline `**bold**`, `*italic*`, `` `code` `` -> (start, end, kind) byte spans incl. marks
fn inline_spans(s: &str) -> Vec<(usize, usize, &'static str)> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        // bytes, not s[i..]: i can sit inside a multi-byte char (ù) ; s sliced only @ ascii marks => boundary ok
        let (mark, kind): (&str, &str) = if b[i..].starts_with(b"**") { ("**", "bold") } else if b[i] == b'`' { ("`", "code") }
            else if b[i] == b'*' { ("*", "italic") } else { i += 1; continue };
        if let Some(end) = s[i + mark.len()..].find(mark) {
            let close = i + mark.len() + end;
            if end > 0 {
                out.push((i, close + mark.len(), kind));
                i = close + mark.len();
                continue;
            }
        }
        i += mark.len();
    }
    out
}

pub fn layout(th: &Tokens, text: &str, wrap: f32, cursor_line: Option<usize>) -> LayoutJob {
    let mut job = LayoutJob { wrap: egui::text::TextWrapping { max_width: wrap, ..Default::default() }, ..Default::default() };
    let faint = th.muted.gamma_multiply(0.55);
    let fmt = |size: f32, weight: Weight, color: Color32| TextFormat { font_id: FontId::new(size, weight.family()), color, ..Default::default() };
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            job.append("\n", 0.0, fmt(BODY, Weight::Regular, th.text));
        }
        if crate::domain::model::image_uids(line).first().is_some() {
            job.append(line, 0.0, fmt(13.0, Weight::Medium, th.accent)); // picture line: shown in preview
            continue;
        }
        let (mark, size, weight, done) = line_kind(line);
        let here = cursor_line == Some(n);
        // headings + inline marks hide away from the cursor; list/check/quote markers stay (they are the bullet)
        let hide_head = !here && line.starts_with('#');
        let hidden = |size: f32| TextFormat { font_id: FontId::new((size * 0.05).max(0.5), Weight::Regular.family()), color: Color32::TRANSPARENT, ..Default::default() };
        let ink = if done { th.muted } else if line.starts_with("> ") { th.muted } else { th.text };
        job.append(&line[..mark], 0.0, if hide_head { hidden(size) } else { fmt(size, Weight::Regular, faint) });
        let rest = &line[mark..];
        let mut at = 0;
        for (a, b, kind) in inline_spans(rest) {
            let mut base = fmt(size, weight, ink);
            if done {
                base.strikethrough = Stroke::new(1.0, th.muted);
            }
            job.append(&rest[at..a], 0.0, base.clone());
            let m = if kind == "bold" { 2 } else { 1 };
            let mut inner = base.clone();
            match kind {
                "bold" => inner.font_id = FontId::new(size, Weight::Bold.family()),
                "italic" => inner.italics = true,
                _ => {
                    inner.font_id = FontId::monospace(size - 1.0);
                    inner.background = th.hover;
                }
            }
            let mark_fmt = if here { fmt(size, Weight::Regular, faint) } else { hidden(size) };
            job.append(&rest[a..a + m], 0.0, mark_fmt.clone());
            job.append(&rest[a + m..b - m], 0.0, inner);
            job.append(&rest[b - m..b], 0.0, mark_fmt);
            at = b;
        }
        let mut base = fmt(size, weight, ink);
        if done {
            base.strikethrough = Stroke::new(1.0, th.muted);
        }
        job.append(&rest[at..], 0.0, base);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_and_kinds() {
        assert_eq!(inline_spans("a **b** `c` *d*"), vec![(2, 7, "bold"), (8, 11, "code"), (12, 15, "italic")]);
        assert_eq!(inline_spans("2 * 3 = 6"), vec![]);
        // non-ascii before a mark: no panic (crash 0.58.2)
        assert_eq!(inline_spans("più **forte** già"), vec![(5, 14, "bold")]);
        let _ = inline_spans("perché però ù *x*");
        assert_eq!(line_kind("## Hi").0, 3);
        assert!(line_kind("- [x] done").3);
        assert_eq!(line_kind("12. item").0, 4);
    }
}
