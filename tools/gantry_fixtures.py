"""Writes crates/gantry/tests/fixtures/* from the Python Gantry (../gantry): .gan files as Python writes them, a
scripted editing session, the project record, the CSV and the critical path. The Rust port must give the same.

    ../gantry/.venv/bin/python tools/gantry_fixtures.py        (from suite-rs; no Qt needed)
"""
import itertools
import json
import shutil
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE.parent / "gantry"))

from gantry.application.editor import Editor  # noqa: E402
from gantry.application.inputs import AssignInput, DepInput, ProjectInfo, ResourceInput, TaskInput  # noqa: E402
from gantry.domain import DepKind  # noqa: E402
from gantry.infrastructure import files as files_module  # noqa: E402
from gantry.infrastructure.files import GanFiles  # noqa: E402

OUT = HERE / "crates" / "gantry" / "tests" / "fixtures"
TODAY = date(2026, 10, 1)


class FixedDate(date):
    @classmethod
    def today(cls):
        return TODAY


files_module.date = FixedDate  # view-date of new files


def editor() -> Editor:
    counter = itertools.count(1)
    return Editor(GanFiles(), today=lambda: TODAY, new_uid=lambda: f"uid{next(counter)}")


def record_json(e: Editor) -> dict:
    r = e.project()
    task = lambda t: {"id": t.id, "name": t.name, "parent": t.parent, "depth": t.depth, "wbs": t.wbs, "start": t.start.isoformat(),  # noqa: E731
                      "end": t.end.isoformat(), "duration": t.duration, "complete": t.complete, "milestone": t.milestone, "summary": t.summary,
                      "critical": t.critical, "late": t.late, "cost": t.cost, "successors": list(t.successors),
                      "deps": [[d.pred, d.kind.value, d.lag, d.strong] for d in t.deps], "assign": [[a.resource, a.load] for a in t.assignments]}
    return {"tasks": [task(t) for t in r.tasks],
            "resources": [[x.id, x.name, x.role_name, x.tasks, x.peak_load, x.overloaded] for x in r.resources],
            "start": r.start.isoformat() if r.start else None, "finish": r.finish.isoformat() if r.finish else None,
            "duration": r.duration, "complete": r.complete, "cost": r.cost, "late": r.late}


def session(e: Editor):
    """Every kind of edit, in an order that exercises the scheduler and the tree."""
    e.new("Session")
    e.set_info(ProjectInfo("Session", "School", "https://example.org", "A test run"))
    a = e.add_task(name="Design")
    b = e.add_task(name="Build", after=a)
    c = e.add_task(name="Test", after=b)
    d = e.add_task(name="Ship", after=c)
    sub = e.add_task(name="Part one", parent=b)
    sub2 = e.add_task(name="Part two", parent=b)
    e.update_task(a, TaskInput("Design", date(2026, 10, 5), duration=4, complete=100, notes="Sketches"))
    e.update_task(sub, TaskInput("Part one", date(2026, 10, 7), duration=3, complete=40, deps=(DepInput(a),)))
    e.update_task(sub2, TaskInput("Part two", date(2026, 10, 7), duration=2, deps=(DepInput(sub, DepKind.START_START, 1),)))
    e.update_task(c, TaskInput("Test", date(2026, 10, 5), duration=3, deps=(DepInput(b, lag=2),)))
    e.update_task(d, TaskInput("Ship", date(2026, 10, 5), milestone=True, deps=(DepInput(c, DepKind.FINISH_FINISH),)))
    alice = e.add_resource(ResourceInput("Alice", rate=120.0))
    bob = e.add_resource(ResourceInput("Bob", rate=80.5))
    role = e.add_role("Developer")
    e.update_resource(bob, ResourceInput("Bob", role=role, email="bob@example.org", rate=80.5))
    e.assign(sub, alice, 100.0)
    e.assign(sub2, alice, 50.0)
    e.assign(c, bob, 100.0)
    e.update_task(a, TaskInput("Design", date(2026, 10, 5), duration=4, complete=100, cost=250.0,
                               assignments=(AssignInput(alice, 60.0),)))
    e.add_holiday(date(2026, 10, 12))
    e.add_vacation(bob, date(2026, 10, 20), date(2026, 10, 19))
    dup = e.duplicate(b)
    e.indent(c)
    e.outdent(c)
    e.move_up(d)
    e.move_down(d)
    e.relocate(dup, None, a)
    e.set_complete(b, 70)
    e.move_task_by(c, 3)
    e.resize_task_to(sub2, date(2026, 10, 20))
    e.link(a, d)
    e.unlink(a, d)
    e.set_weekdays_off([5, 6])
    e.rename_task(d, "Ship it")
    e.delete_tasks([dup])


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    shutil.copy(HERE.parent / "gantry" / "tests" / "data" / "sample.gan", OUT / "sample.gan")
    files = GanFiles()
    project = files.read(str(OUT / "sample.gan"))
    (OUT / "sample.out.gan").write_bytes(files.encode(project))
    e = editor()
    e.open(str(OUT / "sample.gan"))
    (OUT / "sample.record.json").write_text(json.dumps(record_json(e), indent=1), encoding="utf-8")
    (OUT / "sample.csv").write_text(e.csv(), encoding="utf-8", newline="")
    e = editor()
    session(e)
    (OUT / "session.gan").write_bytes(e._files.encode(e._project))
    (OUT / "session.record.json").write_text(json.dumps(record_json(e), indent=1), encoding="utf-8")
    (OUT / "session.csv").write_text(e.csv(), encoding="utf-8", newline="")
    w = e.workload(1, date(2026, 10, 1), date(2026, 10, 31))
    (OUT / "session.workload.json").write_text(json.dumps([[d.isoformat(), load, off] for d, load, off in w.days]), encoding="utf-8")
    print("ok")


if __name__ == "__main__":
    main()
