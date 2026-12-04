//! csv / tsv files (= python `infrastructure/csv_files.py`: delimiter + encoding found by looking)

use crate::application::errors::*;
use crate::application::ports::CsvFiles;
use crate::domain::value::Val;

fn cp1252(bytes: &[u8]) -> Option<String> {
    const HIGH: [u32; 32] = [0x20ac, 0, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152, 0, 0x17d, 0, 0, 0x2018, 0x2019, 0x201c, 0x201d,
                             0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161, 0x203a, 0x153, 0, 0x17e, 0x178];
    bytes.iter().map(|&b| match b {
        0x80..=0x9f => match HIGH[(b - 0x80) as usize] {
            0 => None,
            c => char::from_u32(c),
        },
        _ => Some(b as char),
    }).collect()
}

pub fn decode(raw: &[u8]) -> String {
    let raw = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => cp1252(raw).unwrap_or_else(|| raw.iter().map(|&b| b as char).collect()),
    }
}

/// rows w/ quotes ("a ""b""", line breaks inside quotes)
pub fn parse(text: &str, delim: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted, mut at_start) = (vec![], vec![], String::new(), false, true);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if at_start => {
                quoted = true;
                at_start = false;
            }
            c if c == delim => {
                row.push(std::mem::take(&mut cell));
                at_start = true;
            }
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                at_start = true;
            }
            c => {
                cell.push(c);
                at_start = false;
            }
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// delimiter giving most rows the same width (> 1 column)
pub fn sniff(sample: &str) -> char {
    let mut best = (',', 0usize);
    for d in [',', ';', '\t', '|'] {
        let rows = parse(sample, d);
        let rows: Vec<&Vec<String>> = rows.iter().take(rows.len().saturating_sub(1).max(1)).collect();
        let Some(first) = rows.first() else { continue };
        if first.len() < 2 {
            continue;
        }
        let same = rows.iter().filter(|r| r.len() == first.len()).count();
        if same > best.1 {
            best = (d, same);
        }
    }
    best.0
}

fn field(v: &str) -> String {
    if v.contains([',', '"', '\r', '\n']) { format!("\"{}\"", v.replace('"', "\"\"")) } else { v.to_string() }
}

pub struct CsvAdapter;

impl CsvFiles for CsvAdapter {
    fn read(&self, path: &str) -> AppResult<Vec<Vec<String>>> {
        let raw = std::fs::read(path).map_err(|_| file_access("The file couldn't be read."))?;
        let text = decode(&raw);
        let sample: String = text.chars().take(20000).collect();
        let d = sniff(&sample);
        Ok(parse(&text, d).into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect())
    }

    fn write(&self, path: &str, header: &[String], rows: &[Vec<Val>]) -> AppResult {
        let mut out = String::from("\u{feff}");
        out.push_str(&header.iter().map(|h| field(h)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
        for r in rows {
            out.push_str(&r.iter().map(|v| field(&v.text())).collect::<Vec<_>>().join(","));
            out.push_str("\r\n");
        }
        std::fs::write(path, out).map_err(|_| file_access("The file couldn't be written."))
    }
}
