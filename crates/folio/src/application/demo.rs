//! small sample database built through the use cases (= python `demo.py`)

use super::errors::AppResult;
use super::records::*;
use super::workspace::Workspace;

fn key() -> FieldDesign {
    FieldDesign { primary_key: true, autonumber: true, ..FieldDesign::new("id", FieldType::Integer) }
}

fn f(name: &str, t: FieldType) -> FieldDesign {
    FieldDesign::new(name, t)
}

fn req(mut d: FieldDesign) -> FieldDesign {
    d.required = true;
    d
}

fn link(mut d: FieldDesign, table: &str) -> FieldDesign {
    d.ref_table = table.into();
    d.ref_field = "id".into();
    d
}

fn def(mut d: FieldDesign, v: &str) -> FieldDesign {
    d.default = v.into();
    d
}

fn row(pairs: &[(&str, String)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

pub fn build_library(ws: &mut Workspace) -> AppResult {
    use FieldType::*;
    ws.save_table(None, &TableDesign { name: "Authors".into(), fields: vec![key(), req(f("name", Text)), f("country", Text)] })?;
    ws.save_table(None, &TableDesign { name: "Books".into(), fields: vec![key(), req(f("title", Text)), link(f("author", Integer), "Authors"), f("year", Integer),
        f("pages", Integer), FieldDesign { currency: "EUR".into(), ..f("price", Currency) }, def(f("available", YesNo), "yes")] })?;
    ws.save_table(None, &TableDesign { name: "Members".into(), fields: vec![key(), req(f("name", Text)), def(f("joined", Date), "today")] })?;
    ws.save_table(None, &TableDesign { name: "Loans".into(), fields: vec![key(), req(link(f("book", Integer), "Books")), req(link(f("member", Integer), "Members")),
        def(f("lent", Date), "today"), f("returned", Date)] })?;
    let mut authors = vec![];
    for (name, country) in [("Italo Calvino", "Italy"), ("Elena Ferrante", "Italy"), ("Ursula K. Le Guin", "USA"), ("Stanisław Lem", "Poland"), ("Umberto Eco", "Italy")] {
        authors.push((name, ws.insert_row("Authors", &row(&[("name", name.into()), ("country", country.into())]))?));
    }
    let id_of = |n: &str| authors.iter().find(|(a, _)| *a == n).unwrap().1;
    let mut books = vec![];
    for (title, author, year, pages, price) in [("Invisible Cities", "Italo Calvino", 1972, 165, "12,50"), ("If on a winter's night a traveller", "Italo Calvino", 1979, 260, "14,00"),
                                                ("My Brilliant Friend", "Elena Ferrante", 2011, 331, "16,90"), ("The Dispossessed", "Ursula K. Le Guin", 1974, 387, "18,00"),
                                                ("A Wizard of Earthsea", "Ursula K. Le Guin", 1968, 183, "11,90"), ("Solaris", "Stanisław Lem", 1961, 204, "13,50"),
                                                ("The Name of the Rose", "Umberto Eco", 1980, 502, "22,00")] {
        books.push((title, ws.insert_row("Books", &row(&[("title", title.into()), ("author", id_of(author).to_string()), ("year", year.to_string()), ("pages", pages.to_string()),
                                                          ("price", price.into())]))?));
    }
    let mut members = vec![];
    for (n, d) in [("Giulia Rossi", "2026-01-12"), ("Marco Bianchi", "2026-03-02"), ("Anna Verdi", "2026-05-20")] {
        members.push(ws.insert_row("Members", &row(&[("name", n.into()), ("joined", d.into())]))?);
    }
    let book = |t: &str| books.iter().find(|(b, _)| *b == t).unwrap().1;
    for (b, m, lent, back) in [("Solaris", 0, "2026-09-01", "2026-09-15"), ("Invisible Cities", 1, "2026-09-10", ""), ("The Dispossessed", 0, "2026-10-02", ""),
                               ("My Brilliant Friend", 2, "2026-10-05", "2026-10-12")] {
        ws.insert_row("Loans", &row(&[("book", book(b).to_string()), ("member", members[m].to_string()), ("lent", lent.into()), ("returned", back.into())]))?;
    }
    let pair = vec!["Authors".to_string(), "Books".to_string()];
    let joins = ws.suggest_joins(&pair, &[])?;
    let col = |t: &str, f: &str| QueryColumn::new(t, f);
    let d = QueryDesign { tables: pair.clone(), joins: joins.clone(), columns: vec![QueryColumn { sort: "asc".into(), ..col("Authors", "name") }, col("Books", "title"),
                          QueryColumn { criteria: ">= 1970".into(), ..col("Books", "year") }], distinct: false };
    let sql = ws.build_sql(&d)?;
    ws.save_query("Books since 1970", None, &sql, Some(&d))?;
    let totals = QueryDesign { tables: pair, joins, columns: vec![col("Authors", "name"), QueryColumn { total: "sum".into(), sort: "desc".into(), ..col("Books", "pages") }],
                               distinct: false };
    let sql = ws.build_sql(&totals)?;
    ws.save_query("Pages per author", None, &sql, Some(&totals))?;
    let form = ws.default_form(&Source::table("Books"))?;
    ws.save_form("Book", None, &form)?;
    let form = ws.default_form(&Source::table("Members"))?;
    ws.save_form("Member", None, &form)?;
    ws.save_report("Books by author", None, &ReportDef { source: "Books".into(), source_kind: "table".into(), title: "Books by author".into(),
        columns: vec!["title".into(), "year".into(), "pages".into()], group_by: "author".into(), sort_by: "year".into(), sum_columns: vec!["pages".into()], ..Default::default() })?;
    ws.save_report("Loans", None, &ReportDef { source: "Loans".into(), source_kind: "table".into(), title: "Loans".into(),
        columns: vec!["book".into(), "member".into(), "lent".into(), "returned".into()], sort_by: "lent".into(), descending: true, landscape: true, ..Default::default() })?;
    Ok(())
}
