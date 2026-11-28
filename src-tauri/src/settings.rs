//! 配置管理：SQLite app_settings，带内存缓存与默认值。
use crate::db::{now_ts, Db};
use rusqlite::params;
use serde::{Deserialize, Serialize};

/// 强类型设置（缺省值在 serde 上声明）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "d_shortcut")]
    pub shortcut: String,
    #[serde(default = "d_true")]
    pub timed_review_enabled: bool,
    #[serde(default = "d_30")]
    pub reminder_interval_min: i64,
    #[serde(default = "d_5")]
    pub review_batch_size: i64,
    #[serde(default = "d_9")]
    pub active_start_hour: i64,
    #[serde(default = "d_22")]
    pub active_end_hour: i64,
    #[serde(default)]
    pub dnd_start_minute: Option<i64>,
    #[serde(default)]
    pub dnd_end_minute: Option<i64>,
    #[serde(default)]
    pub auto_open_review: bool,
    #[serde(default = "d_true")]
    pub skip_fullscreen: bool,
    #[serde(default = "d_true")]
    pub autostart: bool,
    #[serde(default = "d_en")]
    pub speech_voice: String,
    #[serde(default = "d_rate")]
    pub speech_rate: i64,
    #[serde(default = "d_auto")]
    pub theme: String,
    #[serde(default = "d_true")]
    pub dict_online_fallback: bool,
    #[serde(default = "d_ocr_en")]
    pub ocr_with_chinese: bool,
}

fn d_shortcut() -> String { "Alt+Shift+S".into() }
fn d_true() -> bool { true }
fn d_30() -> i64 { 30 }
fn d_5() -> i64 { 5 }
fn d_9() -> i64 { 9 }
fn d_22() -> i64 { 22 }
fn d_en() -> String { "en".into() }
fn d_rate() -> i64 { 180 }
fn d_auto() -> String { "auto".into() }
fn d_ocr_en() -> bool { false }

impl Settings {
    /// 当前是否处于免打扰时段（本地时间）。
    pub fn in_dnd(&self, now_local: chrono::DateTime<chrono::Local>) -> bool {
        let (Some(s), Some(e)) = (self.dnd_start_minute, self.dnd_end_minute) else {
            return false;
        };
        let cur = now_local.hour() as i64 * 60 + now_local.minute() as i64;
        if s <= e {
            cur >= s && cur < e
        } else {
            cur >= s || cur < e // 跨午夜，例如 23:00~07:00
        }
    }

    /// 是否处于每日活跃时段。
    pub fn in_active_window(&self, now_local: chrono::DateTime<chrono::Local>) -> bool {
        let h = now_local.hour() as i64;
        if self.active_start_hour <= self.active_end_hour {
            h >= self.active_start_hour && h < self.active_end_hour
        } else {
            h >= self.active_start_hour || h < self.active_end_hour
        }
    }
}

use chrono::Timelike;

pub fn load(db: &Db) -> Settings {
    let raw: Vec<(String, String)> = {
        let conn = db.0.lock().unwrap();
        match conn.prepare("SELECT key, value FROM app_settings") {
            Ok(mut stmt) => stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map(|it| it.filter_map(|x| x.ok()).collect())
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    };
    let mut map = serde_json::Map::new();
    for (k, v) in raw {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&v) {
            map.insert(k, val);
        }
    }
    serde_json::from_value::<Settings>(serde_json::Value::Object(map)).unwrap_or_else(|e| {
        log::warn!("设置解析失败，回退默认: {e}");
        serde_json::from_str("{}").unwrap()
    })
}

/// 局部更新；只写入给定的键，返回最新完整设置。
pub fn update(db: &Db, patch: serde_json::Value) -> Result<Settings, crate::error::AppError> {
    let obj = patch
        .as_object()
        .ok_or_else(|| crate::error::AppError::new("settings", "期望对象"))?;
    {
        let conn = db.0.lock().unwrap();
        for (k, v) in obj {
            let vstr = serde_json::to_string(v)?;
            conn.execute(
                "INSERT INTO app_settings(key,value,updated_at) VALUES (?1,?2,?3)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
                params![k, vstr, now_ts()],
            )?;
        }
    }
    Ok(load(db))
}

/// 调度器等处使用的运行时状态键（非用户设置）。
pub fn get_state(db: &Db, key: &str) -> Option<String> {
    let conn = db.0.lock().unwrap();
    conn.query_row("SELECT value FROM app_settings WHERE key=?1", params![key], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

pub fn set_state(db: &Db, key: &str, value: &str) {
    let conn = db.0.lock().unwrap();
    let _ = conn.execute(
        "INSERT INTO app_settings(key,value,updated_at) VALUES (?1,?2,?3)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        params![key, value, now_ts()],
    );
}
