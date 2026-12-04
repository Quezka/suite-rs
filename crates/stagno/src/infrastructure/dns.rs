//! ducknet dns: udp | dns-over-https (= python `ducknet/dns.resolve`)

use std::net::{Ipv4Addr, UdpSocket};
use std::time::Duration;

use crate::application::ports::{NetError, Resolver};

pub fn query(name: &str, qid: [u8; 2]) -> Vec<u8> {
    let mut q = qid.to_vec();
    q.extend_from_slice(&[0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0]);
    for part in name.split('.') {
        q.push(part.len() as u8);
        q.extend_from_slice(part.as_bytes());
    }
    q.extend_from_slice(&[0, 0, 1, 0, 1]);
    q
}

pub fn answer(name: &str, qid: [u8; 2], data: &[u8]) -> Result<Ipv4Addr, NetError> {
    if data.len() < 12 || data[..2] != qid {
        return Err(NetError::NotFound("risposta DNS non valida".into()));
    }
    let (rcode, ancount) = (data[3] & 0xF, u16::from_be_bytes([data[6], data[7]]));
    if rcode == 3 {
        return Err(NetError::NotFound(format!("{name} non esiste su DuckNet")));
    }
    if rcode != 0 || ancount == 0 {
        return Err(NetError::NotFound(format!("{name}: il DNS non ha un indirizzo da dare")));
    }
    let n = data.len();
    Ok(Ipv4Addr::new(data[n - 4], data[n - 3], data[n - 2], data[n - 1]))
}

pub struct DuckDns {
    pub server: String,
    pub port: u16,
}

impl Resolver for DuckDns {
    fn resolve(&self, name: &str) -> Result<Ipv4Addr, NetError> {
        let unreachable = |e: String| NetError::Unreachable(e);
        if self.server.starts_with("https://") || self.server.starts_with("http://") {
            let qid = [0, 0];
            let r = ureq::post(&self.server).set("Content-Type", "application/dns-message").set("Accept", "application/dns-message")
                .set("User-Agent", concat!("DuckNet/", env!("CARGO_PKG_VERSION"))).timeout(Duration::from_secs(10)).send_bytes(&query(name, qid))
                .map_err(|e| unreachable(e.to_string()))?;
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut std::io::Read::take(r.into_reader(), 4096), &mut data).map_err(|e| unreachable(e.to_string()))?;
            return answer(name, qid, &data);
        }
        let qid = [0xd0, 0x0c];
        let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| unreachable(e.to_string()))?;
        s.set_read_timeout(Some(Duration::from_secs(3))).ok();
        s.send_to(&query(name, qid), (self.server.as_str(), self.port)).map_err(|e| unreachable(e.to_string()))?;
        let mut buf = [0u8; 512];
        let (n, _) = s.recv_from(&mut buf).map_err(|e| unreachable(if e.kind() == std::io::ErrorKind::WouldBlock { "timed out".into() } else { e.to_string() }))?;
        answer(name, qid, &buf[..n])
    }
}
