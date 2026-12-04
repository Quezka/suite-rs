//! "Anna <a@x.org>, b@y.org" -> addresses (~ python `email.utils.getaddresses` for usual input)

use super::model::Address;

/// split on commas outside quotes, <> and ()
pub fn parts(text: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut angle, mut paren, mut esc) = (Vec::new(), String::new(), false, false, 0, false);
    for c in text.chars() {
        if esc {
            cur.push(c);
            esc = false;
            continue;
        }
        match c {
            '\\' if quote => { cur.push(c); esc = true; }
            '"' if !angle => { quote = !quote; cur.push(c); }
            '<' if !quote => { angle = true; cur.push(c); }
            '>' if !quote => { angle = false; cur.push(c); }
            '(' if !quote && !angle => { paren += 1; cur.push(c); }
            ')' if !quote && !angle && paren > 0 => { paren -= 1; cur.push(c); }
            ',' if !quote && !angle && paren == 0 => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    let s = if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') { &s[1..s.len() - 1] } else { s };
    s.replace("\\\"", "\"").replace("\\\\", "\\")
}

/// (name, email) per part ; empty parts dropped like python
pub fn get_addresses(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in parts(text) {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        if let (Some(a), Some(b)) = (p.rfind('<'), p.rfind('>')) {
            if a < b {
                let name = unquote(&p[..a]);
                out.push((name.split_whitespace().collect::<Vec<_>>().join(" "), p[a + 1..b].trim().to_string()));
                continue;
            }
        }
        // "a@b (Anna)" -> name from comment
        if let (Some(a), Some(b)) = (p.find('('), p.rfind(')')) {
            if a < b {
                let email = format!("{}{}", &p[..a], &p[b + 1..]).trim().to_string();
                out.push((p[a + 1..b].trim().to_string(), email));
                continue;
            }
        }
        // bare words w/o <> = one address each (python "Anna Rossi" -> "Anna", "Rossi")
        if !p.starts_with('"') && p.split_whitespace().count() > 1 {
            out.extend(p.split_whitespace().map(|w| (String::new(), w.to_string())));
            continue;
        }
        out.push((String::new(), unquote(p)));
    }
    out
}

pub fn addresses(text: &str) -> Vec<Address> {
    get_addresses(text).into_iter().filter(|(_, e)| !e.is_empty()).map(|(n, e)| Address { email: e, name: n }).collect()
}
