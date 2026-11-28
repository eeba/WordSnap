//! SQLite 封装：连接、迁移、schema v1。
//! 时间统一 UTC Unix 秒。
use crate::error::{AppError, AppResult};
use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;

pub struct Db(pub Mutex<Connection>);

const MIGRATIONS: &[(i64, &str)] = &[(
    1,
    "
CREATE TABLE words (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  word TEXT NOT NULL UNIQUE COLLATE NOCASE,
  lemma TEXT NOT NULL,
  phonetic TEXT NOT NULL DEFAULT '',
  translation TEXT NOT NULL DEFAULT '',
  definition TEXT NOT NULL DEFAULT '',
  pos TEXT NOT NULL DEFAULT '',
  example_en TEXT NOT NULL DEFAULT '',
  example_cn TEXT NOT NULL DEFAULT '',
  status INTEGER NOT NULL DEFAULT 0,          -- 0 待学习 1 学习中 2 已掌握
  source_count INTEGER NOT NULL DEFAULT 1,
  occurrence_count INTEGER NOT NULL DEFAULT 1,
  ease REAL NOT NULL DEFAULT 2.5,
  reps INTEGER NOT NULL DEFAULT 0,
  lapses INTEGER NOT NULL DEFAULT 0,
  interval_min REAL NOT NULL DEFAULT 10,
  due_at INTEGER NOT NULL,
  last_review_at INTEGER,
  created_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL
);
CREATE INDEX idx_words_due ON words(due_at, status);
CREATE INDEX idx_words_created ON words(created_at DESC);

CREATE TABLE word_sources (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  word_id INTEGER NOT NULL REFERENCES words(id) ON DELETE CASCADE,
  screenshot TEXT NOT NULL DEFAULT '',
  context TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL
);
CREATE INDEX idx_sources_word ON word_sources(word_id);

CREATE TABLE review_records (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  word_id INTEGER NOT NULL REFERENCES words(id) ON DELETE CASCADE,
  quality INTEGER NOT NULL,                   -- 0 不认识 1 模糊 2 认识
  interval_min REAL NOT NULL,
  reviewed_at INTEGER NOT NULL
);
CREATE INDEX idx_records_word ON review_records(word_id);
CREATE INDEX idx_records_time ON review_records(reviewed_at);

CREATE TABLE dictionary_cache (
  word TEXT PRIMARY KEY,
  phonetic TEXT NOT NULL DEFAULT '',
  translation TEXT NOT NULL DEFAULT '',
  definition TEXT NOT NULL DEFAULT '',
  pos TEXT NOT NULL DEFAULT '',
  example_en TEXT NOT NULL DEFAULT '',
  example_cn TEXT NOT NULL DEFAULT '',
  source TEXT NOT NULL,                       -- local | online | manual
  cached_at INTEGER NOT NULL
);

CREATE TABLE app_settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL,
  updated_at INTEGER NOT NULL
);
",
)];

impl Db {
    pub fn open(path: &Path) -> AppResult<Db> {
        let conn = Connection::open(path)
            .map_err(|e| AppError::new("db-open", format!("打开数据库失败: {e}")))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Db(Mutex::new(conn));
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> AppResult<()> {
        let conn = self.0.lock().unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);",
        )?;
        let cur: i64 = conn
            .query_row("SELECT COALESCE(MAX(version),0) FROM schema_version", [], |r| r.get(0))
            .unwrap_or(0);
        for (ver, sql) in MIGRATIONS {
            if *ver > cur {
                conn.execute_batch(sql).map_err(|e| {
                    AppError::new("db-migrate", format!("迁移 {ver} 失败: {e}"))
                })?;
                conn.execute("INSERT INTO schema_version(version) VALUES (?1)", rusqlite::params![ver])?;
                log::info!("数据库迁移完成: v{ver}");
            }
        }
        Ok(())
    }
}

pub fn now_ts() -> i64 {
    chrono::Utc::now().timestamp()
}
