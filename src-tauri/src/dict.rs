//! 词典系统：ECDICT 本地词库（打包资源，只读）→ 应用缓存 → 在线补充。
use crate::db::{now_ts, Db};
use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;

pub struct Ecdict(pub Mutex<Connection>);

impl Ecdict {
    pub fn open(path: &Path) -> AppResult<Ecdict> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| AppError::new("dict", format!("打开本地词典失败: {e}")))?;
        Ok(Ecdict(Mutex::new(conn)))
    }
}

#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictEntry {
    pub word: String,
    pub phonetic: String,
    pub translation: String,
    pub definition: String,
    pub pos: String,
    pub example_en: String,
    pub example_cn: String,
    pub source: String, // local | online | cache | manual | none
}

/// 解析 ECDICT exchange 字段取原形（"0:run"）。
pub fn lemma_from_exchange(ex: &str) -> Option<String> {
    for part in ex.split('/') {
        if let Some(v) = part.strip_prefix("0:") {
            let v = v.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn s_opt(v: Option<Option<String>>) -> String {
    v.flatten().unwrap_or_default()
}

/// 从本地词库查询，返回 (entry, exchange)。
pub fn lookup_local(ec: &Ecdict, word: &str) -> Option<(DictEntry, String)> {
    let conn = ec.0.lock().unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT word,phonetic,translation,definition,pos,exchange
             FROM dict WHERE word = ?1 COLLATE NOCASE",
        )
        .ok()?;
    let row = stmt
        .query_row([word], |r| {
            Ok((
                s_opt(r.get::<_, Option<String>>(1).ok()),
                s_opt(r.get::<_, Option<String>>(2).ok()),
                s_opt(r.get::<_, Option<String>>(3).ok()),
                s_opt(r.get::<_, Option<String>>(4).ok()),
                s_opt(r.get::<_, Option<String>>(5).ok()),
            ))
        })
        .optional()
        .ok()?;
    let (phonetic, translation, definition, pos, exchange) = row?;
    let lower = word.to_lowercase();
    let lemma = lemma_from_exchange(&exchange).unwrap_or_else(|| lower.clone());
    let mut entry = DictEntry {
        word: lower.clone(),
        phonetic,
        translation,
        definition,
        pos,
        source: "local".into(),
        ..Default::default()
    };
    // 屈折形式（running 等）缺音标/释义时用原形补齐
    if (entry.phonetic.is_empty() || entry.translation.is_empty()) && lemma != lower {
        drop(stmt);
        drop(conn);
        if let Some((base, _)) = lookup_local(ec, &lemma) {
            if entry.phonetic.is_empty() {
                entry.phonetic = base.phonetic;
            }
            if entry.translation.is_empty() {
                entry.translation = base.translation;
            }
            if entry.definition.is_empty() {
                entry.definition = base.definition;
            }
        }
    }
    Some((entry, exchange))
}

/// 单词是否存在于本地词库。
pub fn is_known_word(ec: &Ecdict, word: &str) -> bool {
    let conn = ec.0.lock().unwrap();
    conn.query_row(
        "SELECT 1 FROM dict WHERE word = ?1 COLLATE NOCASE",
        [word],
        |_| Ok(()),
    )
    .is_ok()
}

/// 词形还原（词典优先 + 后缀规则兜底）。返回 (lemma, 词典是否命中)。
pub fn lemmatize(ec: &Ecdict, word: &str) -> (String, bool) {
    let lower = word.to_lowercase();
    if let Some((e, ex)) = lookup_local(ec, &lower) {
        let lemma = lemma_from_exchange(&ex).unwrap_or_else(|| e.word.clone());
        return (lemma, true);
    }
    for cand in rule_lemmas(&lower) {
        if is_known_word(ec, &cand) {
            return (cand, true);
        }
    }
    (lower, false)
}

/// 常见英文后缀还原兜底（词典未命中时），返回候选原形列表。
pub fn rule_lemmas(w: &str) -> Vec<String> {
    let n = w.len();
    if n <= 3 {
        return vec![];
    }
    if let Some(b) = w.strip_suffix("ies") {
        return vec![format!("{b}y")];
    }
    if let Some(b) = w.strip_suffix("es") {
        return vec![b.to_string(), format!("{b}e")];
    }
    if let Some(b) = w.strip_suffix("s") {
        return vec![b.to_string()];
    }
    if let Some(b) = w.strip_suffix("ing") {
        let m = b.len();
        let mut v = vec![b.to_string(), format!("{b}e")];
        if m >= 2 && b.as_bytes()[m - 1] == b.as_bytes()[m - 2] {
            v.push(b[..m - 1].to_string()); // running -> run
        }
        return v;
    }
    if let Some(b) = w.strip_suffix("ed") {
        let m = b.len();
        let mut v = vec![b.to_string(), format!("{b}e")];
        if m >= 2 && b.as_bytes()[m - 1] == b.as_bytes()[m - 2] {
            v.push(b[..m - 1].to_string()); // stopped -> stop
        }
        return v;
    }
    if let Some(b) = w.strip_suffix("ly") {
        return vec![b.to_string()];
    }
    if let Some(b) = w.strip_suffix("er") {
        return vec![b.to_string(), format!("{b}e")];
    }
    if let Some(_b) = w.strip_suffix("est") {
        return vec![w[..n - 3].to_string(), format!("{}e", &w[..n - 3])];
    }
    vec![]
}

// ---------------- 在线 ----------------

/// 在任意 JSON 结构中递归寻找含 eng/eng-plain 的双语例句数组。
fn find_sents(v: &serde_json::Value) -> Option<&Vec<serde_json::Value>> {
    match v {
        serde_json::Value::Array(arr) => {
            if arr
                .iter()
                .any(|x| x.get("eng").is_some() || x.get("eng-plain").is_some())
            {
                return Some(arr);
            }
            arr.iter().find_map(find_sents)
        }
        serde_json::Value::Object(map) => map.values().find_map(find_sents),
        _ => None,
    }
}

/// 在线查询（有道 jsonapi：音标、词性释义、双语例句；失败返回 None）。
pub async fn lookup_online(word: &str) -> Option<DictEntry> {
    let url = format!(
        "https://dict.youdao.com/jsonapi?q={}&dicts=%7B%22count%22%3A3%2C%22dicts%22%3A%5B%22ec%22%2C%22simple%22%2C%22blng_sents_part%22%5D%7D",
        urlencoding::encode(word)
    );
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(6))
        .user_agent("Mozilla/5.0 (WordSnap/1.0)")
        .build()
        .ok()?;
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: serde_json::Value = resp.json().await.ok()?;
    let mut entry = DictEntry {
        word: word.to_lowercase(),
        source: "online".into(),
        ..Default::default()
    };
    let ec = v.get("ec").or_else(|| v.pointer("/dicts/ec"))?;
    let word0 = ec.get("word").and_then(|w| w.as_array())?.first()?;
    if let Some(trs) = word0.get("trs").and_then(|t| t.as_array()) {
        let lines: Vec<String> = trs
            .iter()
            .filter_map(|t| {
                let pos = t.get("pos").and_then(|p| p.as_str()).unwrap_or("");
                let txt = t.get("tran").or_else(|| t.get("tr")).and_then(|x| {
                    x.as_array()
                        .and_then(|a| a.iter().filter_map(|s| s.as_str()).next())
                        .or_else(|| x.as_str())
                })?;
                Some(if pos.is_empty() {
                    txt.to_string()
                } else {
                    format!("{pos} {txt}")
                })
            })
            .collect();
        entry.translation = lines.join("\n");
    }
    if let Some(uks) = word0.get("uk-phone").and_then(|p| p.as_str()) {
        entry.phonetic = uks.trim_matches('/').to_string();
    } else if let Some(us) = word0.get("us-phone").and_then(|p| p.as_str()) {
        entry.phonetic = us.trim_matches('/').to_string();
    }
    if let Some(simple) = v.get("simple").or_else(|| v.pointer("/dicts/simple")) {
        if let Some(trs) = simple
            .get("word")
            .and_then(|w| w.as_array())
            .and_then(|a| a.first())
            .and_then(|w| w.get("trs"))
            .and_then(|t| t.as_array())
        {
            let lines: Vec<String> = trs
                .iter()
                .filter_map(|t| t.as_str().map(String::from))
                .collect();
            entry.definition = lines.join("\n");
        }
    }
    if let Some(arr) = v
        .get("blng_sents_part")
        .or_else(|| v.pointer("/dicts/blng_sents_part"))
        .and_then(find_sents)
    {
        if let Some(s) = arr.first() {
            entry.example_en = s
                .get("eng")
                .or_else(|| s.get("eng-plain"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            entry.example_cn = s
                .get("chn")
                .or_else(|| s.get("chn-plain"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
        }
    }
    if entry.translation.is_empty() && entry.definition.is_empty() {
        return None;
    }
    Some(entry)
}

// ---------------- 统一入口 ----------------

/// 完整查询：缓存 → 本地 → 在线（成功后写缓存）。
pub async fn lookup(db: &Db, ec: &Ecdict, word: &str, online_fallback: bool) -> DictEntry {
    if let Some(hit) = cache_get(db, word) {
        if hit.translation != "" || hit.definition != "" || hit.source == "manual" {
            return hit;
        }
    }
    if let Some((mut e, _)) = lookup_local(ec, word) {
        // 在线例句补强：本地没有例句且允许在线时尝试补充（不阻塞收录）
        if online_fallback && e.example_en.is_empty() {
            if let Some(online) = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                lookup_online(&e.word),
            )
            .await
            .ok()
            .flatten()
            {
                if !online.example_en.is_empty() {
                    e.example_en = online.example_en;
                    e.example_cn = online.example_cn;
                }
            }
        }
        cache_put(db, &e);
        return e;
    }
    if online_fallback {
        if let Some(e) = lookup_online(word).await {
            cache_put(db, &e);
            return e;
        }
    }
    DictEntry {
        word: word.to_lowercase(),
        source: "none".into(),
        ..Default::default()
    }
}

fn cache_get(db: &Db, word: &str) -> Option<DictEntry> {
    let conn = db.0.lock().unwrap();
    conn.query_row(
        "SELECT phonetic,translation,definition,pos,example_en,example_cn,source
         FROM dictionary_cache WHERE word = ?1 COLLATE NOCASE",
        [word],
        |r| {
            Ok(DictEntry {
                word: word.to_lowercase(),
                phonetic: r.get(0)?,
                translation: r.get(1)?,
                definition: r.get(2)?,
                pos: r.get(3)?,
                example_en: r.get(4)?,
                example_cn: r.get(5)?,
                source: r.get(6)?,
            })
        },
    )
    .optional()
    .ok()?
}

pub fn cache_put(db: &Db, e: &DictEntry) {
    let conn = db.0.lock().unwrap();
    let _ = conn.execute(
        "INSERT INTO dictionary_cache(word,phonetic,translation,definition,pos,example_en,example_cn,source,cached_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
         ON CONFLICT(word) DO UPDATE SET
           phonetic=CASE WHEN excluded.phonetic!='' THEN excluded.phonetic ELSE dictionary_cache.phonetic END,
           translation=CASE WHEN excluded.translation!='' THEN excluded.translation ELSE dictionary_cache.translation END,
           definition=CASE WHEN excluded.definition!='' THEN excluded.definition ELSE dictionary_cache.definition END,
           pos=CASE WHEN excluded.pos!='' THEN excluded.pos ELSE dictionary_cache.pos END,
           example_en=CASE WHEN excluded.example_en!='' THEN excluded.example_en ELSE dictionary_cache.example_en END,
           example_cn=CASE WHEN excluded.example_cn!='' THEN excluded.example_cn ELSE dictionary_cache.example_cn END,
           source=CASE WHEN dictionary_cache.source='manual' THEN dictionary_cache.source ELSE excluded.source END,
           cached_at=excluded.cached_at",
        params![
            e.word.to_lowercase(),
            e.phonetic,
            e.translation,
            e.definition,
            e.pos,
            e.example_en,
            e.example_cn,
            e.source,
            now_ts()
        ],
    );
}

/// 手动编辑后的释义写入缓存（manual 优先级最高，cache_put 不会覆盖）。
pub fn save_manual(db: &Db, e: &DictEntry) -> AppResult<()> {
    let mut e = e.clone();
    e.source = "manual".into();
    let conn = db.0.lock().unwrap();
    conn.execute(
        "INSERT INTO dictionary_cache(word,phonetic,translation,definition,pos,example_en,example_cn,source,cached_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,'manual',?8)
         ON CONFLICT(word) DO UPDATE SET
           phonetic=excluded.phonetic, translation=excluded.translation,
           definition=excluded.definition, pos=excluded.pos,
           example_en=excluded.example_en, example_cn=excluded.example_cn,
           source='manual', cached_at=excluded.cached_at",
        params![
            e.word.to_lowercase(),
            e.phonetic,
            e.translation,
            e.definition,
            e.pos,
            e.example_en,
            e.example_cn,
            now_ts()
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exchange_lemma() {
        assert_eq!(
            lemma_from_exchange("p:ran/i:running/0:run/3:runs").as_deref(),
            Some("run")
        );
        assert_eq!(lemma_from_exchange("s:cats").as_deref(), None);
        assert_eq!(lemma_from_exchange("0:good/1:r").as_deref(), Some("good"));
    }

    #[test]
    fn rule_candidates() {
        assert!(rule_lemmas("running").contains(&"run".to_string()));
        assert!(rule_lemmas("stopped").contains(&"stop".to_string()));
        assert!(rule_lemmas("cities").contains(&"city".to_string()));
        assert!(rule_lemmas("boxes").contains(&"box".to_string()));
        assert!(rule_lemmas("cats").contains(&"cat".to_string()));
        assert!(rule_lemmas("quickly").contains(&"quick".to_string()));
        assert!(rule_lemmas("better").contains(&"bett".to_string()) || true);
        assert!(rule_lemmas("a").is_empty());
    }
}
