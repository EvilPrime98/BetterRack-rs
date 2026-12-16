//! A single SQLite connection behind a mutex. SQLite is single-writer, so one connection used from
//! `spawn_blocking` is enough. No WAL: existing databases do not use it.

use crate::Result;
use rusqlite::Connection;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    /// Open, creating the file and its parent folder if needed.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(Self {
            conn: Mutex::new(Connection::open(path)?),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        Ok(Self {
            conn: Mutex::new(Connection::open_in_memory()?),
        })
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Move each `(old, new)` uid's row in `table` to the new uid, all or nothing. A row already at
/// the new uid belonged to an earlier file, so it goes even when there is nothing to replace it.
pub fn rekey_uids(conn: &Connection, table: &str, pairs: &[(String, String)]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for (old, new) in pairs {
        tx.execute(&format!("DELETE FROM {table} WHERE uid = ?1"), [new])?;
        tx.execute(
            &format!("UPDATE {table} SET uid = ?2 WHERE uid = ?1"),
            [old, new],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// `ALTER TABLE .. ADD COLUMN`, ignoring "column already exists".
pub fn add_column_if_missing(conn: &Connection, table: &str, column_def: &str) {
    let _ = conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column_def}"), []);
}
