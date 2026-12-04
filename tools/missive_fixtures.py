"""Writes crates/missive/tests/fixtures/* from the Python Missive (../missive): sanitizer, conversations, writing
rules, providers, folder names, MIME parsing and a mail.db the Rust store must read. Made-up mail only.

    ../missive/.venv/bin/python tools/missive_fixtures.py        (from suite-rs; no Qt needed)
"""
import base64
import json
import sys
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE.parent / "missive"))

from missive.application.services import MailService  # noqa: E402
from missive.domain import (Address, DomainError, Message, clean_mail, decode_mailbox_name, display_name, forward_subject,  # noqa: E402
                            forwarded, group, guess_server, parse_recipients, quote, remote_image_allowed, reply_recipients,
                            reply_subject, smtp_for, text_of)
from missive.domain.sanitize import clean_style  # noqa: E402
from missive.infrastructure.demo_source import HOME, SCHOOL, DemoSource  # noqa: E402
from missive.infrastructure.imap_source import parse_body, parse_headers  # noqa: E402
from missive.infrastructure.passwords import MemoryPasswords  # noqa: E402
from missive.infrastructure.sqlite_store import SqliteStore  # noqa: E402

OUT = HERE / "crates" / "missive" / "tests" / "fixtures"
NOW = datetime(2026, 12, 4, 12, 0)
PNG = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="

HTML = [
    '<p onclick="x()">Hi <b>there</b></p><script>steal()</script><style>p{}</style><img src="https://t.example/p.gif">'
    '<a href="javascript:evil()">bad</a><a href="https://ok.example/page">good</a><form action="/x"><input></form>',
    "<p>one <b>two",
    "<p>Hello</p><script>x</script><div>World &amp; all</div>",
    f'<p>Hi</p><img src="{PNG}" alt="logo"><img src="https://cdn.example.com/a.png">',
    '<img src="http://192.168.1.1/reboot"><img src="http://localhost/x"><img src="https://cdn.example.com/a.png">',
    '<img src="cid:logo@x" alt="Logo"><img src="data:text/html;base64,PHNjcmlwdD4="><img>',
    "".join(f'<img src="https://cdn.example.com/{i % 60}.png">' for i in range(200)),
    '<table width="600" bgcolor="#fff" onclick="x()" background="http://t.example/a.png"><tr><td align="center" colspan="2" '
    'style="color:#123456;padding:8px 4px;background:url(http://t.example/p)">Hi</td></tr></table>',
    '<p style="color:red&quot; onmouseover=&quot;x()">t</p><td width="1 onload=x">y</td>',
    '<div style="display:none">preview <div>inner</div> text</div><p>Real</p>',
    '<span style="font-size:0px;opacity:0">x</span><span style="font-size:0.9em">Seen</span>',
    '<div style="display:none">Everything after a tag that never closes',
    '<section><font color="red" face="x">Hi</font></section>',
    '<!DOCTYPE html><html><head><title>T</title><style>.a{}</style></head><body><!-- c --><h1 align=center>Big &copy; 2026</h1>'
    '<ul><li>One<li>Two &lt;3</li></ul><blockquote>Q &quot;x&quot; it\'s</blockquote><pre>a  b\n c</pre><br/><hr>'
    '<A HREF="mailto:a@b.org" style="font-weight:bold">Mail</A> &nbsp;&#8364;&#x41;</body></html>',
    '<p>Price: 5 &euro; &amp; tax</p><a href=https://x.example/q?a=1&amp;b=2>link</a><a>no href</a></a><i>open',
]
STYLES = ["color: expression(alert(1)); position: fixed; width: 10px", "background: #ff0000 !important; font-weight: bold",
          "font-family: Arial, 'Helvetica Neue'; behavior: url(x.htc)", "margin: 0 auto; line-height: 1.5em; text-align: CENTER"]
URLS = ["https://cdn.example.com/a.png", "http://news.example.org/x.gif", "https://8.8.8.8/a.png", "http://localhost/a.png", "http://127.0.0.1/a.png",
        "http://192.168.1.1/reboot", "http://10.0.0.5/a.png", "http://169.254.169.254/latest/meta-data", "http://[::1]/a.png", "http://nas.lan/a.png",
        "http://printer.local/a.png", "http://intranet/a.png", "https://user:pass@cdn.example.com/a.png", "ftp://cdn.example.com/a.png",
        "file:///etc/passwd", "javascript:alert(1)", "", "http://100.64.0.1/a", "HTTPS://CDN.Example.COM:8443/a.png"]


def msg(uid, subject, mid="", irt="", refs=(), day=1, sender="a@x.org", name="Anna"):
    return Message(1, "INBOX", uid, subject, Address(sender, name), datetime(2026, 11, day, 9, uid), message_id=mid, in_reply_to=irt,
                   references=tuple(refs))


def raw_messages():
    png = base64.b64encode(b"\x89PNG fake").decode()
    return [
        b"From: =?utf-8?q?Jos=C3=A9_P=C3=A9rez?= <jose@x.org>\r\nTo: Anna <a@x.org>, \"Rossi, M.\" <m@y.org>\r\nCc: c@z.org (Carla)\r\n"
        b"Subject: =?utf-8?b?w4ggZmF0dG8=?=\r\nDate: Tue, 01 Dec 2026 10:15:00 +0100\r\nMessage-ID: <abc@x.org>\r\n"
        b"In-Reply-To: <prev@x.org>\r\nReferences: <first@x.org>\r\n <prev@x.org>\r\n\r\n",
        b"From: a@x.org\r\nSubject: s\r\nContent-Type: multipart/mixed; boundary=B\r\n\r\n--B\r\nContent-Type: multipart/alternative; boundary=A\r\n\r\n"
        b"--A\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello plain\r\n--A\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Hello <b>html</b></p>\r\n--A--\r\n"
        b"--B\r\nContent-Type: application/pdf; name=a.pdf\r\nContent-Disposition: attachment; filename=a.pdf\r\n\r\nJVBERg==\r\n--B--\r\n",
        b"From: a@x.org\r\nSubject: s\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Only <i>html</i></p>",
        b"From: a@x.org\r\nSubject: s\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nCaff=E8 e t=E8\r\n",
        b"From: a@x.org\r\nSubject: s\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=R\r\n\r\n--R\r\nContent-Type: text/html; charset=utf-8\r\n\r\n"
        b"<p>Hi</p><img src=\"cid:logo@x\"><img src=\"cid:missing@x\">\r\n--R\r\nContent-Type: image/png\r\nContent-ID: <logo@x>\r\nContent-Transfer-Encoding: base64\r\n\r\n"
        + png.encode() + b"\r\n--R--\r\n",
    ]


def store_fixture():
    path = OUT / "python.db"
    if path.exists():
        path.unlink()
    store = SqliteStore(path)
    store.add_account(SCHOOL)
    store.add_account(HOME)
    service = MailService(store, DemoSource(NOW), MemoryPasswords())
    service.sync()
    service.open(1, "INBOX", 1)
    service.toggle_flag((2, "INBOX", 3))
    store.close()
    store = SqliteStore(path)
    service = MailService(store, DemoSource(NOW), MemoryPasswords())
    def thr(t):
        return [t.subject, t.people, t.snippet, t.latest.isoformat(), t.unread, t.count, t.flagged, t.has_attachments, [list(k) for k in t.keys], t.sender]
    out = {
        "folders": [[f.account_id, f.name, f.role, f.unread, f.total, f.title] for f in service.folders()],
        "all": [thr(t) for t in service.threads()],
        "school_inbox": [thr(t) for t in service.threads(1, "INBOX")],
        "search": [thr(t) for t in service.threads(None, None, "homework")],
        "reply": vars(service.reply_draft((1, "INBOX", 3), everyone=True)),
        "forward": vars(service.forward_draft((1, "INBOX", 1))),
    }
    m = service.open(1, "INBOX", 1, mark_seen=False)
    out["open"] = [m.subject, m.sender, m.sender_email, m.to, m.cc, m.sent.isoformat(), m.html, m.text, m.blocked_images, list(m.links), list(m.images)]
    out["rows"] = [list(r) for r in store.conn.execute(
        "SELECT account_id, folder, uid, subject, sender_email, sender_name, sent, recipients, cc, message_id, in_reply_to, refs, snippet, seen, flagged, "
        "has_attachments FROM messages ORDER BY id")]
    store.close()
    return out


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    cleaned = []
    for h in HTML:
        for load in (False, True):
            c = clean_mail(h, load)
            cleaned.append({"in": h, "load": load, "html": c[0], "blocked": c[1], "links": list(c[2]), "images": list(c[3]), "text": text_of(h)})
    threads = [msg(1, "Plan", "<1@x>"), msg(2, "Re: Plan", "<2@x>", "<1@x>", ("<1@x>",), 2), msg(3, "RE: [2] plan", "<3@x>", day=3),
               msg(4, "Other", "<4@x>", day=4), msg(5, "Fwd: Other", "", day=5), msg(6, "Plan", "", day=6), msg(7, "aw: Wg: Sv: Plan", "<7@x>", day=7),
               msg(8, "", "", day=8), msg(9, "Re:", "<9@x>", day=8)]
    def rec(text):
        try:
            return [[a.email, a.name] for a in parse_recipients(text)]
        except DomainError as e:
            return str(e)
    when = datetime(2026, 3, 5, 8, 7)
    a, b, c, me = Address("a@x.org", "Anna"), Address("b@x.org"), Address("C@x.org", "Carla"), "me@x.org"
    writing = {
        "recipients": [[t, rec(t)] for t in ["Anna <a@x.org>, b@y.org", "a@x.org; b@y.org,", "  ", "Anna Rossi", "bad@", "\"Rossi, M.\" <m@y.org>",
                                              "a@x.org\nBcc: z@z.org", "x@y.z (Zed)", "<a@x.org>", "a@x.org;;b@x.org"]],
        "subjects": [[s, reply_subject(s), forward_subject(s)] for s in ["Plan", "Re: Plan", "RE:Plan", "", "Fwd: x", "fwd : y", "  spaced  "]],
        "quote": quote("Line one\n\n  \nLine two\n", "Anna", when),
        "quote_empty": quote("", "Anna", when),
        "forwarded": forwarded("Body\n", a, when, "Subj", (b, c)),
        "reply": [[[[x.email, x.name] for x in r] for r in reply_recipients(a, (b, c, Address(me)), (a, Address("d@x.org")), me, e)] for e in (False, True)],
    }
    providers = [[addr, (lambda s: [s.host, s.port, s.app_password, s.oauth] if s else None)(guess_server(addr)), list(smtp_for(guess_server(addr).host if guess_server(addr) else "", auth, addr))]
                 for addr in ["a@gmail.com", "b@outlook.it", "c@school.edu", "d@libero.it", "bad", "e@company.com", " f@ICLOUD.COM "] for auth in ("password", "google", "microsoft")]
    providers += [["host", h, list(smtp_for(h))] for h in ["imaps.example.org", "mail.example.org", "IMAP.Gmail.com"]]
    names = [[n, decode_mailbox_name(n), display_name(n)] for n in ["INBOX", "[Gmail]/&BCEEPwQwBDw-", "&AOk-t&AOk-", "A &- B", "Bad&ZZZ", "Posta/In&AOk-viata", "&-", "x&"]]
    mime = []
    for raw in raw_messages():
        h = parse_headers(1, "INBOX", 5, "\\Seen \\Flagged", raw)
        t, html, att = parse_body(raw)
        mime.append({"raw": raw.decode("latin-1"), "headers": [h.subject, [h.sender.email, h.sender.name], h.sent.isoformat(), [[x.email, x.name] for x in h.to],
                                                              [[x.email, x.name] for x in h.cc], h.message_id, h.in_reply_to, list(h.references), h.seen, h.flagged],
                     "body": [t, html, att]})
    grouped = [[t.id, [m.uid for m in t.messages]] for t in group(threads)]
    data = {"cleaned": cleaned, "styles": [[s, clean_style(s)] for s in STYLES], "urls": [[u, remote_image_allowed(u)] for u in URLS],
            "threads": grouped, "writing": writing, "providers": providers, "names": names, "mime": mime, "store": store_fixture()}
    (OUT / "python.json").write_text(json.dumps(data, ensure_ascii=False, indent=1), encoding="utf-8")
    print("ok")


if __name__ == "__main__":
    main()
