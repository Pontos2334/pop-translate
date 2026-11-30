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
        c.execute("DELETE FROM history WHERE last_used < ?", [now() - 86400.0])?;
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
        c.execute("DELETE FROM history WHERE last_used < ?", [now() - 86400.0])?;
        Ok(())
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
}
