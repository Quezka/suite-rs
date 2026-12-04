//! visual queries: fields + criteria -> sql (= python `domain/query.py`)

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use super::schema::{literal, quote, FieldType, Table};
use super::values::coerce;

pub const TOTALS: [&str; 7] = ["", "group", "sum", "avg", "min", "max", "count"];
pub const SORTS: [&str; 3] = ["", "asc", "desc"];

#[derive(Clone, Debug, PartialEq)]
pub struct QueryError(pub String);

fn qe(s: &str) -> QueryError {
    QueryError(s.into())
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Join {
    pub left_table: String,
    pub left_field: String,
    pub right_table: String,
    pub right_field: String,
    /// "inner" | "left"
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueryColumn {
    pub table: String,
    pub field: String,
    pub show: bool,
    pub sort: String,
    pub total: String,
    pub criteria: String,
    pub or_criteria: String,
    pub alias: String,
}

impl QueryColumn {
    pub fn new(table: &str, field: &str) -> Self {
        QueryColumn { table: table.into(), field: field.into(), show: true, sort: String::new(), total: String::new(), criteria: String::new(),
                      or_criteria: String::new(), alias: String::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct QueryDesign {
    pub tables: Vec<String>,
    pub joins: Vec<Join>,
    pub columns: Vec<QueryColumn>,
    pub distinct: bool,
}

const BAD: &str = "A criterion isn't written correctly.";
const OPERATORS: [&str; 7] = ["<>", "!=", ">=", "<=", "=", ">", "<"];

/// split on keyword outside quotes + parentheses
fn split_top(text: &str, word: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let pattern = Regex::new(&format!(r"(?i)^\s{word}\s")).unwrap();
    let (mut parts, mut depth, mut q, mut start, mut i) = (Vec::new(), 0i32, None::<char>, 0usize, 0usize);
    while i < chars.len() {
        let c = chars[i];
        if let Some(qc) = q {
            if c == qc {
                q = None;
            }
        } else if "\"'#".contains(c) {
            q = Some(c);
        } else if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
        } else if depth == 0 && c.is_whitespace() {
            let rest: String = chars[i..].iter().collect();
            if let Some(m) = pattern.find(&rest) {
                parts.push(chars[start..i].iter().collect());
                let end = i + rest[..m.end()].chars().count();
                start = end;
                i = end - 1;
            }
        }
        i += 1;
    }
    parts.push(chars[start..].iter().collect());
    parts
}

fn value(text: &str, ftype: FieldType) -> Result<String, QueryError> {
    let mut t = text.trim().to_string();
    if t.is_empty() {
        return Err(qe(BAD));
    }
    let cs: Vec<char> = t.chars().collect();
    if cs.len() >= 2 && cs[0] == cs[cs.len() - 1] && "\"'#".contains(cs[0]) {
        t = cs[1..cs.len() - 1].iter().collect();
    } else if ftype == FieldType::Date && ["today", "date()"].contains(&t.to_lowercase().as_str()) {
        return Ok("date('now','localtime')".into());
    } else if ftype == FieldType::DateTime && ["now", "today"].contains(&t.to_lowercase().as_str()) {
        return Ok("datetime('now','localtime')".into());
    }
    coerce(&t, ftype).map(|v| literal(&v)).map_err(|_| qe("A criterion has a value that doesn't fit the field's type."))
}

fn like_pattern(text: &str) -> String {
    let mut t = text.trim().to_string();
    let cs: Vec<char> = t.chars().collect();
    if cs.len() >= 2 && cs[0] == cs[cs.len() - 1] && "\"'".contains(cs[0]) {
        t = cs[1..cs.len() - 1].iter().collect();
    }
    literal(&super::value::Val::Text(t.replace('%', "\\%").replace('_', "\\_").replace('*', "%").replace('?', "_")))
}

static BETWEEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)^between\s+(.+?)\s+and\s+(.+)$").unwrap());
static IN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)^in\s*\((.*)\)$").unwrap());
static LIKE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)^like\s+(.+)").unwrap());
static WILD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[*?]").unwrap());
static SHIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(between\s+.+?)\s+and\s+").unwrap());

fn split_commas(text: &str) -> Vec<String> {
    let (mut items, mut cur, mut q) = (Vec::new(), String::new(), None::<char>);
    for c in text.chars() {
        if let Some(qc) = q {
            cur.push(c);
            if c == qc {
                q = None;
            }
        } else if c == '"' || c == '\'' {
            q = Some(c);
            cur.push(c);
        } else if c == ',' {
            items.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    if !cur.trim().is_empty() {
        items.push(cur.trim().to_string());
    }
    items
}

fn simple(expr: &str, text: &str, ftype: FieldType) -> Result<String, QueryError> {
    let t = text.trim();
    let low = t.to_lowercase();
    if low.starts_with("not ") {
        return Ok(format!("NOT ({})", simple(expr, &t[4..], ftype)?));
    }
    if ["null", "is null", "empty"].contains(&low.as_str()) {
        return Ok(format!("{expr} IS NULL"));
    }
    if ["not null", "is not null"].contains(&low.as_str()) {
        return Ok(format!("{expr} IS NOT NULL"));
    }
    if let Some(c) = BETWEEN.captures(t) {
        return Ok(format!("{expr} BETWEEN {} AND {}", value(&c[1], ftype)?, value(&c[2], ftype)?));
    }
    if let Some(c) = IN.captures(t) {
        let items = split_commas(&c[1]);
        if items.is_empty() {
            return Err(qe(BAD));
        }
        let vals: Result<Vec<String>, QueryError> = items.iter().map(|i| value(i, ftype)).collect();
        return Ok(format!("{expr} IN ({})", vals?.join(", ")));
    }
    if let Some(c) = LIKE.captures(t) {
        return Ok(format!("{expr} LIKE {} ESCAPE '\\'", like_pattern(&c[1])));
    }
    for op in OPERATORS {
        if let Some(rest) = t.strip_prefix(op) {
            let sql_op = if op == "!=" { "<>" } else { op };
            let suffix = if ftype.is_text() && (sql_op == "=" || sql_op == "<>") { " COLLATE NOCASE" } else { "" };
            return Ok(format!("{expr} {sql_op} {}{suffix}", value(rest, ftype)?));
        }
    }
    if ftype.is_text() && WILD.is_match(t) {
        return Ok(format!("{expr} LIKE {} ESCAPE '\\'", like_pattern(t)));
    }
    let suffix = if ftype.is_text() { " COLLATE NOCASE" } else { "" };
    Ok(format!("{expr} = {}{suffix}", value(t, ftype)?))
}

/// sql for one criteria cell: `>= 5 and < 10`, `like "A*"`, `"Rome" or "Milan"`
pub fn criterion_sql(expr: &str, text: &str, ftype: FieldType) -> Result<String, QueryError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let shielded = SHIELD.replace_all(text, |c: &regex::Captures| format!("{} \u{0} ", &c[1])).into_owned();
    let mut ors = Vec::new();
    for part in split_top(&shielded, "or") {
        let ands: Result<Vec<String>, QueryError> = split_top(&part, "and").iter().map(|a| simple(expr, &a.replace('\u{0}', "and"), ftype)).collect();
        let ands = ands?;
        ors.push(if ands.len() == 1 { ands[0].clone() } else { format!("({})", ands.join(" AND ")) });
    }
    Ok(if ors.len() == 1 { ors.remove(0) } else { format!("({})", ors.join(" OR ")) })
}

/// joins following relationships between chosen tables
pub fn auto_joins(tables: &[String], schema: &[Table], existing: &[Join]) -> Vec<Join> {
    let mut joins = existing.to_vec();
    let mut have: Vec<(String, String, String, String)> = joins.iter().map(|j| (j.left_table.clone(), j.left_field.clone(), j.right_table.clone(), j.right_field.clone())).collect();
    for name in tables {
        let Some(t) = schema.iter().find(|t| &t.name == name) else { continue };
        for k in &t.foreign_keys {
            if tables.contains(&k.ref_table) {
                let sig = (name.clone(), k.field.clone(), k.ref_table.clone(), k.ref_field.clone());
                if !have.contains(&sig) {
                    joins.push(Join { left_table: sig.0.clone(), left_field: sig.1.clone(), right_table: sig.2.clone(), right_field: sig.3.clone(), kind: "inner".into() });
                    have.push(sig);
                }
            }
        }
    }
    joins
}

fn column_expr(c: &QueryColumn) -> String {
    format!("{}.{}", quote(&c.table), quote(&c.field))
}

fn aggregate(c: &QueryColumn) -> String {
    let b = column_expr(c);
    match c.total.as_str() {
        "sum" => format!("SUM({b})"),
        "avg" => format!("AVG({b})"),
        "min" => format!("MIN({b})"),
        "max" => format!("MAX({b})"),
        "count" => format!("COUNT({b})"),
        _ => b,
    }
}

fn default_alias(c: &QueryColumn) -> String {
    let n = match c.total.as_str() {
        "sum" => "Sum of",
        "avg" => "Average of",
        "min" => "Min of",
        "max" => "Max of",
        "count" => "Count of",
        _ => return c.field.clone(),
    };
    format!("{n} {}", c.field)
}

pub fn to_sql(d: &QueryDesign, schema: &[Table]) -> Result<String, QueryError> {
    if d.tables.is_empty() {
        return Err(qe("Add a table to the query."));
    }
    if d.columns.is_empty() {
        return Err(qe("Add at least one field to the query."));
    }
    let by = |n: &str| schema.iter().find(|t| t.name == n);
    for c in &d.columns {
        if !d.tables.contains(&c.table) {
            return Err(qe("A field belongs to a table that isn't in the query."));
        }
        if by(&c.table).and_then(|t| t.field(&c.field)).is_none() {
            return Err(qe("A field in the query no longer exists."));
        }
        if !TOTALS.contains(&c.total.as_str()) || !SORTS.contains(&c.sort.as_str()) {
            return Err(qe("The query has an option Folio doesn't know."));
        }
    }
    let aggregated = d.columns.iter().any(|c| c.total != "" && c.total != "group");
    let (mut select, mut group_by, mut where_and, mut where_or, mut having, mut order) = (vec![], Vec::<String>::new(), vec![], vec![], vec![], vec![]);
    for c in &d.columns {
        let ftype = by(&c.table).unwrap().field(&c.field).unwrap().ftype;
        let is_total = c.total != "" && c.total != "group";
        let expr = if is_total { aggregate(c) } else { column_expr(c) };
        if c.show {
            let alias = if !c.alias.is_empty() { c.alias.clone() } else if is_total { default_alias(c) } else { String::new() };
            select.push(if alias.is_empty() { expr.clone() } else { format!("{expr} AS {}", quote(&alias)) });
        }
        if aggregated && !is_total && (c.show || !c.criteria.is_empty() || !c.or_criteria.is_empty()) {
            group_by.push(column_expr(c));
        }
        let ct = if c.total == "count" { FieldType::Integer } else { ftype };
        let cond = criterion_sql(&expr, &c.criteria, ct)?;
        let alt = criterion_sql(&expr, &c.or_criteria, ct)?;
        if !cond.is_empty() {
            if is_total { having.push(cond) } else { where_and.push(cond) }
        }
        if !alt.is_empty() {
            if is_total { having.push(alt) } else { where_or.push(alt) }
        }
        if !c.sort.is_empty() {
            order.push(format!("{expr} {}", c.sort.to_uppercase()));
        }
    }
    if select.is_empty() {
        return Err(qe("Show at least one field."));
    }
    let mut parts = vec![format!("SELECT {}{}", if d.distinct { "DISTINCT " } else { "" }, select.join(", "))];
    let first = &d.tables[0];
    parts.push(format!("FROM {}", quote(first)));
    let mut joined = vec![first.clone()];
    for name in &d.tables[1..] {
        let j = d.joins.iter().find(|j| (joined.contains(&j.left_table) && &j.right_table == name) || (joined.contains(&j.right_table) && &j.left_table == name));
        match j {
            None => parts.push(format!("CROSS JOIN {}", quote(name))),
            Some(j) => parts.push(format!("{} {} ON {}.{} = {}.{}", if j.kind == "left" { "LEFT JOIN" } else { "INNER JOIN" }, quote(name), quote(&j.left_table),
                                          quote(&j.left_field), quote(&j.right_table), quote(&j.right_field))),
        }
        joined.push(name.clone());
    }
    if !where_and.is_empty() || !where_or.is_empty() {
        let mut conds = vec![];
        if !where_and.is_empty() {
            conds.push(where_and.join(" AND "));
        }
        if !where_or.is_empty() {
            conds.push(where_or.join(" AND "));
        }
        parts.push(format!("WHERE {}", if conds.len() == 1 { conds[0].clone() } else { conds.iter().map(|c| format!("({c})")).collect::<Vec<_>>().join(" OR ") }));
    }
    if !group_by.is_empty() {
        let mut uniq: Vec<String> = vec![];
        for g in group_by {
            if !uniq.contains(&g) {
                uniq.push(g);
            }
        }
        parts.push(format!("GROUP BY {}", uniq.join(", ")));
    }
    if !having.is_empty() {
        parts.push(format!("HAVING {}", having.join(" AND ")));
    }
    if !order.is_empty() {
        parts.push(format!("ORDER BY {}", order.join(", ")));
    }
    Ok(parts.join("\n"))
}

pub fn design_to_json(d: &QueryDesign) -> Value {
    json!({"tables": d.tables, "distinct": d.distinct,
           "joins": d.joins.iter().map(|j| json!({"left_table": j.left_table, "left_field": j.left_field, "right_table": j.right_table, "right_field": j.right_field, "kind": j.kind})).collect::<Vec<_>>(),
           "columns": d.columns.iter().map(|c| json!({"table": c.table, "field": c.field, "show": c.show, "sort": c.sort, "total": c.total, "criteria": c.criteria,
                                                      "or_criteria": c.or_criteria, "alias": c.alias})).collect::<Vec<_>>()})
}

fn s(v: &Value, k: &str, d: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or(d).to_string()
}

pub fn design_from_json(v: &Value) -> QueryDesign {
    let arr = |k: &str| v.get(k).and_then(|x| x.as_array()).cloned().unwrap_or_default();
    QueryDesign {
        tables: arr("tables").iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        joins: arr("joins").iter().map(|j| Join { left_table: s(j, "left_table", ""), left_field: s(j, "left_field", ""), right_table: s(j, "right_table", ""),
                                                  right_field: s(j, "right_field", ""), kind: s(j, "kind", "inner") }).collect(),
        columns: arr("columns").iter().map(|c| QueryColumn { table: s(c, "table", ""), field: s(c, "field", ""), show: c.get("show").and_then(|x| x.as_bool()).unwrap_or(true),
                                                             sort: s(c, "sort", ""), total: s(c, "total", ""), criteria: s(c, "criteria", ""),
                                                             or_criteria: s(c, "or_criteria", ""), alias: s(c, "alias", "") }).collect(),
        distinct: v.get("distinct").and_then(|x| x.as_bool()).unwrap_or(false),
    }
}
