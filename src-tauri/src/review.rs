//! 复习会话：取到期词、记录评分、更新复习计划。
use crate::db::{now_ts, Db};
use crate::error::AppResult;
use crate::sm2::CardState;
use crate::vocab::{self, Word};
use rusqlite::params;

/// 取出到期词（到期在前），最多 limit 个。
/// 包含：到期复习词 + 尚未学完的新词（status=0 且 due 到）。
pub fn due_words(db: &Db, limit: i64) -> AppResult<Vec<Word>> {
    let conn = db.0.lock().unwrap();
    let now = now_ts();
    let mut stmt = conn.prepare(
        "SELECT id,word,lemma,phonetic,translation,definition,pos,example_en,example_cn,
                status,source_count,occurrence_count,ease,reps,lapses,interval_min,due_at,
                last_review_at,created_at,last_seen_at
         FROM words
         WHERE due_at <= ?1 AND status < 2
         ORDER BY due_at ASC, created_at ASC
         LIMIT ?2",
    )?;
    let v = stmt
        .query_map(params![now, limit], vocab::row_to_word)?
        .filter_map(|x| x.ok())
        .collect();
    Ok(v)
}

/// 记录一次复习并推进 SM-2。
pub fn record_answer(db: &Db, word_id: i64, quality: u8) -> AppResult<CardState> {
    let quality = quality.min(2);
    let w = vocab::get_word(db, word_id)?;
    let state = vocab::card_state(&w).review(quality);
    let now = now_ts();
    let conn = db.0.lock().unwrap();
    conn.execute(
        "INSERT INTO review_records(word_id,quality,interval_min,reviewed_at) VALUES (?1,?2,?3,?4)",
        params![word_id, quality as i64, state.interval_min, now],
    )?;
    vocab::apply_card_state(&conn, word_id, &state, now)?;
    Ok(state)
}

/// 今日复习情况（用于弹窗文案）。
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSummary {
    pub today_count: i64,
    pub today_correct: i64,
    pub due_left: i64,
}

pub fn summary(db: &Db) -> AppResult<ReviewSummary> {
    let conn = db.0.lock().unwrap();
    let day = vocab::local_day_start();
    let now = now_ts();
    let today_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM review_records WHERE reviewed_at >= ?1",
            [day],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let today_correct: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM review_records WHERE reviewed_at >= ?1 AND quality = 2",
            [day],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let due_left: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM words WHERE due_at <= ?1 AND status < 2",
            [now],
            |r| r.get(0),
        )
        .unwrap_or(0);
    Ok(ReviewSummary {
        today_count,
        today_correct,
        due_left,
    })
}
