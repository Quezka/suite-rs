//! first start of the rust phone app: kotlin app's `databases/quire.db` (table `records` = sync records, `Codec.kt`)
//! -> applied into the rust db ; kotlin dirty rows => mark all dirty (re-upload, newest `modified` wins)
//! file renamed `quire.db.imported` after => runs once ; kotlin vault + prefs: todo

use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::sync_store::SyncStore;
use crate::application::ports::SyncRecord;

/// count imported ; 0 + no rename if no kotlin db
pub fn import_phone_records(conn: &Connection, phone_db: &Path) -> rusqlite::Result<usize> {
    if !phone_db.exists() {
        return Ok(0);
    }
    let (records, dirty) = {
        let old = Connection::open_with_flags(phone_db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut stmt = old.prepare("SELECT kind, uid, modified, deleted, dirty, data FROM records")?;
        let rows = stmt.query_map([], |r| {
            let data: Option<String> = r.get(5)?;
            Ok((SyncRecord {
                kind: r.get(0)?,
                uid: r.get(1)?,
                modified: r.get(2)?,
                deleted: r.get::<_, i64>(3)? == 1,
                data: data.and_then(|d| serde_json::from_str(&d).ok()),
            }, r.get::<_, i64>(4)? == 1))
        })?.collect::<Result<Vec<_>, _>>()?;
        let dirty = rows.iter().any(|(_, d)| *d);
        (rows.into_iter().map(|(r, _)| r).collect::<Vec<_>>(), dirty)
    };
    let store = SyncStore::new(conn);
    store.apply(&records)?;
    if dirty {
        store.mark_all_dirty()?;
    }
    let _ = std::fs::rename(phone_db, phone_db.with_extension("db.imported"));
    Ok(records.len())
}
