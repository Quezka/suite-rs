//! DUCK/1 over tcp: one request per connection (= python `ducknet/protocol.py` + `client.py`)

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use crate::application::ports::{Answer, Courier, NetError};

pub const MAX_LINE: usize = 8192;
pub const MAX_HEADERS: usize = 64;
pub const MAX_BODY: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn build_request(name: &str, path: &str) -> Vec<u8> {
    format!("QUACK {name} {path}\r\ncontent-length: 0\r\n\r\n").into_bytes()
}

fn line(r: &mut impl BufRead) -> Result<Option<String>, NetError> {
    let mut buf = Vec::new();
    let n = r.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', &mut buf).map_err(|e| NetError::Unreachable(e.to_string()))?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > MAX_LINE {
        return Err(NetError::BadAnswer);
    }
    Ok(Some(String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string()))
}

/// (code, motto, headers, body) from a DUCK/1 answer
pub fn read_response(r: &mut impl BufRead) -> Result<Answer, NetError> {
    let first = line(r)?.unwrap_or_default();
    let rest = first.strip_prefix("DUCK/1 ").ok_or(NetError::BadAnswer)?;
    let (code, motto) = rest.split_once(' ').unwrap_or((rest, ""));
    if code.len() != 3 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(NetError::BadAnswer);
    }
    let mut headers = HashMap::new();
    loop {
        let l = line(r)?.ok_or(NetError::BadAnswer)?;
        if l.is_empty() {
            break;
        }
        if headers.len() >= MAX_HEADERS || !l.contains(':') {
            return Err(NetError::BadAnswer);
        }
        let (k, v) = l.split_once(':').unwrap();
        headers.insert(k.trim().to_lowercase(), v.trim().to_string());
    }
    let length: usize = headers.get("content-length").map(|v| v.parse().map_err(|_| NetError::BadAnswer)).transpose()?.unwrap_or(0);
    if length > MAX_BODY {
        return Err(NetError::BadAnswer);
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).map_err(|e| NetError::Unreachable(e.to_string()))?;
    Ok(Answer { code: code.parse().unwrap(), motto: motto.into(), headers, body })
}

pub struct DuckCourier;

impl Courier for DuckCourier {
    fn fetch(&self, ip: Ipv4Addr, port: u16, name: &str, path: &str) -> Result<Answer, NetError> {
        let un = |e: std::io::Error| NetError::Unreachable(e.to_string());
        let mut s = TcpStream::connect_timeout(&SocketAddr::from((ip, port)), TIMEOUT).map_err(un)?;
        s.set_read_timeout(Some(TIMEOUT)).ok();
        s.set_write_timeout(Some(TIMEOUT)).ok();
        s.write_all(&build_request(name, path)).map_err(un)?;
        read_response(&mut BufReader::new(s))
    }
}
