//! one quire per user (= python `presentation/background.py` QLocalServer)
//! 2nd launch -> sends `show` | `water` to the 1st, then exits
//! linux: unix socket in `$XDG_RUNTIME_DIR` ; windows: loopback port (only this computer)

use std::io::{Read, Write};
use std::sync::mpsc::{channel, Receiver};

/// what a later launch asked the running quire to do
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Show,
    Water,
}

impl Request {
    fn word(self) -> &'static [u8] {
        match self {
            Request::Show => b"show",
            Request::Water => b"water",
        }
    }
    fn parse(bytes: &[u8]) -> Request {
        if bytes.starts_with(b"water") { Request::Water } else { Request::Show }
    }
}

/// Ok(rx) = this is the first quire, later launches arrive on rx ; Err = another quire got `ask`
/// `wake` runs after each request (repaint the window)
pub fn claim(ask: Request, wake: impl Fn() + Send + 'static) -> Result<Receiver<Request>, ()> {
    imp::claim(ask, wake)
}

fn serve<S: Read>(incoming: impl Iterator<Item = S>, tx: std::sync::mpsc::Sender<Request>, wake: impl Fn()) {
    for mut stream in incoming {
        let mut buf = [0u8; 16];
        let n = stream.read(&mut buf).unwrap_or(0);
        if tx.send(Request::parse(&buf[..n])).is_err() {
            break;
        }
        wake();
    }
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;

    pub fn claim(ask: Request, wake: impl Fn() + Send + 'static) -> Result<Receiver<Request>, ()> {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(crate::infrastructure::paths::data_dir);
        let path = dir.join("quire.sock");
        if let Ok(mut other) = UnixStream::connect(&path) {
            let _ = other.write_all(ask.word());
            return Err(());
        }
        let _ = std::fs::remove_file(&path); // stale socket <- crash
        let (tx, rx) = channel();
        if let Ok(listener) = UnixListener::bind(&path) {
            std::thread::spawn(move || serve(listener.incoming().flatten(), tx, wake));
        }
        Ok(rx)
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    // fixed port: tether = its own ; quire = this one
    const PORT: u16 = 47_613;

    pub fn claim(ask: Request, wake: impl Fn() + Send + 'static) -> Result<Receiver<Request>, ()> {
        let addr = ("127.0.0.1", PORT);
        if let Ok(mut other) = TcpStream::connect(addr) {
            let _ = other.write_all(ask.word());
            return Err(());
        }
        let (tx, rx) = channel();
        if let Ok(listener) = TcpListener::bind(addr) {
            std::thread::spawn(move || serve(listener.incoming().flatten(), tx, wake));
        }
        Ok(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::Request;

    #[test]
    fn words_round_trip() {
        for r in [Request::Show, Request::Water] {
            assert_eq!(Request::parse(r.word()), r);
        }
        assert_eq!(Request::parse(b""), Request::Show);
    }
}
