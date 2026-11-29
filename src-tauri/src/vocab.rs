//! 单词库管理：收录/去重/查询/编辑/删除/导入导出。
use crate::db::{now_ts, Db};
use crate::dict::DictEntry;
use crate::error::{AppError, AppResult};
use crate::sm2::CardState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub id: i64,
    pub word: String,
    pub lemma: String,
    pub phonetic: String,
    pub translation: String,
    pub definition: String,
    pub pos: String,
    pub example_en: String,
    pub example_cn: String,
    pub status: i64,
    pub source_count: i64,
    pub occurrence_count: i64,
    pub ease: f64,
    pub reps: i64,
    pub lapses: i64,
    pub interval_min: f64,
    pub due_at: i64,
    pub last_review_at: Option<i64>,
    pub created_at: i64,
    pub last_seen_at: i64,
}

const WORD_COLS: &str = "id,word,lemma,phonetic,translation,definition,pos,example_en,example_cn,\
     status,source_count,occurrence_count,ease,reps,lapses,interval_min,due_at,last_review_at,\
     created_at,last_seen_at";

pub fn row_to_word(r: &rusqlite::Row) -> rusqlite::Result<Word> {
    Ok(Word {
        id: r.get(0)?,
        word: r.get(1)?,
        lemma: r.get(2)?,
        phonetic: r.get(3)?,
        translation: r.get(4)?,
        definition: r.get(5)?,
        pos: r.get(6)?,
        example_en: r.get(7)?,
        example_cn: r.get(8)?,
        status: r.get(9)?,
        source_count: r.get(10)?,
        occurrence_count: r.get(11)?,
        ease: r.get(12)?,
        reps: r.get(13)?,
        lapses: r.get(14)?,
        interval_min: r.get(15)?,
        due_at: r.get(16)?,
        last_review_at: r.get(17)?,
        created_at: r.get(18)?,
        last_seen_at: r.get(19)?,
    })
}

/// 收录（或合并）一个单词。返回 (word_id, 是否新建)。
/// 已存在：出现次数+来源+1、更新最近出现时间，不覆盖复习进度。
pub fn add_word(
    conn: &Connection,
    word: &str,
    lemma: &str,
    entry: &DictEntry,
    screenshot: &str,
    context: &str,
) -> AppResult<(i64, bool)> {
    let now = now_ts();
    let lower = word.trim().to_lowercase();
    if lower.is_empty() || !lower.chars().all(|c| c.is_ascii_alphabetic() || c == '\'') {
        return Err(AppError::new("bad-word", "单词无效"));
    }
    let due = now + 600; // 新词 10 分钟后首次复习
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM words WHERE word = ?1 COLLATE NOCASE",
            [&lower],
            |r| r.get(0),
        )
        .optional()?;

    let id = if let Some(id) = existing {
        conn.execute(
            "UPDATE words SET occurrence_count = occurrence_count + 1, last_seen_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        id
    } else {
        conn.execute(
            "INSERT INTO words(word,lemma,phonetic,translation,definition,pos,example_en,example_cn,
                status,source_count,occurrence_count,ease,reps,lapses,interval_min,due_at,created_at,last_seen_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,0,1,1,2.5,0,0,10,?9,?10,?10)",
            params![
                lower,
                lemma,
                entry.phonetic,
                entry.translation,
                entry.definition,
                entry.pos,
                entry.example_en,
                entry.example_cn,
                due,
                now
            ],
        )?;
        conn.last_insert_rowid()
    };
    conn.execute(
        "INSERT INTO word_sources(word_id,screenshot,context,created_at) VALUES (?1,?2,?3,?4)",
        params![id, screenshot, context, now],
    )?;
    // 每次来源记录都算一次出现（新词首条已含 1，补 0；合并时补 1 次出现对应新来源）
    if existing.is_some() {
        conn.execute("UPDATE words SET source_count = source_count + 1 WHERE id = ?1", [id])?;
    }
    Ok((id, existing.is_none()))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordListParams {
    pub search: Option<String>,
    pub status: Option<i64>,      // 0/1/2，None=全部
    pub sort: Option<String>,     // created|updated|due|word|alpha
    pub desc: Option<bool>,
    pub offset: Option<i64>,
    pub limit: Option<i64>,
}

pub fn list_words(db: &Db, p: &WordListParams) -> AppResult<(Vec<Word>, i64)> {
    let conn = db.0.lock().unwrap();
    let mut where_sql = String::from(" WHERE 1=1");
    let mut args: Vec<String> = Vec::new();
    if let Some(s) = &p.search {
        let s = s.trim().to_lowercase();
        if !s.is_empty() {
            where_sql.push_str(" AND (word LIKE ? OR translation LIKE ?)");
            let pat = format!("%{s}%");
            args.push(pat.clone());
            args.push(pat);
        }
    }
    if let Some(st) = p.status {
        where_sql.push_str(" AND status = ?");
        args.push(st.to_string());
    }
    let sort = match p.sort.as_deref() {
        Some("word") | Some("alpha") => "word COLLATE NOCASE",
        Some("due") => "due_at",
        Some("reviewed") => "last_review_at",
        _ => "created_at",
    };
    let dir = if p.desc == Some(false) { "ASC" } else { "DESC" };
    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM words{where_sql}"),
        rusqlite::params_from_iter(args.iter()),
        |r| r.get(0),
    )?;
    let limit = p.limit.unwrap_or(200).clamp(1, 2000);
    let offset = p.offset.unwrap_or(0).max(0);
    let sql = format!(
        "SELECT {WORD_COLS} FROM words{where_sql} ORDER BY {sort} {dir} LIMIT {limit} OFFSET {offset}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let words = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), row_to_word)?
        .filter_map(|x| x.ok())
        .collect();
    Ok((words, total))
}

pub fn get_word(db: &Db, id: i64) -> AppResult<Word> {
    let conn = db.0.lock().unwrap();
    conn.query_row(
        &format!("SELECT {WORD_COLS} FROM words WHERE id = ?1"),
        [id],
        row_to_word,
    )
    .map_err(|_| AppError::new("not-found", "单词不存在"))
}

pub fn get_word_by_text(db: &Db, word: &str) -> AppResult<Option<Word>> {
    let conn = db.0.lock().unwrap();
    let w = conn
        .query_row(
            &format!("SELECT {WORD_COLS} FROM words WHERE word = ?1 COLLATE NOCASE"),
            [word.to_lowercase()],
            row_to_word,
        )
        .optional()?;
    Ok(w)
}

pub fn sources_of(db: &Db, word_id: i64) -> AppResult<Vec<(String, String, i64)>> {
    let conn = db.0.lock().unwrap();
    let mut stmt = conn.prepare(
        "SELECT screenshot, context, created_at FROM word_sources
         WHERE word_id = ?1 ORDER BY created_at DESC LIMIT 50",
    )?;
    let v = stmt
        .query_map([word_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .filter_map(|x| x.ok())
        .collect();
    Ok(v)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordEdit {
    pub phonetic: Option<String>,
    pub translation: Option<String>,
    pub definition: Option<String>,
    pub pos: Option<String>,
    pub example_en: Option<String>,
    pub example_cn: Option<String>,
    pub status: Option<i64>,
}

pub fn update_word(db: &Db, id: i64, e: &WordEdit) -> AppResult<Word> {
    let conn = db.0.lock().unwrap();
    let mut sets: Vec<String> = Vec::new();
    let mut args: Vec<Box<dyn rusqlite::types::ToSql>> = Vec::new();
    for (col, val) in [
        ("phonetic", &e.phonetic),
        ("translation", &e.translation),
        ("definition", &e.definition),
        ("pos", &e.pos),
        ("example_en", &e.example_en),
        ("example_cn", &e.example_cn),
    ] {
        if let Some(v) = val {
            sets.push(format!("{col} = ?"));
            args.push(Box::new(v.clone()));
        }
    }
    if let Some(st) = e.status {
        sets.push("status = ?".into());
        args.push(Box::new(st));
    }
    if !sets.is_empty() {
        args.push(Box::new(id));
        conn.execute(
            &format!("UPDATE words SET {} WHERE id = ?", sets.join(", ")),
            rusqlite::params_from_iter(args.iter().map(|a| a.as_ref())),
        )?;
    }
    drop(conn);
    get_word(db, id)
}

pub fn set_status_many(db: &Db, ids: &[i64], status: i64) -> AppResult<usize> {
    let conn = db.0.lock().unwrap();
    let mut n = 0;
    for id in ids {
        n += conn.execute("UPDATE words SET status = ?1 WHERE id = ?2", params![status, id])?;
    }
    Ok(n)
}

pub fn delete_words(db: &Db, ids: &[i64]) -> AppResult<usize> {
    let conn = db.0.lock().unwrap();
    let mut n = 0;
    for id in ids {
        n += conn.execute("DELETE FROM words WHERE id = ?1", [id])?;
    }
    Ok(n)
}

// ---------------- 统计 ----------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeStats {
    pub total: i64,
    pub today_added: i64,
    pub today_reviewed: i64,
    pub due_count: i64,
    pub mastered: i64,
    pub learning: i64,
    pub pending_new: i64,
}

/// 本地当日 0 点对应的 UTC 秒。
pub fn local_day_start() -> i64 {
    let now = chrono::Local::now();
    let day = now.date_naive().and_hms_opt(0, 0, 0).unwrap();
    day.and_local_timezone(chrono::Local)
        .single()
        .map(|d| d.timestamp())
        .unwrap_or_else(|| now.timestamp() - now.timestamp() % 86400)
}

pub fn home_stats(db: &Db) -> AppResult<HomeStats> {
    let conn = db.0.lock().unwrap();
    let now = now_ts();
    let day = local_day_start();
    let q0 = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
    let q1 = |sql: &str, a: i64| -> i64 {
        conn.query_row(sql, params![a], |r| r.get(0)).unwrap_or(0)
    };
    Ok(HomeStats {
        total: q0("SELECT COUNT(*) FROM words"),
        today_added: q1("SELECT COUNT(*) FROM words WHERE created_at >= ?", day),
        today_reviewed: q1("SELECT COUNT(*) FROM review_records WHERE reviewed_at >= ?", day),
        due_count: q1("SELECT COUNT(*) FROM words WHERE due_at <= ? AND status < 2", now),
        mastered: q0("SELECT COUNT(*) FROM words WHERE status = 2"),
        learning: q0("SELECT COUNT(*) FROM words WHERE status = 1"),
        pending_new: q0("SELECT COUNT(*) FROM words WHERE status = 0"),
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayPoint {
    pub day: String,   // YYYY-MM-DD（本地）
    pub added: i64,
    pub reviewed: i64,
    pub correct: i64,
}

pub fn trend(db: &Db, days: i64) -> AppResult<Vec<DayPoint>> {
    let conn = db.0.lock().unwrap();
    let days = days.clamp(7, 120);
    let start = local_day_start() - (days - 1) * 86400;
    let mut map: std::collections::BTreeMap<String, DayPoint> = Default::default();
    {
        let mut stmt = conn.prepare(
            "SELECT created_at, COUNT(*) FROM words WHERE created_at >= ? GROUP BY created_at/86400",
        )?;
        let rows = stmt.query_map([start], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows.flatten() {
            let d = day_str(row.0);
            map.entry(d.clone()).or_insert_with(|| DayPoint {
                day: d,
                added: 0,
                reviewed: 0,
                correct: 0,
            }).added += row.1;
        }
    }
    {
        let mut stmt = conn.prepare(
            "SELECT reviewed_at, quality, COUNT(*) FROM review_records
             WHERE reviewed_at >= ? GROUP BY reviewed_at/86400, quality",
        )?;
        let rows = stmt.query_map([start], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?;
        for row in rows.flatten() {
            let d = day_str(row.0);
            let e = map.entry(d.clone()).or_insert_with(|| DayPoint {
                day: d,
                added: 0,
                reviewed: 0,
                correct: 0,
            });
            e.reviewed += row.2;
            if row.1 == 2 {
                e.correct += row.2;
            }
        }
    }
    // 补齐空白天
    let mut out = Vec::with_capacity(days as usize);
    let today = chrono::Local::now().date_naive();
    for i in (0..days).rev() {
        let d = (today - chrono::Duration::days(i)).format("%Y-%m-%d").to_string();
        out.push(map.remove(&d).unwrap_or(DayPoint { day: d, added: 0, reviewed: 0, correct: 0 }));
    }
    Ok(out)
}

fn day_str(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

/// 连续学习天数（今天或昨天有复习记录即开始往回数）。
pub fn streak(db: &Db) -> AppResult<i64> {
    let conn = db.0.lock().unwrap();
    let mut stmt = conn.prepare("SELECT DISTINCT reviewed_at/86400 FROM review_records")?;
    let days: std::collections::HashSet<i64> = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .filter_map(|x| x.ok())
        .collect();
    if days.is_empty() {
        return Ok(0);
    }
    let today = local_day_start() / 86400;
    let mut cur = if days.contains(&today) {
        today
    } else if days.contains(&(today - 1)) {
        today - 1
    } else {
        return Ok(0);
    };
    let mut n = 1;
    while days.contains(&(cur - 1)) {
        cur -= 1;
        n += 1;
    }
    Ok(n)
}

// ---------------- CSV ----------------

pub fn export_csv(db: &Db) -> AppResult<String> {
    let conn = db.0.lock().unwrap();
    let mut stmt = conn.prepare(&format!(
        "SELECT {WORD_COLS} FROM words ORDER BY created_at DESC"
    ))?;
    let words: Vec<Word> = stmt
        .query_map([], row_to_word)?
        .filter_map(|x| x.ok())
        .collect();
    drop(stmt);
    drop(conn);
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(["word", "phonetic", "translation", "definition", "pos", "status"])?;
    for x in &words {
        w.write_record(&[
            x.word.clone(),
            x.phonetic.clone(),
            x.translation.replace('\n', "；"),
            x.definition.replace('\n', "；"),
            x.pos.clone(),
            x.status.to_string(),
        ])?;
    }
    let bytes = w.into_inner()?;
    String::from_utf8(bytes).map_err(|e| AppError::new("csv", e.to_string()))
}

pub fn import_csv(db: &Db, csv_text: &str) -> AppResult<Value> {
    let mut rdr = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(csv_text.as_bytes());
    let headers: Vec<String> = rdr
        .headers()
        .map_err(|e| AppError::new("csv", format!("表头解析失败: {e}")))?
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect();
    let need = |name: &str| headers.iter().position(|h| h == name);
    let (Some(iw), _) = (need("word"), need("translation").or(need("definition"))) else {
        return Err(AppError::new(
            "csv",
            "CSV 需要至少包含 word 和 translation(或 definition) 列",
        ));
    };
    let ip = need("phonetic");
    let it = need("translation");
    let idf = need("definition");
    let ipos = need("pos");
    let ien = need("example_en");
    let icn = need("example_cn");
    let ist = need("status");

    let conn = db.0.lock().unwrap();
    let mut imported = 0i64;
    let mut skipped = 0i64;
    for rec in rdr.records() {
        let Ok(rec) = rec else { continue };
        let get = |i: Option<usize>| -> String {
            i.and_then(|i| rec.get(i)).unwrap_or("").to_string()
        };
        let word = get(Some(iw)).trim().to_lowercase();
        if word.is_empty()
            || !word.chars().all(|c| c.is_ascii_alphabetic() || c == '\'')
            || word.len() < 2
        {
            skipped += 1;
            continue;
        }
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM words WHERE word = ?1 COLLATE NOCASE",
                [&word],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if exists {
            skipped += 1;
            continue;
        }
        let status: i64 = match get(ist).trim() {
            "2" | "已掌握" | "mastered" => 2,
            "1" | "学习中" | "learning" => 1,
            _ => 0,
        };
        let now = now_ts();
        let due = if status == 2 { now + 43200 } else { now + 600 };
        conn.execute(
            "INSERT INTO words(word,lemma,phonetic,translation,definition,pos,example_en,example_cn,
               status,ease,reps,lapses,interval_min,due_at,created_at,last_seen_at,source_count,occurrence_count)
             VALUES (?1,?1,?2,?3,?4,?5,?6,?7,?8,2.5,0,0,10,?9,?10,?10,0,0)",
            params![
                word,
                get(ip),
                get(it).replace('；', "\n"),
                get(idf).replace('；', "\n"),
                get(ipos),
                get(ien),
                get(icn),
                status,
                due,
                now
            ],
        )?;
        imported += 1;
    }
    Ok(serde_json::json!({ "imported": imported, "skipped": skipped }))
}

/// 卡片保存时更新词库内容（音标/释义可能被用户编辑过）。
pub fn sync_card_fields(conn: &Connection, id: i64, e: &DictEntry) -> AppResult<()> {
    conn.execute(
        "UPDATE words SET phonetic=?2, translation=?3, definition=?4, pos=?5,
         example_en=?6, example_cn=?7 WHERE id=?1",
        params![id, e.phonetic, e.translation, e.definition, e.pos, e.example_en, e.example_cn],
    )?;
    Ok(())
}

/// 复习状态快照 <-> sm2。
pub fn card_state(w: &Word) -> CardState {
    CardState {
        reps: w.reps.max(0) as u32,
        lapses: w.lapses.max(0) as u32,
        ease: w.ease,
        interval_min: w.interval_min,
    }
}

pub fn apply_card_state(conn: &Connection, id: i64, s: &CardState, now: i64) -> AppResult<()> {
    let status = if s.is_mastered() { 2 } else { 1 };
    conn.execute(
        "UPDATE words SET ease=?2, reps=?3, lapses=?4, interval_min=?5,
         due_at=?6, last_review_at=?7, status=?8 WHERE id=?1",
        params![id, s.ease, s.reps as i64, s.lapses as i64, s.interval_min,
                now + (s.interval_min as i64) * 60, now, status],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review;

    fn test_db() -> Db {
        let dir = tempfile::tempdir().unwrap();
        // keep dir alive via leaked path for the duration of the test process scope
        let path = dir.path().join("t.db");
        std::mem::forget(dir);
        Db::open(&path).unwrap()
    }

    fn entry(w: &str) -> DictEntry {
        DictEntry { word: w.into(), translation: "测试释义".into(), source: "local".into(), ..Default::default() }
    }

    fn count_words(db: &Db) -> i64 {
        db.0.lock().unwrap().query_row("SELECT COUNT(*) FROM words", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn add_and_dedupe_increments_without_reset() {
        let db = test_db();
        let (id1, fresh1) = {
            let conn = db.0.lock().unwrap();
            add_word(&conn, "Running", "run", &entry("run"), "/s/1.png", "ctx1").unwrap()
        };
        assert!(fresh1);
        // 复习推进一次
        review::record_answer(&db, id1, 2).unwrap();
        let before = get_word_by_text(&db, "running").unwrap().unwrap();
        assert_eq!(before.reps, 1);

        // 大小写不同也应命中同一条（NOCASE）
        let conn = db.0.lock().unwrap();
        let (id2, fresh2) = add_word(&conn, "RUNNING", "run", &entry("run"), "/s/2.png", "ctx2").unwrap();
        drop(conn);
        assert!(!fresh2);
        assert_eq!(id1, id2);
        assert_eq!(count_words(&db), 1);

        let after = get_word_by_text(&db, "running").unwrap().unwrap();
        assert_eq!(after.occurrence_count, before.occurrence_count + 1);
        assert_eq!(after.reps, before.reps, "复习进度绝不能被重置");
        assert_eq!(after.due_at, before.due_at);
        assert_eq!(after.source_count, 2);
    }

    #[test]
    fn rejects_bad_words() {
        let db = test_db();
        let conn = db.0.lock().unwrap();
        assert!(add_word(&conn, "123", "123", &entry("x"), "", "").is_err());
        assert!(add_word(&conn, " ", "", &entry("x"), "", "").is_err());
        assert!(add_word(&conn, "it's", "it's", &entry("x"), "", "").is_ok()); // 撇号允许
    }

    #[test]
    fn due_words_and_answer_flow() {
        let db = test_db();
        let conn = db.0.lock().unwrap();
        let (id, _) = add_word(&conn, "serendipity", "serendipity", &entry("serendipity"), "", "").unwrap();
        drop(conn);
        // 新词 10 分钟后才到期 → 现在不出现
        assert!(review::due_words(&db, 10).unwrap().is_empty());
        // 手动改到期时间使其立即可复习
        db.0.lock().unwrap().execute("UPDATE words SET due_at = ?1", [now_ts() - 5]).unwrap();
        assert_eq!(review::due_words(&db, 10).unwrap().len(), 1);

        let st = review::record_answer(&db, id, 2).unwrap();
        assert_eq!(st.reps, 1);
        assert_eq!(st.interval_min, 1440.0);
        // 答对后到期时间推到未来
        assert!(review::due_words(&db, 10).unwrap().is_empty());
        // 复习记录落库
        let n: i64 = db.0.lock().unwrap()
            .query_row("SELECT COUNT(*) FROM review_records WHERE word_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn csv_roundtrip() {
        let db = test_db();
        {
            let conn = db.0.lock().unwrap();
            add_word(&conn, "apple", "apple", &entry("apple"), "", "").unwrap();
            add_word(&conn, "banana", "banana", &entry("banana"), "", "").unwrap();
        }
        let csv = export_csv(&db).unwrap();
        // 清空后导入还原
        db.0.lock().unwrap().execute("DELETE FROM words", []).unwrap();
        assert_eq!(count_words(&db), 0);
        let r = import_csv(&db, &csv).unwrap();
        assert_eq!(r["imported"].as_i64().unwrap(), 2);
        assert_eq!(count_words(&db), 2);
        assert!(get_word_by_text(&db, "apple").unwrap().is_some());
    }

    #[test]
    fn delete_cascades_sources_and_records() {
        let db = test_db();
        let id = {
            let conn = db.0.lock().unwrap();
            let (id, _) = add_word(&conn, "kiwi", "kiwi", &entry("kiwi"), "/s/k.png", "c").unwrap();
            id
        };
        db.0.lock().unwrap().execute("UPDATE words SET due_at = ?1", [now_ts() - 1]).unwrap();
        review::record_answer(&db, id, 0).unwrap();
        assert_eq!(delete_words(&db, &[id]).unwrap(), 1);
        let n: i64 = db.0.lock().unwrap().query_row("SELECT COUNT(*) FROM word_sources WHERE word_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        let n: i64 = db.0.lock().unwrap().query_row("SELECT COUNT(*) FROM review_records WHERE word_id = ?1", [id], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }
}
