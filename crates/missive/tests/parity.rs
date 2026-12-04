//! rust answers = python missive answers (fixtures from `tools/missive_fixtures.py`, made-up mail only)

use std::sync::Arc;

use chrono::NaiveDate;
use missive::application::records::{Block, BlockKind};
use missive::application::services::MailService;
use missive::domain::folders::{decode_mailbox_name, display_name};
use missive::domain::model::{Address, Message};
use missive::domain::outgoing::{forward_subject, forwarded, parse_recipients, quote, reply_recipients, reply_subject};
use missive::domain::providers::{guess_server, smtp_for};
use missive::domain::sanitize::{clean_mail, clean_style, remote_image_allowed, text_of};
use missive::domain::threading::group;
use missive::infrastructure::demo::DemoSource;
use missive::infrastructure::mime::{parse_body, parse_headers};
use missive::infrastructure::passwords::MemoryPasswords;
use missive::infrastructure::store::{iso, SqliteStore};
use serde_json::{json, Value};

fn fixtures() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/python.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

#[test]
fn sanitizer_like_python() {
    let f = fixtures();
    for c in f["cleaned"].as_array().unwrap() {
        let got = clean_mail(s(&c["in"]), c["load"].as_bool().unwrap());
        assert_eq!(got.html, s(&c["html"]), "in: {}", s(&c["in"]));
        assert_eq!(got.blocked_images as u64, c["blocked"].as_u64().unwrap());
        assert_eq!(json!(got.links), c["links"]);
        assert_eq!(json!(got.images), c["images"]);
        assert_eq!(text_of(s(&c["in"])), s(&c["text"]));
    }
    for st in f["styles"].as_array().unwrap() {
        assert_eq!(clean_style(s(&st[0])), s(&st[1]));
    }
    for u in f["urls"].as_array().unwrap() {
        assert_eq!(remote_image_allowed(s(&u[0])), u[1].as_bool().unwrap(), "{}", s(&u[0]));
    }
}

#[test]
fn conversations_like_python() {
    let f = fixtures();
    let m = |uid: i64, subject: &str, mid: &str, irt: &str, refs: &[&str], day: u32| Message {
        account_id: 1, folder: "INBOX".into(), uid, subject: subject.into(), sender: Address::new("a@x.org", "Anna"),
        sent: NaiveDate::from_ymd_opt(2026, 11, day).unwrap().and_hms_opt(9, uid as u32, 0).unwrap(), message_id: mid.into(), in_reply_to: irt.into(),
        references: refs.iter().map(|r| r.to_string()).collect(), ..Default::default()
    };
    let msgs = vec![m(1, "Plan", "<1@x>", "", &[], 1), m(2, "Re: Plan", "<2@x>", "<1@x>", &["<1@x>"], 2), m(3, "RE: [2] plan", "<3@x>", "", &[], 3),
                    m(4, "Other", "<4@x>", "", &[], 4), m(5, "Fwd: Other", "", "", &[], 5), m(6, "Plan", "", "", &[], 6), m(7, "aw: Wg: Sv: Plan", "<7@x>", "", &[], 7),
                    m(8, "", "", "", &[], 8), m(9, "Re:", "<9@x>", "", &[], 8)];
    let got: Vec<Value> = group(&msgs).iter().map(|t| json!([t.id, t.messages.iter().map(|m| m.uid).collect::<Vec<_>>()])).collect();
    assert_eq!(Value::Array(got), f["threads"]);
}

#[test]
fn writing_like_python() {
    let f = &fixtures()["writing"];
    for r in f["recipients"].as_array().unwrap() {
        let got = match parse_recipients(s(&r[0])) {
            Ok(v) => json!(v.iter().map(|a| json!([a.email, a.name])).collect::<Vec<_>>()),
            Err(e) => json!(e.0),
        };
        assert_eq!(got, r[1], "{:?}", r[0]);
    }
    for x in f["subjects"].as_array().unwrap() {
        assert_eq!(reply_subject(s(&x[0])), s(&x[1]));
        assert_eq!(forward_subject(s(&x[0])), s(&x[2]));
    }
    let when = NaiveDate::from_ymd_opt(2026, 3, 5).unwrap().and_hms_opt(8, 7, 0).unwrap();
    assert_eq!(quote("Line one\n\n  \nLine two\n", "Anna", when), s(&f["quote"]));
    assert_eq!(quote("", "Anna", when), s(&f["quote_empty"]));
    let (a, b, c, me) = (Address::new("a@x.org", "Anna"), Address::new("b@x.org", ""), Address::new("C@x.org", "Carla"), "me@x.org");
    assert_eq!(forwarded("Body\n", &a, when, "Subj", &[b.clone(), c.clone()]), s(&f["forwarded"]));
    for (i, everyone) in [false, true].into_iter().enumerate() {
        let (to, cc) = reply_recipients(&a, &[b.clone(), c.clone(), Address::new(me, "")], &[a.clone(), Address::new("d@x.org", "")], me, everyone);
        let j = |v: &[Address]| json!(v.iter().map(|x| json!([x.email, x.name])).collect::<Vec<_>>());
        assert_eq!(json!([j(&to), j(&cc)]), f["reply"][i]);
    }
}

#[test]
fn providers_and_folder_names_like_python() {
    let f = fixtures();
    for p in f["providers"].as_array().unwrap() {
        if s(&p[0]) == "host" {
            let (h, port) = smtp_for(s(&p[1]), "password", "");
            assert_eq!(json!([h, port]), p[2]);
            continue;
        }
        let addr = s(&p[0]);
        let g = guess_server(addr);
        assert_eq!(g.as_ref().map(|g| json!([g.host, g.port, g.app_password, g.oauth])).unwrap_or(Value::Null), p[1], "{addr}");
    }
    let all = f["providers"].as_array().unwrap();
    let mut i = 0;
    while i < all.len() && s(&all[i][0]) != "host" {
        for (k, auth) in ["password", "google", "microsoft"].iter().enumerate() {
            let p = &all[i + k];
            let addr = s(&p[0]);
            let host = guess_server(addr).map(|g| g.host).unwrap_or_default();
            let (h, port) = smtp_for(&host, auth, addr);
            assert_eq!(json!([h, port]), p[2], "{addr} {auth}");
        }
        i += 3;
    }
    for n in f["names"].as_array().unwrap() {
        assert_eq!(decode_mailbox_name(s(&n[0])), s(&n[1]));
        assert_eq!(display_name(s(&n[0])), s(&n[2]));
    }
}

#[test]
fn mime_like_python() {
    // python fixtures made on a +01:00 laptop
    unsafe { std::env::set_var("TZ", "Europe/Rome") };
    for m in fixtures()["mime"].as_array().unwrap() {
        let raw: Vec<u8> = s(&m["raw"]).chars().map(|c| c as u32 as u8).collect();
        let h = parse_headers(1, "INBOX", 5, "\\Seen \\Flagged", &raw);
        let want = &m["headers"];
        assert_eq!(h.subject, s(&want[0]));
        assert_eq!(json!([h.sender.email, h.sender.name]), want[1]);
        if raw.windows(5).any(|w| w == b"Date:") {
            assert_eq!(iso(&h.sent), s(&want[2]));
        }
        assert_eq!(json!(h.to.iter().map(|a| json!([a.email, a.name])).collect::<Vec<_>>()), want[3]);
        assert_eq!(json!(h.cc.iter().map(|a| json!([a.email, a.name])).collect::<Vec<_>>()), want[4]);
        assert_eq!((h.message_id.as_str(), h.in_reply_to.as_str()), (s(&want[5]), s(&want[6])));
        assert_eq!(json!(h.references), want[7]);
        assert!(h.seen && h.flagged);
        let (t, html, att) = parse_body(&raw);
        let body = &m["body"];
        assert_eq!(t.as_deref().map(|x| x.trim_end().to_string()), body[0].as_str().map(|x| x.trim_end().to_string()), "text of {}", &s(&m["raw"])[..40]);
        assert_eq!(html.as_deref().map(|x| x.trim_end().to_string()), body[1].as_str().map(|x| x.trim_end().to_string()));
        assert_eq!(att, body[2].as_bool().unwrap());
    }
}

fn service(path: &std::path::Path) -> MailService {
    let now = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap().and_hms_opt(12, 0, 0).unwrap();
    MailService::new(Arc::new(SqliteStore::open(path).unwrap()), Arc::new(DemoSource::new(now)), Some(Arc::new(MemoryPasswords::default())), None, None)
}

fn thread_json(t: &missive::application::records::ThreadRecord) -> Value {
    json!([t.subject, t.people, t.snippet, iso(&t.latest), t.unread, t.count, t.flagged, t.has_attachments,
           t.keys.iter().map(|k| json!([k.0, k.1, k.2])).collect::<Vec<_>>(), t.sender])
}

#[test]
fn python_mail_db_reads_the_same() {
    let f = &fixtures()["store"];
    let tmp = std::env::temp_dir().join(format!("missive-parity-{}.db", std::process::id()));
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/python.db"), &tmp).unwrap();
    let svc = service(&tmp);
    let folders: Vec<Value> = svc.folders().iter().map(|x| json!([x.account_id, x.name, x.role, x.unread, x.total, x.title])).collect();
    assert_eq!(Value::Array(folders), f["folders"]);
    assert_eq!(Value::Array(svc.threads(None, None, "").iter().map(thread_json).collect()), f["all"]);
    assert_eq!(Value::Array(svc.threads(Some(1), Some("INBOX"), "").iter().map(thread_json).collect()), f["school_inbox"]);
    assert_eq!(Value::Array(svc.threads(None, None, "homework").iter().map(thread_json).collect()), f["search"]);
    let r = svc.reply_draft(&(1, "INBOX".into(), 3), true).unwrap();
    assert_eq!(json!({"account_id": r.account_id, "to": r.to, "cc": r.cc, "bcc": r.bcc, "subject": r.subject, "text": r.text, "in_reply_to": r.in_reply_to,
                      "references": r.references}), f["reply"]);
    let fw = svc.forward_draft(&(1, "INBOX".into(), 1)).unwrap();
    assert_eq!(fw.text, s(&f["forward"]["text"]));
    assert_eq!(fw.subject, s(&f["forward"]["subject"]));
    let m = svc.open(&(1, "INBOX".into(), 1), false, false).unwrap();
    let want = &f["open"];
    assert_eq!(json!([m.subject, m.sender, m.sender_email, m.to, m.cc, iso(&m.sent), m.html, m.text, m.blocked_images, m.links, m.images]), *want);
    assert!(m.blocks.iter().any(|b: &Block| b.kind == BlockKind::Text && b.runs.iter().any(|r| r.bold && r.text == "ER diagram")));
    assert!(m.blocks.iter().any(|b| b.runs.iter().any(|r| r.link.as_deref() == Some("https://school.example/notes"))));
    drop(svc);
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn rust_writes_rows_like_python() {
    let f = &fixtures()["store"];
    let tmp = std::env::temp_dir().join(format!("missive-rows-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    {
        let svc = service(&tmp);
        for a in [missive::infrastructure::demo::school(), missive::infrastructure::demo::home()] {
            svc.add_account(&a).unwrap();
        }
        svc.sync(None, |_, _, _| true).unwrap();
        svc.open(&(1, "INBOX".into(), 1), false, true).unwrap();
        svc.toggle_flag(&(2, "INBOX".into(), 3)).unwrap();
    }
    let conn = rusqlite::Connection::open(&tmp).unwrap();
    let mut st = conn.prepare("SELECT account_id, folder, uid, subject, sender_email, sender_name, sent, recipients, cc, message_id, in_reply_to, refs, snippet, seen, flagged, \
                               has_attachments FROM messages ORDER BY id").unwrap();
    let rows: Vec<Value> = st.query_map([], |r| {
        let mut v = vec![];
        for i in 0..16 {
            v.push(match r.get_ref(i)? {
                rusqlite::types::ValueRef::Integer(n) => json!(n),
                rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                _ => Value::Null,
            });
        }
        Ok(Value::Array(v))
    }).unwrap().map(|r| r.unwrap()).collect();
    assert_eq!(Value::Array(rows), f["rows"]);
    let _ = std::fs::remove_file(&tmp);
}
