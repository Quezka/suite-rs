//! cybearly "campo base" manual (`pdftotext -layout` text) -> pack json (= python `infrastructure/cybearly.py`, same rules)
//! columns matter => every slice here counts characters, like python

use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

static WATERMARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(
    r"\S*\|[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}\|\S*|(Emilio )?Alessandrini di Montesilvano|onavlisetnoM id inirdnasselA( oilimE)?|\s{8,}\d{1,3}$").unwrap());
const NOISE: [&str; 10] = ["S.r.l.", "Sede legale", "Ufficio di Milano", "Partita IVA", "Copia ad uso didattico", "Cybearly Challenge - Tutti", "www.cybearly.com",
                           "info@bearit.com", "www.bearit.com", "(+39)"];
static DOTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\.{4,}\s*\d*\s*$").unwrap());
static CHAPTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*Capitolo (\d\.\d|R\d): (.+?)\s*$").unwrap());
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*PARTE (\d): (.+?)\s*$").unwrap());
static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*((?:\d\.\d|R\d)\.\d+): (.+?)\s*$").unwrap());
static APPENDIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*Appendice ([A-F]): (.+?)\s*$").unwrap());
static RECAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*Cosa (hai|è stato) imparato\s*$").unwrap());
static BLANK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*$").unwrap());
const BULLET: char = '•';

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// python `s[a:b]` on characters
fn slice(s: &str, a: usize, b: Option<usize>) -> String {
    let c = chars(s);
    let end = b.unwrap_or(c.len()).min(c.len());
    if a >= end { String::new() } else { c[a..end].iter().collect() }
}

fn clen(s: &str) -> usize {
    s.chars().count()
}

/// drop page furniture (footers, watermarks, page numbers), keep columns ; + 0-based pdf page per line
pub fn clean_lines(text: &str) -> (Vec<String>, Vec<usize>) {
    let (mut lines, mut pages) = (vec![], vec![]);
    for (page, chunk) in text.split('\u{c}').enumerate() {
        for raw in python_lines(chunk) {
            let mut line = raw.trim_end().to_string();
            if NOISE.iter().any(|n| line.trim().starts_with(n)) {
                line.clear();
            }
            // watermark runs through real text: blank it, keep columns
            line = WATERMARK.replace_all(&line, |m: &regex::Captures| " ".repeat(clen(&m[0]))).trim_end().to_string();
            let t = line.trim();
            if !t.is_empty() && t.len() <= 3 && t.chars().all(|c| c.is_ascii_digit()) {
                line.clear();
            }
            lines.push(line);
            pages.push(page);
        }
    }
    (lines, pages)
}

/// python `str.splitlines()` for \n, \r\n, \r
fn python_lines(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\n' | '\u{b}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push(std::mem::take(&mut cur)),
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn join(parts: &[String]) -> String {
    let mut text = String::new();
    for part in parts {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let lower_first = part.chars().next().is_some_and(|c| c.is_lowercase());
        if text.ends_with('-') && !text.ends_with(" -") && lower_first {
            text.pop(); // hyphenated across lines
            text.push_str(part);
        } else if text.is_empty() {
            text = part.into();
        } else {
            text = format!("{text} {part}");
        }
    }
    text
}

fn bullets(lines: &[String]) -> Vec<String> {
    let mut items: Vec<Vec<String>> = vec![];
    for line in lines {
        let s = line.trim();
        if s.starts_with(BULLET) {
            items.push(vec![s.chars().skip(1).collect()]);
        } else if s.chars().count() == 1 && s.chars().all(|c| c.is_ascii_uppercase()) {
            items.push(vec![]); // letter heading in the glossary
        } else if !s.is_empty() {
            if let Some(last) = items.last_mut() {
                last.push(s.into());
            }
        }
    }
    items.iter().map(|i| join(i)).filter(|t| !t.is_empty()).collect()
}

fn groups(lines: &[String]) -> Vec<Vec<String>> {
    let (mut out, mut current) = (vec![], vec![]);
    for line in lines {
        if !line.trim().is_empty() {
            current.push(line.clone());
        } else if !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// starts of `(?<!\S)\S+(?: \S+)*` runs (character offsets)
fn run_starts(line: &str) -> Vec<usize> {
    let c = chars(line);
    let ws = |x: char| x.is_whitespace();
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        if !ws(c[i]) && (i == 0 || ws(c[i - 1])) {
            out.push(i);
            while i < c.len() && !ws(c[i]) {
                i += 1;
            }
            while i + 1 < c.len() && c[i] == ' ' && !ws(c[i + 1]) {
                i += 1;
                while i < c.len() && !ws(c[i]) {
                    i += 1;
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

/// table in columns ; rows = blocks between blank lines -> (headers, rows)
fn table(lines: &[String]) -> (Vec<String>, Vec<Value>) {
    let groups = groups(lines);
    if groups.is_empty() {
        return (vec![], vec![]);
    }
    let mut header_at = 0;
    let mut header = groups[0].clone();
    // some headers: each cell on its own line, a blank apart
    while header.len() == 1 && header[0].split_whitespace().count() <= 3 && header_at + 1 < groups.len() && groups[header_at + 1].len() == 1 && header.len() < 3 {
        header_at += 1;
        header.extend(groups[header_at].iter().cloned());
    }
    let mut positions: Vec<usize> = header.iter().flat_map(|l| run_starts(l)).collect();
    positions.sort();
    let mut starts: Vec<usize> = vec![];
    for pos in positions {
        if starts.last().is_none_or(|s| pos as i64 - *s as i64 > 4) {
            starts.push(pos);
        }
    }
    if starts.len() < 2 {
        return (vec![], vec![]);
    }
    let names: Vec<String> = starts.iter().enumerate().map(|(i, s)| {
        let end = starts.get(i + 1).map(|n| n.saturating_sub(3));
        join(&header.iter().map(|l| slice(l, s.saturating_sub(3), end)).collect::<Vec<_>>())
    }).collect();
    // cells may sit a few chars left of their header: cut each column where every row has a space
    let body: Vec<String> = groups[header_at + 1..].iter().flatten().cloned().collect();
    let clear_at = |c: usize| body.iter().all(|l| {
        let ch = chars(l);
        ch.len() < c || ch[c - 1] == ' '
    });
    let mut bounds = vec![0usize];
    for w in starts.windows(2) {
        let (prev, s) = (w[0], w[1]);
        bounds.push((prev + 2..=s).rev().find(|c| *c >= 1 && clear_at(*c)).unwrap_or(s.saturating_sub(3)));
    }
    bounds.push(10_000);
    let mut rows: Vec<Vec<String>> = vec![];
    for group in &groups[header_at + 1..] {
        let cells: Vec<String> = (0..starts.len()).map(|i| join(&group.iter().map(|l| slice(l, bounds[i], Some(bounds[i + 1]))).collect::<Vec<_>>())).collect();
        if cells.iter().all(|c| c.is_empty()) {
            continue;
        }
        if cells[0].is_empty() && !rows.is_empty() {
            // row broken by a page: carry on with the last
            let last = rows.last_mut().unwrap();
            *last = last.iter().zip(&cells).map(|(a, b)| join(&[a.clone(), b.clone()])).collect();
        } else {
            rows.push(cells);
        }
    }
    let keys = ["term", "meaning", "example"];
    let out = rows.iter().filter(|r| !r[0].is_empty() && r[1..].iter().any(|c| !c.is_empty())).map(|r| {
        let mut m = serde_json::Map::new();
        for (k, v) in keys.iter().zip(r) {
            if !v.is_empty() {
                m.insert(k.to_string(), Value::String(v.clone()));
            }
        }
        Value::Object(m)
    }).collect();
    (names.into_iter().take(3).collect(), out)
}

fn quiz(lines: &[String]) -> Vec<Value> {
    static Q: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\.\s").unwrap());
    static QS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\.\s*").unwrap());
    static A: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^Risposta\.?\s*").unwrap());
    let mut items: Vec<(Vec<String>, Vec<String>)> = vec![];
    let mut mode: Option<bool> = None; // true = question, false = answer
    for line in lines {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        if Q.is_match(s) {
            items.push((vec![QS.replace(s, "").to_string()], vec![]));
            mode = Some(true);
        } else if s.starts_with("Risposta") && !items.is_empty() {
            items.last_mut().unwrap().1.push(A.replace(s, "").to_string());
            mode = Some(false);
        } else if let (Some(m), Some(last)) = (mode, items.last_mut()) {
            if m { last.0.push(s.into()) } else { last.1.push(s.into()) }
        }
    }
    items.iter().filter(|(_, a)| !a.is_empty()).map(|(q, a)| json!({"question": join(q), "answer": join(a)})).collect()
}

fn chapter(id: &str, title: &str, part: &str, body: &[String], pages: &[usize]) -> Value {
    let heads: [(&str, Regex); 6] = [
        ("recap", RECAP.clone()), ("concepts", Regex::new(r"^\s*Concetti chiave in tabella\s*$").unwrap()),
        ("resources", Regex::new(r"^\s*Risorse per approfondire\s*$").unwrap()), ("quiz", Regex::new(r"^\s*Mini-quiz di autovalutazione\s*$").unwrap()),
        ("end", Regex::new(r"^\s*Capitolo completato").unwrap()), ("recap_title", Regex::new(r"^\s*(📚\s*)?Recap del Capitolo").unwrap()),
    ];
    let at: Vec<(&str, Option<usize>)> = heads.iter().map(|(k, p)| (*k, body.iter().position(|l| p.is_match(l)))).collect();
    let where_ = |k: &str| at.iter().find(|(n, _)| *n == k).and_then(|(_, i)| *i);
    let mut order: Vec<usize> = at.iter().filter_map(|(_, i)| *i).collect();
    order.sort();
    let span = |k: &str| -> Vec<String> {
        let Some(w) = where_(k) else { return vec![] };
        let end = order.iter().find(|i| **i > w).copied().unwrap_or(body.len());
        body[w + 1..end].to_vec()
    };
    // python `a or b or c`: index 0 counts as missing
    let main_end = where_("recap_title").filter(|i| *i != 0).or(where_("recap").filter(|i| *i != 0)).unwrap_or(body.len());
    let blurb: Vec<String> = body.iter().skip(1).take_while(|l| !BLANK.is_match(l)).cloned().collect();
    let mut sections = vec![];
    for n in 1..main_end.min(body.len()) {
        if let Some(m) = SECTION.captures(&body[n]) {
            if m[1].starts_with(id) {
                sections.push(json!({"title": format!("{} {}", &m[1], &m[2]), "page": pages[n]}));
            }
        }
    }
    if let Some(r) = where_("recap_title") {
        sections.push(json!({"title": "Recap", "page": pages[r]}));
    }
    let (headers, concepts) = table(&span("concepts"));
    json!({
        "id": id, "part": part, "title": title, "blurb": join(&blurb), "summary": bullets(&span("recap")), "concept_headers": headers,
        "concepts": concepts, "resources": bullets(&span("resources")), "quiz": quiz(&span("quiz")), "page": pages[0], "sections": sections,
    })
}

fn glossary(lines: &[String]) -> Vec<Value> {
    let mut terms = vec![];
    for item in bullets(lines) {
        let c = chars(&item);
        let mut depth: i64 = 0;
        let mut cut = None;
        for (i, ch) in c.iter().enumerate() {
            depth += (*ch == '(') as i64;
            depth -= (*ch == ')') as i64;
            if *ch == '.' && depth == 0 && (i + 1 >= c.len() || c[i + 1] == ' ') {
                cut = Some(i);
                break;
            }
        }
        let Some(cut) = cut.filter(|c| *c <= 80) else { continue };
        terms.push(json!({"term": slice(&item, 0, Some(cut)).trim(), "definition": slice(&item, cut + 1, None).trim()}));
    }
    terms
}

fn cheatsheet(lines: &[String]) -> Vec<Value> {
    static A: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^A\.\d+: (.+)$").unwrap());
    let indent = |l: &str| clen(l) - clen(l.trim_start());
    let base = lines.iter().filter(|l| !l.trim().is_empty()).map(|l| indent(l)).min().unwrap_or(0);
    let mut groups: Vec<(String, String, Vec<String>)> = vec![];
    let mut section = String::new();
    for line in lines {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        let ind = indent(line);
        if let (Some(m), true) = (A.captures(s), ind <= base + 2) {
            section = m[1].to_string();
        } else if ind <= base + 2 {
            match groups.last_mut() {
                Some(g) if g.0 == section && g.2.is_empty() => g.1 = join(&[g.1.clone(), s.to_string()]),
                _ => groups.push((section.clone(), s.into(), vec![])),
            }
        } else if let Some(g) = groups.last_mut() {
            g.2.push(s.into());
        }
    }
    groups.into_iter().filter(|g| !g.2.is_empty()).map(|(s, t, l)| json!({"section": s, "title": t, "lines": l})).collect()
}

/// python `str.title()`
fn title_case(s: &str) -> String {
    let mut out = String::new();
    let mut prev_cased = false;
    for c in s.chars() {
        if c.is_alphabetic() {
            if prev_cased { out.extend(c.to_lowercase()) } else { out.extend(c.to_uppercase()) }
            prev_cased = true;
        } else {
            out.push(c);
            prev_cased = false;
        }
    }
    out
}

pub fn parse_manual(text: &str, pack_id: &str) -> Value {
    let (lines, pages) = clean_lines(text);
    let mut toc: Vec<(String, String)> = vec![];
    let mut first_body: Option<usize> = None;
    for (i, line) in lines.iter().enumerate() {
        let m = CHAPTER.captures(line);
        if let (Some(m), true) = (&m, DOTS.is_match(line)) {
            if !toc.iter().any(|(k, _)| k == &m[1]) {
                toc.push((m[1].to_string(), DOTS.replace(&m[2], "").trim().to_string()));
            }
        } else if m.is_some() && !toc.is_empty() && first_body.is_none() {
            first_body = Some(i);
        }
    }
    if let Some(fb) = first_body.filter(|f| *f != 0) {
        // start at the part heading just above the first chapter
        let lo = fb.saturating_sub(60);
        first_body = Some((lo + 1..=fb).rev().find(|j| PART.is_match(&lines[*j])).unwrap_or(fb));
    }
    let start = first_body.filter(|f| *f != 0).unwrap_or(0);
    let (body, pages) = (&lines[start..], &pages[start..]);
    #[derive(Clone)]
    enum Mark {
        Part(String),
        Chapter(String, String),
        Appendix(String),
        End,
    }
    let mut starts: Vec<(usize, Mark)> = vec![];
    let mut part = String::new();
    for (i, line) in body.iter().enumerate() {
        if let Some(pm) = PART.captures(line) {
            part = title_case(&pm[2]);
            starts.push((i, Mark::Part(pm[2].to_string())));
        } else if let Some(cm) = CHAPTER.captures(line) {
            let id = cm[1].to_string();
            let seen = starts.iter().any(|(_, m)| matches!(m, Mark::Part(x) | Mark::Chapter(x, _) | Mark::Appendix(x) if *x == id));
            if toc.iter().any(|(k, _)| *k == id) && !seen {
                starts.push((i, Mark::Chapter(id, part.clone())));
            }
        } else if let Some(am) = APPENDIX.captures(line) {
            if !DOTS.is_match(line) {
                starts.push((i, Mark::Appendix(am[1].to_string())));
            }
        }
    }
    starts.push((body.len(), Mark::End));
    let mut chapters = vec![];
    let mut appendix: Vec<(String, Vec<String>)> = vec![];
    for n in 0..starts.len() - 1 {
        let (from, to) = (starts[n].0, starts[n + 1].0);
        let chunk = &body[from..to];
        match &starts[n].1 {
            Mark::Chapter(id, part) => {
                let title = toc.iter().find(|(k, _)| k == id).map(|(_, t)| t.clone()).unwrap_or_default();
                chapters.push(chapter(id, &title, part, chunk, &pages[from..to]));
            }
            Mark::Appendix(letter) => {
                let rest: Vec<String> = chunk.iter().skip(1).cloned().collect();
                match appendix.iter_mut().find(|(k, _)| k == letter) {
                    Some(a) => a.1.extend(rest),
                    None => appendix.push((letter.clone(), rest)),
                }
            }
            _ => {}
        }
    }
    let get = |k: &str| appendix.iter().find(|(x, _)| x == k).map(|(_, l)| l.clone()).unwrap_or_default();
    json!({
        "format": 1, "id": pack_id, "title": "Cybearly 2027 — Campo base", "subtitle": "Manuale operativo Mirror Match", "event": "Cybearly 2027",
        "language": "it", "chapters": chapters, "glossary": glossary(&get("B")), "cheatsheet": cheatsheet(&get("A")), "cards": [],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_and_title() {
        assert_eq!(run_starts("Termine   Significato breve    Esempio"), vec![0, 10, 31]);
        assert_eq!(title_case("FONDAMENTA DI RETE"), "Fondamenta Di Rete");
    }
}
