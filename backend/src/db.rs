use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use rusqlite::Connection;

use crate::error::{AppError, Result};

/// Schema migrations, applied in order. Append to this list; never edit an
/// entry that has shipped. SQLite's `user_version` records how many have run.
const MIGRATIONS: &[&str] = &[
    include_str!("schema.sql"),
    "ALTER TABLE users ADD COLUMN destination_location TEXT NOT NULL DEFAULT ''",
    // These defaults are now remembered by the browser instead.
    "ALTER TABLE users DROP COLUMN source_location;
     ALTER TABLE users DROP COLUMN destination_location;",
    "ALTER TABLE bowls DROP COLUMN material",
    "ALTER TABLE users ADD COLUMN inventory_key TEXT",
    "ALTER TABLE packages ADD COLUMN reference_number TEXT NOT NULL DEFAULT ''",
    // Whoever set the app up becomes its first admin.
    "ALTER TABLE users ADD COLUMN is_admin INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE users ADD COLUMN deleted_at TEXT;
     UPDATE users SET is_admin = 1 WHERE id = (SELECT min(id) FROM users);",
    // One inventory key for everyone instead of one each. Only an admin's is
    // carried over: nobody else's becomes shared without their say.
    "CREATE TABLE settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);
     INSERT INTO settings (name, value)
         SELECT 'inventory_key', inventory_key FROM users
         WHERE is_admin AND deleted_at IS NULL AND inventory_key IS NOT NULL
         ORDER BY id LIMIT 1;
     ALTER TABLE users DROP COLUMN inventory_key;",
    // The Odoo product a lookup matched, until the serial number changes.
    "ALTER TABLE bowls ADD COLUMN inventory_id INTEGER",
    // Photos of a package itself rather than of one of its bowls.
    "CREATE TABLE package_photos (
         id           INTEGER PRIMARY KEY AUTOINCREMENT,
         package_id   INTEGER NOT NULL REFERENCES packages(id) ON DELETE CASCADE,
         filename     TEXT NOT NULL,
         content_type TEXT NOT NULL,
         created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
     );
     CREATE INDEX package_photos_package ON package_photos(package_id);",
];

#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;

        let done: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(done as usize) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
            tx.commit()?;
        }
        Ok(Self(Arc::new(Mutex::new(conn))))
    }

    /// Runs `f` in a transaction on a blocking thread. The transaction commits
    /// if `f` succeeds and rolls back otherwise.
    pub async fn call<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    {
        let db = self.0.clone();
        tokio::task::spawn_blocking(move || {
            // A panic mid-transaction rolls back, so a poisoned lock is safe to reuse.
            let mut conn = db.lock().unwrap_or_else(|e| e.into_inner());
            let tx = conn.transaction()?;
            let out = f(&tx)?;
            tx.commit()?;
            Ok(out)
        })
        .await
        .map_err(|e| AppError::Internal(e.into()))?
    }
}
