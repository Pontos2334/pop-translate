use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

pub struct History {
    conn: Mutex<Connection>,
}

const RETENTION_SECONDS: f64 = 86400.0;

pub struct HistoryEntry {
    pub source: String,
    pub result: String,
    pub model: String,
    pub last_used: String,
}

pub fn cache_key(source: &str, model: &str, version: &str) -> String {
    let version = if version.is_empty() {
        "legacy"
    } else {
        version
    };
    format!(
        "{:x}",
        Sha256::digest(format!("{version}\0{model}\0{source}").as_bytes())
    )
}
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
impl History {
    pub fn open(directory: &Path) -> Result<Self> {
        std::fs::create_dir_all(directory)?;
        Self::from_connection(Connection::open(directory.join("history.db"))?)
    }
    fn from_connection(conn: Connection) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(3))?;
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS history (id INTEGER PRIMARY KEY AUTOINCREMENT, cache_key TEXT, source TEXT NOT NULL, translation TEXT NOT NULL, model TEXT NOT NULL DEFAULT '', prompt_version TEXT NOT NULL DEFAULT 'legacy', created_at REAL NOT NULL, last_used REAL NOT NULL);")?;
        let columns: Vec<String> = conn
            .prepare("PRAGMA table_info(history)")?
            .query_map([], |r| r.get(1))?
            .collect::<Result<_, _>>()?;
        for (name, definition) in [
            ("cache_key", "TEXT"),
            ("model", "TEXT NOT NULL DEFAULT ''"),
            ("prompt_version", "TEXT NOT NULL DEFAULT 'legacy'"),
        ] {
            if !columns.iter().any(|c| c == name) {
                conn.execute_batch(&format!(
                    "ALTER TABLE history ADD COLUMN {name} {definition}"
                ))?;
            }
        }
        conn.execute_batch("CREATE UNIQUE INDEX IF NOT EXISTS idx_cache_key ON history(cache_key); CREATE INDEX IF NOT EXISTS idx_source ON history(source); CREATE INDEX IF NOT EXISTS idx_last_used ON history(last_used);")?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }
    pub fn lookup(&self, source: &str, model: &str, version: &str) -> Result<Option<String>> {
        let c = self
            .conn
            .lock()
            .map_err(|_| anyhow::anyhow!("缓存锁不可用"))?;
        c.execute(
            "DELETE FROM history WHERE last_used < ?",
            [now() - RETENTION_SECONDS],
        )?;
        let key = cache_key(source, model, version);
        let row: Option<String> = c
            .query_row(
                "SELECT translation FROM history WHERE cache_key=?",
                [&key],
                |r| r.get(0),
            )
            .optional()?;
        if row.is_some() {
            c.execute(
                "UPDATE history SET last_used=? WHERE cache_key=?",
                params![now(), key],
            )?;
        }
        Ok(row)
    }
    pub fn save(&self, source: &str, result: &str, model: &str, version: &str) -> Result<()> {
        let c = self
            .conn
            .lock()
            .map_err(|_| anyhow::anyhow!("缓存锁不可用"))?;
        c.execute("INSERT INTO history(cache_key,source,translation,model,prompt_version,created_at,last_used) VALUES(?,?,?,?,?,?,?) ON CONFLICT(cache_key) DO UPDATE SET translation=excluded.translation,last_used=excluded.last_used",params![cache_key(source,model,version),source,result,model,version,now(),now()])?;
        c.execute(
            "DELETE FROM history WHERE last_used < ?",
            [now() - RETENTION_SECONDS],
        )?;
        Ok(())
    }

    pub fn recent(&self) -> Result<Vec<HistoryEntry>> {
        let c = self
            .conn
            .lock()
            .map_err(|_| anyhow::anyhow!("缓存锁不可用"))?;
        let mut query = c.prepare(
            "SELECT source, translation, model,
                    COALESCE(strftime('%Y-%m-%d %H:%M', last_used, 'unixepoch', 'localtime'), '')
             FROM history WHERE last_used >= ? ORDER BY last_used DESC, id DESC",
        )?;
        let rows = query.query_map([now() - RETENTION_SECONDS], |row| {
            Ok(HistoryEntry {
                source: row.get(0)?,
                result: row.get(1)?,
                model: row.get(2)?,
                last_used: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_match_python_and_separate_versions() {
        assert_eq!(
            cache_key("", "", ""),
            format!("{:x}", Sha256::digest(b"legacy\0\0"))
        );
        // Golden output of the original Python SHA-256 cache-key contract.
        assert_eq!(
            cache_key("你好\nHello **world**", "deepseek-flash", "translate:v2"),
            "fb90189e465f626a37be50548e01c578fa0f2bcf1557dfa6281bc768bdc56947"
        );
        assert_ne!(cache_key("hello", "a", "v1"), cache_key("hello", "a", "v2"));
        assert_ne!(cache_key("hello", "a", "v1"), cache_key("hello", "b", "v1"));
    }
    #[test]
    fn legacy_schema_migrates_and_cache_expires() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE history(id INTEGER PRIMARY KEY AUTOINCREMENT,source TEXT NOT NULL,translation TEXT NOT NULL,created_at REAL NOT NULL,last_used REAL NOT NULL);").unwrap();
        let h = History::from_connection(c).unwrap();
        h.save("原文", "译文", "m", "v").unwrap();
        assert_eq!(h.lookup("原文", "m", "v").unwrap(), Some("译文".into()));
        assert_eq!(h.lookup("原文", "m2", "v").unwrap(), None);
        h.conn
            .lock()
            .unwrap()
            .execute("UPDATE history SET last_used=0", [])
            .unwrap();
        assert_eq!(h.lookup("原文", "m", "v").unwrap(), None);
    }

    #[test]
    fn recent_reads_legacy_and_active_entries_in_order_without_refreshing_them() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE history(id INTEGER PRIMARY KEY AUTOINCREMENT,source TEXT NOT NULL,translation TEXT NOT NULL,created_at REAL NOT NULL,last_used REAL NOT NULL);").unwrap();
        let timestamp = now() - 60.0;
        c.execute(
            "INSERT INTO history(source,translation,created_at,last_used)
             VALUES ('过期','旧译文',0,0), ('旧版','译文',?1,?1), ('同一时间','译文',?1,?1)",
            [timestamp],
        )
        .unwrap();
        let h = History::from_connection(c).unwrap();
        let entries = h.recent().unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|r| r.source.as_str())
                .collect::<Vec<_>>(),
            ["同一时间", "旧版"]
        );
        assert_eq!(entries[1].result, "译文");
        assert!(entries[1].model.is_empty());
        assert!(!entries[1].last_used.is_empty());

        let c = h.conn.lock().unwrap();
        let timestamps = c
            .prepare("SELECT last_used FROM history ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get::<_, f64>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(timestamps, [0.0, timestamp, timestamp]);
    }
}
