//! OCR 文本处理：分词、清洗、词形还原、词典验证，产出单词候选。
use crate::dict::{self, Ecdict};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WordCandidate {
    pub raw: String,   // 原始词形（保留大小写）
    pub lemma: String, // 词典还原后的原形
    pub known: bool,   // 本地词典是否命中（false 表示可能是专有名词/拼写错误，交用户确认）
    pub count: usize,  // 在选区文本中出现次数
}

/// 把一行文本切成 token：以「非 ASCII 字母且非撇号」为边界（数字、标点、中文均切断）。
fn tokenize(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in line.chars() {
        if ch.is_ascii_alphabetic() || ch == '\'' {
            cur.push(ch);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 清理单个 token：去首尾撇号，长度>=2 个字母才有效。
fn clean_token(t: &str) -> Option<String> {
    let core = t.trim_matches('\'');
    if core.is_empty() || core.chars().filter(|c| c.is_ascii_alphabetic()).count() < 2 {
        return None;
    }
    if core.len() > 24 {
        return None; // 乱码
    }
    Some(core.to_string())
}

/// 全大写缩写（USA / API），词典常不收录，交由用户判断。
fn is_all_caps(t: &str) -> bool {
    let letters: Vec<char> = t.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase())
}

/// 从文本行提取单词候选（按原形去重，统计出现次数）。
/// known_only=true 时只保留词典命中或全大写缩写。
pub fn extract_words(lines: &[String], ec: &Ecdict, known_only: bool) -> Vec<WordCandidate> {
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, WordCandidate> = HashMap::new();

    for line in lines {
        for tok in tokenize(line) {
            let Some(core) = clean_token(&tok) else { continue };
            let key = core.to_lowercase();
            let (lemma, hit) = dict::lemmatize(ec, &core);
            if known_only && !hit && !is_all_caps(&core) {
                continue;
            }
            match map.get_mut(&key) {
                Some(c) => c.count += 1,
                None => {
                    map.insert(
                        key.clone(),
                        WordCandidate { raw: core, lemma, known: hit, count: 1 },
                    );
                    order.push(key);
                }
            }
        }
    }

    let mut out: Vec<WordCandidate> = order.into_iter().filter_map(|k| map.remove(&k)).collect();
    out.sort_by(|a, b| {
        b.known
            .cmp(&a.known)
            .then(b.count.cmp(&a.count))
            .then(a.lemma.cmp(&b.lemma))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_splits_on_punct_and_digits() {
        assert_eq!(tokenize("hello, world!"), vec!["hello", "world"]);
        assert_eq!(tokenize("don't stop"), vec!["don't", "stop"]);
        assert_eq!(tokenize("word2word"), vec!["word", "word"]);
        assert_eq!(tokenize("中文 mixed 词 english"), vec!["mixed", "english"]);
        assert_eq!(tokenize("3.14"), Vec::<String>::new());
        assert_eq!(tokenize("'quoted'"), vec!["'quoted'"]);
    }

    #[test]
    fn clean_rejects_short_and_long() {
        assert_eq!(clean_token("'a'").as_deref(), None);
        assert_eq!(clean_token("ok").as_deref(), Some("ok"));
        assert_eq!(clean_token("'twice''").as_deref(), Some("twice"));
        assert_eq!(clean_token(&"a".repeat(30)).as_deref(), None);
    }

    #[test]
    fn all_caps_detect() {
        assert!(is_all_caps("USA"));
        assert!(is_all_caps("API"));
        assert!(!is_all_caps("Hello"));
        assert!(!is_all_caps("A"));
    }
}
