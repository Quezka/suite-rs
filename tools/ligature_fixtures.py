"""Writes crates/ligature/tests/fixtures/* from the Python Ligature (../ligature): answers the Rust port must give too.

    ../ligature/.venv/bin/python tools/ligature_fixtures.py        (from suite-rs; no Qt needed)
"""
import itertools
import json
import sys
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(HERE.parent / "ligature"))

from ligature import demo  # noqa: E402
from ligature.application.editor import Editor  # noqa: E402
from ligature.application.inputs import (  # noqa: E402
    AttributeInput as A, EntityInput, GeneralisationInput, ParticipantInput as P, RelationshipInput,
)
from ligature.application.ports import FileFormat  # noqa: E402
from ligature.application.types import DiagramKind, Mapping, Notation  # noqa: E402
from ligature.domain import Dialect, to_sql, to_tables  # noqa: E402
from ligature.infrastructure.files import JsonDiagramFiles, png_with_source, svg_with_source  # noqa: E402

OUT = HERE / "crates" / "ligature" / "tests" / "fixtures"


def editor() -> Editor:
    counter = itertools.count(1)
    return Editor(JsonDiagramFiles(), new_id=lambda: f"id{next(counter)}")


def tricky(e: Editor):
    """Rules the demos don't reach: weak entities, recursion, 1:1, n-ary, reserved words, every mapping."""
    e.new(DiagramKind.ER, "Casi difficili")
    order = e.add_entity(0, 0, "Order")
    line = e.add_entity(200, 0, "Riga ordine")
    person = e.add_entity(0, 200, "Persona")
    passport = e.add_entity(200, 200, "Passaporto")
    shop = e.add_entity(400, 0, "Negozio")
    item = e.add_entity(400, 200, "Articolo")
    vehicle = e.add_entity(600, 0, "Veicolo")
    car = e.add_entity(600, 200, "Auto")
    bike = e.add_entity(700, 200, "Moto")
    shape = e.add_entity(800, 0, "Forma")
    circle = e.add_entity(800, 200, "Cerchio")
    square = e.add_entity(900, 200, "Quadrato")
    animal = e.add_entity(1000, 0, "Animale")
    dog = e.add_entity(1000, 200, "Cane")
    nokey = e.add_entity(1200, 0, "Senza chiave")
    e.update_entity(order, EntityInput("Order", (A("id", "int", key=True), A("data", "date"), A("select"))))
    e.update_entity(line, EntityInput("Riga ordine", (A("numero", "INT", key=True), A("quantità", "INT")), weak=True))
    e.update_entity(person, EntityInput("Persona", (A("cf", "CHAR(16)", key=True), A("nome"))))
    e.update_entity(passport, EntityInput("Passaporto", (A("numero", "CHAR(9)", key=True), A("scadenza", "DATE", optional=True))))
    e.update_entity(shop, EntityInput("Negozio", (A("codice", "INT", key=True),)))
    e.update_entity(item, EntityInput("Articolo", (A("sku", "CHAR(8)", key=True), A("prezzo", "decimal( 10, 2 )"))))
    e.update_entity(vehicle, EntityInput("Veicolo", (A("targa", "CHAR(7)", key=True), A("anno", "INT"))))
    e.update_entity(car, EntityInput("Auto", (A("porte", "INT"),)))
    e.update_entity(bike, EntityInput("Moto", (A("cilindrata", "INT"), A("anno", "INT"))))
    e.update_entity(shape, EntityInput("Forma", (A("id", "INT", key=True), A("colore"))))
    e.update_entity(circle, EntityInput("Cerchio", (A("raggio", "DOUBLE"),)))
    e.update_entity(square, EntityInput("Quadrato", (A("lato", "DOUBLE"), A("colore"))))
    e.update_entity(animal, EntityInput("Animale", (A("chip", "INT", key=True),)))
    e.update_entity(dog, EntityInput("Cane", (A("razza"),)))
    e.update_entity(nokey, EntityInput("Senza chiave", (A("cosa"),), notes="Una nota\nsu due righe"))
    has = e.add_relationship([order, line], "Contiene")
    e.update_relationship(has, RelationshipInput("Contiene", (P(order, "(1,N)"), P(line, "(1,1)"))))
    owns = e.add_relationship([person, passport], "Possiede")
    e.update_relationship(owns, RelationshipInput("Possiede", (P(person, "(0,1)"), P(passport, "(1,1)")),
                                                  (A("rilasciato", "DATE"),), notes="Uno per persona"))
    boss = e.add_relationship([person, person], "Capo")
    e.update_relationship(boss, RelationshipInput("Capo", (P(person, "(0,1)", "dipendente"), P(person, "(0,N)", "capo"))))
    friends = e.add_relationship([person, person], "Amicizia")
    e.update_relationship(friends, RelationshipInput("Amicizia", (P(person, "(0,N)"), P(person, "(0,N)"))))
    sells = e.add_relationship([shop, item, person], "Vendita")
    e.update_relationship(sells, RelationshipInput("Vendita", (P(shop, "(0,N)"), P(item, "(0,N)"), P(person, "(0,N)")),
                                                   (A("data", "DATE", key=True), A("order", "INT", optional=True))))
    g1 = e.add_generalisation(car, vehicle)
    e.add_generalisation(bike, vehicle)
    e.update_generalisation(g1, GeneralisationInput((car, bike), total=True, exclusive=True, mapping=Mapping.INTO_PARENT))
    g2 = e.add_generalisation(circle, shape)
    e.add_generalisation(square, shape)
    e.update_generalisation(g2, GeneralisationInput((circle, square), total=True, exclusive=False, mapping=Mapping.INTO_CHILDREN))
    g3 = e.add_generalisation(dog, animal)
    e.update_generalisation(g3, GeneralisationInput((dog,), total=False, exclusive=False, mapping=Mapping.INTO_CHILDREN))
    e.set_notes("MySQL 8\nNomi in italiano")
    e.set_notation(Notation.CROWS_FOOT)
    e.settle()


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    cases = {"school": demo.school_er, "university": demo.university_er, "shapes": demo.shapes_uml, "tricky": tricky}
    files = JsonDiagramFiles()
    for name, build in cases.items():
        e = editor()
        build(e)
        (OUT / f"{name}.ligature").write_bytes(e.encode(FileFormat.LIGATURE))
        if e.kind is DiagramKind.ER:
            for dialect in Dialect:
                (OUT / f"{name}.{dialect.value}.sql").write_text(e.schema(dialect).sql, encoding="utf-8")
            schema = to_tables(e._diagram)
            (OUT / f"{name}.tables.json").write_text(json.dumps([
                {"name": t.name, "source": t.source,
                 "columns": [[c.name, c.type, c.primary, c.nullable, c.foreign] for c in t.columns],
                 "foreign_keys": [[list(fk.columns), fk.table, list(fk.references), fk.unique] for fk in t.foreign_keys]}
                for t in schema.tables] + [{"issues": [[i.kind.value, i.subject] for i in schema.issues]}], indent=1, ensure_ascii=False),
                encoding="utf-8")
    # pictures with a diagram inside, made by the python side (a 1x1 png, a tiny svg)
    source = (OUT / "shapes.ligature").read_bytes()
    raw = b"\x00\xff\xff\xff\xff"
    png = (b"\x89PNG\r\n\x1a\n" + _chunk(b"IHDR", (1).to_bytes(4, "big") * 2 + bytes([8, 6, 0, 0, 0]))
           + _chunk(b"IDAT", zlib.compress(raw)) + _chunk(b"IEND", b""))
    (OUT / "shapes.png").write_bytes(png_with_source(png, source))
    svg = b'<?xml version="1.0" encoding="UTF-8"?>\n<svg width="10" height="10" xmlns="http://www.w3.org/2000/svg"><rect/></svg>\n'
    (OUT / "shapes.svg").write_bytes(svg_with_source(svg, source))
    assert files.decode((OUT / "shapes.png").read_bytes()) == files.decode(source)
    print(f"wrote {len(list(OUT.iterdir()))} files to {OUT}")


def _chunk(kind: bytes, body: bytes) -> bytes:
    return len(body).to_bytes(4, "big") + kind + body + (zlib.crc32(kind + body) & 0xFFFFFFFF).to_bytes(4, "big")


if __name__ == "__main__":
    main()
