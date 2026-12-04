"""Writes crates/folio/tests/fixtures/* from the Python Folio (../folio): the demo database, value rules, criteria,
query SQL, table SQL and reports, so the Rust port answers the same.

    ../folio/.venv/bin/python tools/folio_fixtures.py        (from suite-rs; no Qt needed)
"""
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE.parent / "folio"))

from folio.application.inputs import QueryColumn, QueryDesign  # noqa: E402
from folio.application.workspace import Source, Workspace  # noqa: E402
from folio.demo import build_library  # noqa: E402
from folio.domain.query import QueryError, criterion_sql  # noqa: E402
from folio.domain.schema import Field, FieldType, ForeignKey, SchemaError, Table, create_table_sql  # noqa: E402
from folio.domain.values import InvalidValueError, coerce, detect_currency, guess_type, parse_number  # noqa: E402
from folio.infrastructure.access_files import AccessFilesAdapter  # noqa: E402
from folio.infrastructure.csv_files import CsvFilesAdapter  # noqa: E402
from folio.infrastructure.settings import MemorySettings  # noqa: E402
from folio.infrastructure.sqlite import SqliteDatabase  # noqa: E402

OUT = HERE / "crates" / "folio" / "tests" / "fixtures"
TYPES = list(FieldType)


def val(v):
    return {"r": v} if isinstance(v, float) else v


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    texts = ["", " ", "12", "+7", "1_000", "3.0", "3,5", "1.234,50", "1,234.50", "€ 12,50", "12.50 EUR", "$3", "abc", "yes", "No", "sì", "✓", "2026-10-20",
             "20/10/2026", "5.3.2026", "2026-1-5", "2026-02-30", "2026-10-20 14:30", "2026-10-20T08:05:09", "20.10.2026 7:5", "1e3", "0.12345", "-0", "1.2.3"]
    coerced = []
    for t in texts:
        for ft in TYPES:
            try:
                coerced.append([t, ft.value, val(coerce(t, ft))])
            except InvalidValueError as e:
                coerced.append([t, ft.value, {"err": str(e)}])
    numbers = [[t, parse_number(t) if _ok(t) else None] for t in texts]
    samples = [["1", "2", "30"], ["1", "2.5"], ["007", "8"], ["yes", "no"], ["2026-01-01", "01/02/2026"], ["2026-01-01 10:00"], ["€ 5", "€ 7,50"], ["5 €", "$7"],
               ["12 EUR", "3,5 EUR"], ["a", "b"], ["x" * 201], ["", " "], ["1", "a"], ["1,5", "2,25"], ["£1,234.50"]]
    guessed = [[s, guess_type(s).value, detect_currency(s)] for s in samples]
    crit = []
    for text, ft in [(">= 5 and < 10", FieldType.INTEGER), ('like "A*"', FieldType.TEXT), ('"Rome" or "Milan"', FieldType.TEXT), ("between 1 and 5", FieldType.INTEGER),
                     ("between 2026-01-01 and 2026-02-01 or null", FieldType.DATE), ("in (1, 2, 3)", FieldType.INTEGER), ("not null", FieldType.TEXT),
                     ("not 5", FieldType.INTEGER), ("Ro*", FieldType.TEXT), ("<> 'x'", FieldType.TEXT), ("!= 3", FieldType.NUMBER), ("today", FieldType.DATE),
                     ("> today", FieldType.DATE), ("abc", FieldType.INTEGER), ("in ()", FieldType.INTEGER), ("= O'Brien", FieldType.TEXT), ("12,5", FieldType.CURRENCY),
                     ("yes", FieldType.YES_NO), ("#2026-01-02#", FieldType.DATE), ("a or b and c", FieldType.TEXT), ("(1) or 2", FieldType.INTEGER)]:
        try:
            crit.append([text, ft.value, criterion_sql('"T"."f"', text, ft)])
        except QueryError as e:
            crit.append([text, ft.value, {"err": str(e)}])
    tables = [
        Table("People", (Field("id", FieldType.INTEGER, True, True), Field("name", FieldType.TEXT, required=True, unique=True),
                         Field("born", FieldType.DATE, default="today"), Field("pay", FieldType.CURRENCY, currency="usd", default="1.234,5"),
                         Field("ok", FieldType.YES_NO, default="yes"), Field("note", FieldType.LONG_TEXT, default="it's"))),
        Table("Pairs", (Field("a", FieldType.INTEGER, True), Field("b", FieldType.TEXT, True), Field("when", FieldType.DATETIME, default="now"),
                        Field("x", FieldType.NUMBER, default="2.50")), (ForeignKey("a", "People", "id", "CASCADE"), ForeignKey("b", "People", "name", "weird"))),
        Table("", (Field("x"),)), Table("_folio_x", (Field("x"),)), Table("T", ()), Table("T", (Field("a"), Field("A"))),
        Table("T", (Field("a", FieldType.TEXT, True, True),)), Table("T", (Field("a", FieldType.INTEGER, autonumber=True),)),
        Table("T", (Field("a", FieldType.INTEGER, default="x"),)),
    ]
    made = []
    for t in tables:
        try:
            made.append(create_table_sql(t))
        except SchemaError as e:
            made.append({"err": str(e)})
    db_path = OUT / "python.db"
    if db_path.exists():
        db_path.unlink()
    ws = Workspace(SqliteDatabase(), CsvFilesAdapter(), AccessFilesAdapter(), MemorySettings())
    ws.create(str(db_path))
    build_library(ws)
    store = {
        "tables": [[t.name, t.row_count, t.locked, [[f.name, f.type.value, f.primary_key, f.autonumber, f.required, f.unique, f.default, f.ref_table, f.ref_field,
                                                     f.on_delete, f.currency] for f in t.fields]] for t in ws.tables()],
        "relationships": [[r.child, r.child_field, r.parent, r.parent_field, r.on_delete] for r in ws.relationships()],
        "queries": {n: ws.query(n).sql for n in ws.queries()},
        "forms": ws.forms(), "reports": ws.reports(),
    }
    pages = {}
    for src in (Source("table", "Books"), Source("query", "Books since 1970"), Source("query", "Pages per author"), Source("table", "Loans")):
        p = ws.page(src)
        pages[f"{src.kind}:{src.name}"] = {"columns": [[c.name, c.type.value if c.type else None, c.ref_table, c.editable, c.required, c.currency] for c in p.columns],
                                           "rows": [[r.key, [val(v) for v in r.values]] for r in p.rows], "total": p.total}
    from folio.application.ports import RowQuery
    p = ws.page(Source("table", "Books"), RowQuery("the", (("year", "<>", 1961),), "pages", True))
    pages["search"] = {"rows": [[r.key, [val(v) for v in r.values]] for r in p.rows], "total": p.total}
    reports = {}
    for n in ws.reports():
        r = ws.build_report(ws.report(n))
        reports[n] = {"columns": list(r.columns), "group_by": r.group_by, "groups": [[val(g.key), [[val(v) for v in row] for row in g.rows], [val(v) for v in g.sums]] for g in r.groups],
                      "totals": [val(v) for v in r.totals], "row_count": r.row_count}
    design = QueryDesign(("Books", "Authors", "Loans"), ws.suggest_joins(["Books", "Authors", "Loans"]),
                         (QueryColumn("Books", "title", alias="Title"), QueryColumn("Authors", "country", criteria="Italy", or_criteria="Poland"),
                          QueryColumn("Loans", "lent", show=False, total="count", criteria="> 0"), QueryColumn("Books", "price", total="avg", sort="desc")), True)
    sql = {"multi": ws.build_sql(design), "objects": {k: ws._db.load_object(k, n) for k, n in (("query", "Pages per author"), ("form", "Book"), ("report", "Loans"))}}
    raw = {r[0]: r[1] for r in ws._db.db.execute("SELECT name, sql FROM sqlite_master WHERE type='table'")}
    object_rows = [list(r) for r in ws._db.db.execute("SELECT kind, name, data FROM _folio_objects ORDER BY kind, name")]
    data_rows = {t: [list(r) for r in ws._db.db.execute(f'SELECT * FROM "{t}" ORDER BY rowid')] for t in ("Authors", "Books", "Members", "Loans")}
    ws.close()
    data = {"coerce": coerced, "numbers": numbers, "guess": guessed, "criteria": crit, "create": made, "store": store, "pages": pages, "reports": reports, "sql": sql,
            "master": raw, "objects": object_rows, "data": {k: [[val(v) for v in r] for r in rows] for k, rows in data_rows.items()}}
    (OUT / "python.json").write_text(json.dumps(data, ensure_ascii=False, indent=1), encoding="utf-8")
    print("ok")


def _ok(t):
    try:
        parse_number(t)
        return True
    except ValueError:
        return False


if __name__ == "__main__":
    main()
