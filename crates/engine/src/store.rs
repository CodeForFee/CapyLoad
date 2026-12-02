//! Download list and settings in SQLite.
use crate::queue::{Item, Settings};
use crate::{Error, platform};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::sync::Mutex;

pub struct Store(Mutex<Connection>);

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Other(format!("database: {e}"))
    }
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, Error> {
        let c = Connection::open(path)?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS items(id INTEGER PRIMARY KEY, json TEXT NOT NULL, secret BLOB);
             CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL);",
        )?;
        Ok(Store(Mutex::new(c)))
    }

    /// Request headers (cookies, authorization) are encrypted and dropped once the download is done.
    pub fn save(&self, i: &Item) -> Result<(), Error> {
        let json = serde_json::to_string(i).map_err(|e| Error::Other(e.to_string()))?;
        let secret = if i.headers.is_empty() || i.status.is_done() {
            None
        } else {
            platform::protect(&serde_json::to_vec(&i.headers).unwrap_or_default())
        };
        self.0.lock().unwrap().execute(
            "INSERT INTO items(id,json,secret) VALUES(?1,?2,?3)
             ON CONFLICT(id) DO UPDATE SET json=excluded.json, secret=excluded.secret",
            params![i.id, json, secret],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> Result<(), Error> {
        self.0.lock().unwrap().execute("DELETE FROM items WHERE id=?1", [id])?;
        Ok(())
    }

    /// Unreadable rows are skipped: one bad record must not lock the user out of the whole list.
    pub fn items(&self) -> Result<Vec<Item>, Error> {
        let c = self.0.lock().unwrap();
        let mut q = c.prepare("SELECT json, secret FROM items ORDER BY id")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?)))?;
        Ok(rows
            .filter_map(|r| {
                let (json, secret) = r.ok()?;
                let mut i: Item = serde_json::from_str(&json).ok()?;
                if let Some(h) = secret.and_then(|s| platform::unprotect(&s)) {
                    i.headers = serde_json::from_slice(&h).unwrap_or_default();
                }
                Some(i)
            })
            .collect())
    }

    pub fn settings(&self) -> Result<Settings, Error> {
        let c = self.0.lock().unwrap();
        let j: Option<String> = c.query_row("SELECT json FROM settings", [], |r| r.get(0)).optional()?;
        Ok(j.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default())
    }

    pub fn save_settings(&self, s: &Settings) -> Result<(), Error> {
        let json = serde_json::to_string(s).map_err(|e| Error::Other(e.to_string()))?;
        self.0.lock().unwrap().execute(
            "INSERT INTO settings(id,json) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET json=excluded.json",
            [json],
        )?;
        Ok(())
    }
}
