//! folder names: imap modified utf-7 ("&BCEEPwQwBDw-") -> readable (= python `domain/folders.py`)

fn b64(chunk: &str) -> Option<Vec<u8>> {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+,";
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Vec::new();
    for c in chunk.bytes() {
        let v = T.iter().position(|&x| x == c)? as u32;
        bits = (bits << 6) | v;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    Some(out)
}

/// invalid -> same name back
pub fn decode_mailbox_name(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let Some(end) = rest[i..].find('-').map(|e| e + i) else { return name.to_string() };
        let chunk = &rest[i + 1..end];
        if chunk.is_empty() {
            out.push('&');
        } else {
            let Some(bytes) = b64(chunk) else { return name.to_string() };
            if bytes.len() % 2 != 0 {
                return name.to_string();
            }
            let units: Vec<u16> = bytes.chunks(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            match String::from_utf16(&units) {
                Ok(s) => out.push_str(&s),
                Err(_) => return name.to_string(),
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// last path part, readable
pub fn display_name(name: &str) -> String {
    decode_mailbox_name(name.rsplit('/').next().unwrap_or(name))
}
