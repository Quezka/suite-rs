//! rust answers = python stagno answers (fixtures from `tools/stagno_fixtures.py`)

use stagno::domain::address::{parse, Address};
use stagno::domain::i18n::set_language;
use stagno::domain::pages;
use stagno::infrastructure::dns::query;
use stagno::infrastructure::duck::{build_request, read_response};

fn fx() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/python.json")).unwrap()).unwrap()
}

#[test]
fn addresses_like_python() {
    for a in fx()["address"].as_array().unwrap() {
        let (kind, url) = match parse(a[0].as_str().unwrap()) {
            Address::Duck(u) => ("duck", u),
            Address::Internal(u) => ("internal", u),
            Address::Blocked(u) => ("blocked", u),
            Address::Invalid => ("invalid", String::new()),
        };
        assert_eq!((kind, url.as_str()), (a[1].as_str().unwrap(), a[2].as_str().unwrap()), "{:?}", a[0]);
    }
}

#[test]
fn pages_like_python() {
    // css = suite look (rust only) != python ; compare markup + words without <style>
    let plain = |s: &str| match (s.find("<style>"), s.find("</style>")) {
        (Some(a), Some(b)) => format!("{}{}", &s[..a], &s[b + 8..]),
        _ => s.to_string(),
    };
    for (key, want) in fx()["pages"].as_object().unwrap() {
        let (lang, scheme) = key.split_once('/').unwrap();
        set_language(lang);
        pages::set_scheme(scheme);
        let want = |k: &str| plain(want[k].as_str().unwrap());
        assert_eq!(plain(&pages::not_found("x.duck")), want("not_found"), "{key}");
        assert_eq!(plain(&pages::unreachable("timed out")), want("unreachable"));
        // status page shows a random meme: compare up to it
        let cut = |s: &str| s.split("<div class=meme>").next().unwrap().to_string();
        assert_eq!(cut(&plain(&pages::status_error(503, "PAPERA-ASSENTE"))), cut(&want("status")));
        assert_eq!(plain(&pages::internal("/blocked?url=https%3A%2F%2Fa.b%2F%3Fq%3D1")), want("blocked"));
        assert_eq!(cut(&plain(&pages::internal("/nope"))), cut(&want("missing")));
    }
}

#[test]
fn wire_like_python() {
    let f = fx();
    let hex: String = query("pippo.duck", [0xd0, 0x0c]).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, f["dns"].as_str().unwrap());
    assert_eq!(String::from_utf8(build_request("pippo.duck", "/a")).unwrap(), f["request"].as_str().unwrap());
    let raw = b"DUCK/1 200 QUACK\r\nContent-Type: text/html\r\ncontent-length: 5\r\n\r\nhello";
    let a = read_response(&mut &raw[..]).unwrap();
    assert_eq!((a.code, a.motto.as_str(), a.headers["content-type"].as_str(), a.body.as_slice()), (200, "QUACK", "text/html", &b"hello"[..]));
    assert!(read_response(&mut &b"HTTP/1.1 200 OK\r\n\r\n"[..]).is_err());
}
