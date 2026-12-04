"""Writes crates/bivouac/tests/fixtures/* from the Python Bivouac (../bivouac): the made-up manual parsed, a pack file as
Python writes it, review schedules and a study session. Made-up material only (never real manual text).

    ../bivouac/.venv/bin/python tools/bivouac_fixtures.py        (from suite-rs; no Qt needed)
"""
import json
import sys
from datetime import date, timedelta
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE.parent / "bivouac"))
sys.path.insert(0, str(HERE.parent / "bivouac" / "tests"))

from fakes import MANUAL, sample_pack_dict  # noqa: E402
from bivouac.application.study import StudyService  # noqa: E402
from bivouac.domain.srs import Grade, review  # noqa: E402
from bivouac.infrastructure.cybearly import parse_manual  # noqa: E402
from bivouac.infrastructure.packs import JsonPackStore, pack_from_dict, pack_to_dict  # noqa: E402
from bivouac.infrastructure.progress import SqliteProgress  # noqa: E402
from bivouac.infrastructure.settings import MemorySettings  # noqa: E402

OUT = HERE / "crates" / "bivouac" / "tests" / "fixtures"
TODAY = date(2026, 12, 4)


class Clock:
    def today(self):
        return TODAY


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "manual.txt").write_text(MANUAL, encoding="utf-8")
    (OUT / "manual.json").write_text(json.dumps(parse_manual(MANUAL, "cybearly-2099"), ensure_ascii=False, indent=1), encoding="utf-8")
    (OUT / "sample.in.json").write_text(json.dumps(sample_pack_dict(), ensure_ascii=False, indent=1), encoding="utf-8")
    (OUT / "sample.out.json").write_text(json.dumps(pack_to_dict(pack_from_dict(sample_pack_dict())), ensure_ascii=False, indent=1), encoding="utf-8")
    runs = []
    for grades in ([3, 3, 3, 3], [4, 4, 2, 1, 3], [2, 2, 2], [1, 3, 4, 4]):
        s, seen = None, []
        for i, g in enumerate(grades):
            s = review(s, "c", Grade(g), TODAY + timedelta(days=i), TODAY + timedelta(days=20))
            seen.append([s.due.isoformat(), s.interval, s.ease, s.reps, s.lapses])
        runs.append({"grades": grades, "states": seen})
    (OUT / "srs.json").write_text(json.dumps(runs, indent=1), encoding="utf-8")
    folder = OUT / "_tmp"
    folder.mkdir(exist_ok=True)
    store = JsonPackStore(folder)
    store.save(pack_from_dict(sample_pack_dict()))
    study = StudyService(store, SqliteProgress(":memory:"), Clock(), MemorySettings())
    pid = "demo-ctf"
    study.set_read(pid, "1", True)
    for card, grade in (("k:1:xor", Grade.GOOD), ("k:1:base64", Grade.AGAIN), ("g:ctf", Grade.EASY)):
        study.grade(pid, card, grade)
    o = study.overview(pid)
    q = study.queue(pid)
    d = study.digest(pid, "base64")
    result = {
        "overview": [o.due, o.new, o.known, o.seen, o.total, o.reviewed_today, o.streak, o.chapters_read,
                     [[c.id, c.known, c.seen, c.cards, c.read] for c in o.chapters]],
        "queue": [[c.id, c.new, c.interval] for c in q],
        "scopes": [[s.key, s.label, s.cards, s.due] for s in study.scopes(pid)],
        "digest": [[c.id, list(c.takeaways), [k.term for k in c.concepts]] for c in d.chapters],
        "glossary": [t.term for t in study.glossary(pid, "flag")],
    }
    (OUT / "study.json").write_text(json.dumps(result, indent=1), encoding="utf-8")
    for f in folder.iterdir():
        f.unlink()
    folder.rmdir()
    print("ok")


if __name__ == "__main__":
    main()
