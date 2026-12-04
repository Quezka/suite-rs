//! forms + reports: saved rows laid out for reading + printing (= python `domain/objects.py`)

use serde_json::{json, Value};

use super::value::{same_key, sort_cmp, Val};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct FormField {
    pub name: String,
    pub label: String,
    pub read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct FormDef {
    pub source: String,
    /// "table" | "query"
    pub source_kind: String,
    pub title: String,
    pub fields: Vec<FormField>,
    pub columns: i64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ReportDef {
    pub source: String,
    pub source_kind: String,
    pub title: String,
    pub columns: Vec<String>,
    pub group_by: String,
    pub sort_by: String,
    pub descending: bool,
    pub sum_columns: Vec<String>,
    pub landscape: bool,
}

fn st(v: &Value, k: &str, d: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or(d).to_string()
}

fn strs(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

pub fn form_to_json(f: &FormDef) -> Value {
    json!({"source": f.source, "source_kind": f.source_kind, "title": f.title, "columns": f.columns,
           "fields": f.fields.iter().map(|x| json!({"name": x.name, "label": x.label, "read_only": x.read_only})).collect::<Vec<_>>()})
}

pub fn form_from_json(v: &Value) -> FormDef {
    FormDef { source: st(v, "source", ""), source_kind: st(v, "source_kind", "table"), title: st(v, "title", ""),
              fields: v.get("fields").and_then(|x| x.as_array()).map(|a| a.iter().map(|x| FormField { name: st(x, "name", ""), label: st(x, "label", ""),
                                                                                                     read_only: x.get("read_only").and_then(|b| b.as_bool()).unwrap_or(false) }).collect()).unwrap_or_default(),
              columns: v.get("columns").and_then(|x| x.as_i64()).unwrap_or(1) }
}

pub fn report_to_json(r: &ReportDef) -> Value {
    json!({"source": r.source, "source_kind": r.source_kind, "title": r.title, "columns": r.columns, "group_by": r.group_by, "sort_by": r.sort_by,
           "descending": r.descending, "sum_columns": r.sum_columns, "landscape": r.landscape})
}

pub fn report_from_json(v: &Value) -> ReportDef {
    let b = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    ReportDef { source: st(v, "source", ""), source_kind: st(v, "source_kind", "table"), title: st(v, "title", ""), columns: strs(v, "columns"),
                group_by: st(v, "group_by", ""), sort_by: st(v, "sort_by", ""), descending: b("descending"), sum_columns: strs(v, "sum_columns"), landscape: b("landscape") }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportGroup {
    pub key: Val,
    pub rows: Vec<Vec<Val>>,
    pub sums: Vec<Val>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportData {
    pub columns: Vec<String>,
    pub group_by: String,
    pub groups: Vec<ReportGroup>,
    pub totals: Vec<Val>,
    pub row_count: usize,
}

/// python sum(): ints stay int, any float -> float
fn sums(columns: &[String], sum_columns: &[String], rows: &[Vec<Val>]) -> Vec<Val> {
    columns.iter().enumerate().map(|(i, name)| {
        if !sum_columns.contains(name) {
            return Val::Null;
        }
        let nums: Vec<&Val> = rows.iter().map(|r| &r[i]).filter(|v| v.is_number()).collect();
        if nums.iter().all(|v| matches!(v, Val::Int(_))) {
            Val::Int(nums.iter().map(|v| if let Val::Int(x) = v { *x } else { 0 }).sum())
        } else {
            Val::Real(nums.iter().filter_map(|v| v.as_f64()).sum())
        }
    }).collect()
}

/// group, sort, total rows as report asks
pub fn build_report(def: &ReportDef, names: &[String], rows: &[Vec<Val>]) -> ReportData {
    let src: Vec<String> = if def.columns.is_empty() { names.to_vec() } else { def.columns.clone() };
    let columns: Vec<String> = src.into_iter().filter(|c| names.contains(c)).collect();
    let idx = |n: &str| names.iter().position(|x| x == n).unwrap();
    let picked: Vec<Vec<Val>> = rows.iter().map(|r| columns.iter().map(|c| r[idx(c)].clone()).collect()).collect();
    let group_col = if names.contains(&def.group_by) { def.group_by.clone() } else { String::new() };
    let gv: Vec<Val> = rows.iter().map(|r| if group_col.is_empty() { Val::Null } else { r[idx(&group_col)].clone() }).collect();
    let sort_col = if names.contains(&def.sort_by) { def.sort_by.clone() } else { String::new() };
    let sv: Vec<Val> = rows.iter().map(|r| if sort_col.is_empty() { Val::Null } else { r[idx(&sort_col)].clone() }).collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    // python sorted(reverse=True) keeps equal items in original order
    if def.descending {
        order.sort_by(|a, b| sort_cmp(&sv[*b], &sv[*a]));
    } else {
        order.sort_by(|a, b| sort_cmp(&sv[*a], &sv[*b]));
    }
    if !group_col.is_empty() {
        order.sort_by(|a, b| sort_cmp(&gv[*a], &gv[*b]));
    }
    let mut groups = Vec::new();
    if !group_col.is_empty() {
        let mut buckets: Vec<(Val, Vec<Vec<Val>>)> = Vec::new();
        for i in order {
            match buckets.iter_mut().find(|(k, _)| same_key(k, &gv[i])) {
                Some((_, m)) => m.push(picked[i].clone()),
                None => buckets.push((gv[i].clone(), vec![picked[i].clone()])),
            }
        }
        for (key, members) in buckets {
            let s = sums(&columns, &def.sum_columns, &members);
            groups.push(ReportGroup { key, rows: members, sums: s });
        }
    } else {
        let members: Vec<Vec<Val>> = order.iter().map(|i| picked[*i].clone()).collect();
        let s = sums(&columns, &def.sum_columns, &members);
        groups.push(ReportGroup { key: Val::Null, rows: members, sums: s });
    }
    let totals = sums(&columns, &def.sum_columns, &picked);
    ReportData { columns, group_by: group_col, groups, totals, row_count: picked.len() }
}
