//! what the browser needs from outside

use std::collections::HashMap;
use std::net::Ipv4Addr;

#[derive(Clone, Debug, PartialEq)]
pub enum NetError {
    /// name not on ducknet
    NotFound(String),
    /// answer not valid DUCK/1
    BadAnswer,
    /// network: reason
    Unreachable(String),
}

pub struct Answer {
    pub code: u16,
    pub motto: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

/// ducknet dns: name -> relay ip
pub trait Resolver: Send + Sync {
    fn resolve(&self, name: &str) -> Result<Ipv4Addr, NetError>;
}

/// one DUCK/1 request
pub trait Courier: Send + Sync {
    fn fetch(&self, ip: Ipv4Addr, port: u16, name: &str, path: &str) -> Result<Answer, NetError>;
}

pub trait KeyValueStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<&str>);
}
