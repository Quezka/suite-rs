//! access files (.accdb / .mdb) via `FolioAccess.jar` (jackcess) ; java = bundled `jre/` | JAVA_HOME | PATH (= python `access_files.py`)

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::application::errors::*;
use crate::application::ports::{AccessColumn, AccessDatabase, AccessFiles, AccessLink, AccessTable};

pub const JAR: &str = "FolioAccess.jar";
const TIMEOUT: Duration = Duration::from_secs(600);

fn app_dirs() -> Vec<PathBuf> {
    let mut out = vec![];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            out.push(d.to_path_buf());
            if let Some(up) = d.parent() {
                out.push(up.join("share").join("folio"));
            }
        }
    }
    if let Ok(d) = std::env::var("FOLIO_JAVA_DIR") {
        out.insert(0, PathBuf::from(d));
    }
    out
}

pub fn find_jar() -> Option<PathBuf> {
    app_dirs().into_iter().flat_map(|d| [d.join("java").join(JAR), d.join(JAR)]).find(|p| p.is_file())
}

pub fn find_java() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    for d in app_dirs() {
        let b = d.join("jre").join("bin").join(exe);
        if b.is_file() {
            return Some(b);
        }
    }
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        let p = PathBuf::from(home).join("bin").join(exe);
        if p.is_file() {
            return Some(p);
        }
    }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|p| p.join(exe)).find(|p| p.is_file()))
}

#[derive(Default)]
pub struct AccessAdapter {
    pub java: Option<PathBuf>,
    pub jar: Option<PathBuf>,
}

impl AccessAdapter {
    pub fn command(&self, args: &[&str]) -> AppResult<Command> {
        let jar = self.jar.clone().or_else(find_jar).ok_or_else(|| file_format("Folio's Access helper is missing from this installation."))?;
        let java = self.java.clone().or_else(find_java)
            .ok_or_else(|| file_format("Access files need Java. Install a Java runtime (for example the default-jre-headless package) and try again."))?;
        let mut c = Command::new(java);
        c.args(["-Xmx1g", "-Dfile.encoding=UTF-8", "-jar"]).arg(jar).args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        Ok(c)
    }

    fn run(&self, args: &[&str]) -> AppResult<(bool, Vec<u8>)> {
        let mut child = self.command(args)?.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
            .map_err(|_| file_format("Folio couldn't start Java to work with Access files."))?;
        let mut out = child.stdout.take().unwrap();
        let reader = std::thread::spawn(move || {
            let mut buf = vec![];
            let _ = out.read_to_end(&mut buf);
            buf
        });
        let started = Instant::now();
        loop {
            if let Some(status) = child.try_wait().ok().flatten() {
                return Ok((status.success(), reader.join().unwrap_or_default()));
            }
            if started.elapsed() > TIMEOUT {
                let _ = child.kill();
                return Err(file_access("Reading or writing the Access file took too long."));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

const UNREADABLE: &str = "Folio couldn't read that Access file (it may be encrypted or from a newer version of Access).";

pub fn tables_from(data: &Value) -> Option<AccessDatabase> {
    let s = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    let b = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    let tables = data.get("tables")?.as_array()?.iter().map(|t| Some(AccessTable {
        name: s(t, "name")?,
        columns: t.get("columns")?.as_array()?.iter().map(|c| Some(AccessColumn { name: s(c, "name")?, kind: s(c, "type")?, key: b(c, "key"), unique: b(c, "unique"),
                                                                                  required: b(c, "required"), currency: s(c, "currency").unwrap_or_default() })).collect::<Option<_>>()?,
        rows: t.get("rows")?.as_array()?.iter().map(|r| r.as_array().cloned()).collect::<Option<_>>()?,
        skipped: t.get("skipped").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
    })).collect::<Option<Vec<_>>>()?;
    let links = data.get("relationships")?.as_array()?.iter().map(|r| Some(AccessLink { child: s(r, "child")?, child_field: s(r, "childField")?, parent: s(r, "parent")?,
                                                                                        parent_field: s(r, "parentField")?, cascade: b(r, "cascade"), set_null: b(r, "setNull") }))
        .collect::<Option<Vec<_>>>()?;
    Some(AccessDatabase { tables, links })
}

impl AccessFiles for AccessAdapter {
    fn read(&self, path: &str) -> AppResult<AccessDatabase> {
        if !std::path::Path::new(path).is_file() {
            return Err(file_access("The file couldn't be opened."));
        }
        let (ok, out) = self.run(&["read", path])?;
        if !ok {
            return Err(file_format(UNREADABLE));
        }
        serde_json::from_slice::<Value>(&out).ok().as_ref().and_then(tables_from).ok_or_else(|| file_format(UNREADABLE))
    }

    fn write(&self, path: &str, db: &AccessDatabase) -> AppResult {
        if std::fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false) {
            return Err(file_access("That file already exists."));
        }
        let spec = json!({
            "tables": db.tables.iter().map(|t| json!({"name": t.name,
                "columns": t.columns.iter().map(|c| json!({"name": c.name, "type": c.kind, "key": c.key, "unique": c.unique, "required": c.required, "currency": c.currency})).collect::<Vec<_>>(),
                "rows": t.rows})).collect::<Vec<_>>(),
            "relationships": db.links.iter().map(|k| json!({"child": k.child, "childField": k.child_field, "parent": k.parent, "parentField": k.parent_field,
                                                            "cascade": k.cascade, "setNull": k.set_null})).collect::<Vec<_>>(),
        });
        let tmp = std::env::temp_dir().join(format!("folio-spec-{}-{}.json", std::process::id(), Instant::now().elapsed().as_nanos()));
        std::fs::write(&tmp, spec.to_string()).map_err(|_| file_access("The file couldn't be written."))?;
        let r = self.run(&["write", path, &tmp.display().to_string()]);
        let _ = std::fs::remove_file(&tmp);
        let (ok, _) = r?;
        if !ok {
            let _ = std::fs::remove_file(path);
            return Err(file_format("Folio couldn't create the Access file."));
        }
        Ok(())
    }
}
