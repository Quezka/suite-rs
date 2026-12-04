//! cleaned html -> blocks of styled runs, for a reader w/o web engine (rust only)

use super::sanitize::{tokens, Token};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub mono: bool,
    pub small: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BlockKind {
    Text,
    /// 1..6
    Heading(u8),
    Rule,
    /// data: | https: src, alt
    Image(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub runs: Vec<Run>,
    /// blockquote depth
    pub quote: u8,
    /// "•" | "3." | ""
    pub bullet: String,
    pub list_depth: u8,
    pub pre: bool,
}

const BREAKS: &[&str] = &["p", "div", "li", "tr", "table", "blockquote", "pre", "ul", "ol", "dl", "dt", "dd", "center", "address", "h1", "h2", "h3", "h4", "h5",
                          "h6", "caption", "thead", "tbody", "tfoot"];

#[derive(Default, Clone, Copy)]
struct Style {
    bold: u8,
    italic: u8,
    underline: u8,
    strike: u8,
    mono: u8,
    small: u8,
}

struct Builder {
    blocks: Vec<Block>,
    runs: Vec<Run>,
    quote: u8,
    heading: u8,
    pre: u8,
    lists: Vec<(bool, usize)>,
    bullet: String,
}

impl Builder {
    fn end_block(&mut self) {
        let mut runs = std::mem::take(&mut self.runs);
        if self.pre == 0 {
            // collapse spaces across runs, trim ends
            let mut last_space = true;
            for r in runs.iter_mut() {
                let mut t = String::new();
                for c in r.text.chars() {
                    if c.is_whitespace() && c != '\u{a0}' {
                        if !last_space {
                            t.push(' ');
                        }
                        last_space = true;
                    } else {
                        t.push(c);
                        last_space = false;
                    }
                }
                r.text = t;
            }
            if let Some(r) = runs.iter_mut().rev().find(|r| !r.text.is_empty()) {
                r.text = r.text.trim_end().to_string();
            }
            runs.retain(|r| !r.text.is_empty());
        }
        if runs.iter().any(|r| !r.text.trim().is_empty()) {
            let kind = if self.heading > 0 { BlockKind::Heading(self.heading) } else { BlockKind::Text };
            self.blocks.push(Block { kind, runs, quote: self.quote, bullet: std::mem::take(&mut self.bullet), list_depth: self.lists.len() as u8, pre: self.pre > 0 });
        }
    }
    fn push_block(&mut self, kind: BlockKind) {
        self.end_block();
        self.blocks.push(Block { kind, runs: vec![], quote: self.quote, bullet: String::new(), list_depth: self.lists.len() as u8, pre: false });
    }
}

pub fn blocks(safe_html: &str) -> Vec<Block> {
    let mut b = Builder { blocks: vec![], runs: vec![], quote: 0, heading: 0, pre: 0, lists: vec![], bullet: String::new() };
    let mut style = Style::default();
    let mut links: Vec<Option<String>> = vec![];
    for tok in tokens(safe_html) {
        match tok {
            Token::Start(t, attrs) => {
                let get = |n: &str| attrs.iter().find(|(k, _)| k == n).and_then(|(_, v)| v.clone()).unwrap_or_default();
                if BREAKS.contains(&t.as_str()) {
                    b.end_block();
                }
                match t.as_str() {
                    "br" => b.end_block(),
                    "hr" => b.push_block(BlockKind::Rule),
                    "img" => b.push_block(BlockKind::Image(get("src"), get("alt"))),
                    "b" | "strong" | "th" => style.bold += 1,
                    "i" | "em" | "cite" | "var" | "q" => style.italic += 1,
                    "u" | "ins" => style.underline += 1,
                    "s" | "strike" | "del" => style.strike += 1,
                    "code" | "kbd" | "samp" | "tt" => style.mono += 1,
                    "small" | "sub" | "sup" => style.small += 1,
                    "pre" => {
                        b.pre += 1;
                        style.mono += 1;
                    }
                    "blockquote" => b.quote += 1,
                    "ul" => b.lists.push((false, 0)),
                    "ol" => b.lists.push((true, 0)),
                    "li" => {
                        if let Some((ordered, n)) = b.lists.last_mut() {
                            *n += 1;
                            b.bullet = if *ordered { format!("{n}.") } else { "•".into() };
                        } else {
                            b.bullet = "•".into();
                        }
                    }
                    "a" => links.push(Some(get("href"))),
                    h if h.len() == 2 && h.starts_with('h') && h.as_bytes()[1].is_ascii_digit() => b.heading = h.as_bytes()[1] - b'0',
                    _ => {}
                }
            }
            Token::End(t) => {
                match t.as_str() {
                    "b" | "strong" | "th" => style.bold = style.bold.saturating_sub(1),
                    "i" | "em" | "cite" | "var" | "q" => style.italic = style.italic.saturating_sub(1),
                    "u" | "ins" => style.underline = style.underline.saturating_sub(1),
                    "s" | "strike" | "del" => style.strike = style.strike.saturating_sub(1),
                    "code" | "kbd" | "samp" | "tt" => style.mono = style.mono.saturating_sub(1),
                    "small" | "sub" | "sup" => style.small = style.small.saturating_sub(1),
                    "pre" => {
                        b.end_block();
                        b.pre = b.pre.saturating_sub(1);
                        style.mono = style.mono.saturating_sub(1);
                    }
                    "blockquote" => {
                        b.end_block();
                        b.quote = b.quote.saturating_sub(1);
                    }
                    "ul" | "ol" => {
                        b.end_block();
                        b.lists.pop();
                    }
                    "a" => {
                        links.pop();
                    }
                    h if h.len() == 2 && h.starts_with('h') && h.as_bytes()[1].is_ascii_digit() => {
                        b.end_block();
                        b.heading = 0;
                    }
                    _ => {
                        if BREAKS.contains(&t.as_str()) {
                            b.end_block();
                        }
                    }
                }
                if t == "td" || t == "th" {
                    // cells side by side: a space between
                    b.runs.push(Run { text: " ".into(), ..Default::default() });
                }
            }
            Token::Data(d) => {
                let link = links.iter().rev().find_map(|l| l.clone());
                b.runs.push(Run { text: d, bold: style.bold > 0, italic: style.italic > 0, underline: style.underline > 0 || link.is_some(), strike: style.strike > 0,
                                  mono: style.mono > 0, small: style.small > 0, link });
            }
        }
    }
    b.end_block();
    // merge neighbour runs w/ same style
    for bl in b.blocks.iter_mut() {
        let mut merged: Vec<Run> = Vec::new();
        for r in bl.runs.drain(..) {
            if let Some(last) = merged.last_mut() {
                let same = Run { text: String::new(), ..last.clone() } == Run { text: String::new(), ..r.clone() };
                if same {
                    last.text.push_str(&r.text);
                    continue;
                }
            }
            merged.push(r);
        }
        bl.runs = merged;
    }
    b.blocks
}

/// plain text -> blocks: one per line ; "> " lines quoted ; urls -> links
pub fn text_blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut quote = 0u8;
        let mut l = line;
        while let Some(r) = l.strip_prefix('>') {
            quote += 1;
            l = r.strip_prefix(' ').unwrap_or(r);
        }
        let mut runs = Vec::new();
        for (i, word) in l.split(' ').enumerate() {
            let sep = if i == 0 { "" } else { " " };
            if word.starts_with("http://") || word.starts_with("https://") {
                if !sep.is_empty() {
                    runs.push(Run { text: sep.into(), ..Default::default() });
                }
                let w = word.trim_end_matches(['.', ',', ')', ';', ':']);
                runs.push(Run { text: w.into(), underline: true, link: Some(w.into()), ..Default::default() });
                if w.len() < word.len() {
                    runs.push(Run { text: word[w.len()..].into(), ..Default::default() });
                }
            } else {
                match runs.last_mut() {
                    Some(Run { link: None, text, .. }) => {
                        text.push_str(sep);
                        text.push_str(word);
                    }
                    _ => runs.push(Run { text: format!("{sep}{word}"), ..Default::default() }),
                }
            }
        }
        out.push(Block { kind: BlockKind::Text, runs, quote, bullet: String::new(), list_depth: 0, pre: false });
    }
    out
}
