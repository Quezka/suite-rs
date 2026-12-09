"""Writes crates/stagno/tests/fixtures/python.json from the Python Stagno + DuckNet (../ducknet): addresses, pages, DNS queries.

    python3 tools/stagno_fixtures.py        (from suite-rs; stdlib only)
"""
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE.parent / "ducknet"))

from ducknet import dns, protocol  # noqa: E402
from stagno.core import address, i18n, pages  # noqa: E402

TEXTS = ["", "  pippo  ", "pippo.duck", "duck://Pippo.duck/a b?x=1", "https://example.com", "FTP://x", "file:///etc", "stagno", "duck://stagno/blocked?url=x",
         "bad_name", "pippo.com", "a/b#c", "pippo/percorso/è", "x" * 41, "duck://pippo.duck", "-bad.duck"]


def main():
    out = {"address": [[t, address.parse(t).kind, address.parse(t).url] for t in TEXTS], "pages": {}, "dns": dns._query("pippo.duck", b"\xd0\x0c").hex(),
           "request": protocol.build_request("pippo.duck", "/a").decode()}
    for lang in ("en", "it", "ru"):
        i18n.set_language(lang)
        for scheme in ("", "dark"):
            pages.set_scheme(scheme)
            out["pages"][f"{lang}/{scheme}"] = {"not_found": pages.not_found("x.duck"), "unreachable": pages.unreachable("timed out"),
                                                 "status": pages.status_error(503, "PAPERA-ASSENTE"), "blocked": pages.internal("/blocked?url=https%3A%2F%2Fa.b%2F%3Fq%3D1"),
                                                 "missing": pages.internal("/nope")}
    path = HERE / "crates" / "stagno" / "tests" / "fixtures" / "python.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")
    print("ok")


if __name__ == "__main__":
    main()
