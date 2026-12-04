//! what use cases need from outside (= python `application/ports.py`)

use serde_json::Value;

use super::errors::AppResult;
use crate::domain::schema::Table;
use crate::domain::value::Val;

pub type Row = Vec<(String, Val)>;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct RowQuery {
    pub search: String,
    /// (column, "=" | "<>" | "null" | "notnull", value)
    pub filters: Vec<(String, String, Val)>,
    pub order_by: String,
    pub descending: bool,
}

/// one database file ; every call saved at once
pub trait DatabaseGateway {
    fn path(&self) -> Option<String>;
    fn create(&mut self, path: &str) -> AppResult;
    fn open(&mut self, path: &str) -> AppResult;
    fn close(&mut self);
    fn read_schema(&self) -> AppResult<Vec<Table>>;
    fn create_table(&mut self, t: &Table) -> AppResult;
    /// keep rows ; map: new column <- old column (none = new)
    fn rebuild_table(&mut self, old_name: &str, t: &Table, column_map: &[(String, Option<String>)]) -> AppResult;
    fn drop_table(&mut self, name: &str) -> AppResult;
    fn count_table(&self, t: &Table, q: &RowQuery) -> AppResult<i64>;
    /// (rowid, values)
    fn fetch_table(&self, t: &Table, q: &RowQuery, offset: i64, limit: i64) -> AppResult<Vec<(i64, Vec<Val>)>>;
    fn get_row(&self, t: &Table, row_id: i64) -> AppResult<Option<Row>>;
    fn insert_row(&mut self, t: &Table, values: &Row, row_id: Option<i64>) -> AppResult<i64>;
    fn update_row(&mut self, t: &Table, row_id: i64, values: &Row) -> AppResult;
    fn delete_rows(&mut self, t: &Table, row_ids: &[i64]) -> AppResult;
    fn bulk_insert(&mut self, t: &Table, columns: &[String], rows: &[Vec<Val>]) -> AppResult<usize>;
    fn lookup(&self, t: &Table, key: &str, label: &str) -> AppResult<Vec<(Val, Val)>>;
    /// column names of a SELECT | err when it can't run
    fn check_select(&self, sql: &str) -> AppResult<Vec<String>>;
    fn count_query(&self, sql: &str, q: &RowQuery) -> AppResult<i64>;
    fn fetch_query(&self, sql: &str, q: &RowQuery, offset: i64, limit: i64) -> AppResult<(Vec<String>, Vec<Vec<Val>>)>;
    fn list_objects(&self, kind: &str) -> AppResult<Vec<String>>;
    fn load_object(&self, kind: &str, name: &str) -> AppResult<Option<Value>>;
    fn save_object(&mut self, kind: &str, name: &str, data: &Value) -> AppResult;
    fn delete_object(&mut self, kind: &str, name: &str) -> AppResult;
    fn rename_object(&mut self, kind: &str, old: &str, new: &str) -> AppResult;
    fn compact(&mut self) -> AppResult;
}

pub trait CsvFiles {
    fn read(&self, path: &str) -> AppResult<Vec<Vec<String>>>;
    fn write(&self, path: &str, header: &[String], rows: &[Vec<Val>]) -> AppResult;
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessColumn {
    pub name: String,
    /// autonumber integer number currency boolean date datetime text longtext
    pub kind: String,
    pub key: bool,
    pub unique: bool,
    pub required: bool,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessTable {
    pub name: String,
    pub columns: Vec<AccessColumn>,
    /// json values: dates as iso text, yes/no as bool
    pub rows: Vec<Vec<Value>>,
    pub skipped: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessLink {
    pub child: String,
    pub child_field: String,
    pub parent: String,
    pub parent_field: String,
    pub cascade: bool,
    pub set_null: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct AccessDatabase {
    pub tables: Vec<AccessTable>,
    pub links: Vec<AccessLink>,
}

pub trait AccessFiles {
    fn read(&self, path: &str) -> AppResult<AccessDatabase>;
    fn write(&self, path: &str, db: &AccessDatabase) -> AppResult;
}

pub trait KeyValueStore {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: Option<&str>);
}
