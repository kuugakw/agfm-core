//! 文本处理：NFKC 归一化、中英文混合分词、哈希向量、余弦相似度、Jaccard 相似度与摘要片段。
//!
//! 分词完全离线、确定、无第三方词典依赖：
//! - ASCII / 其他字母语言按“连续字母数字（可含 `.`）”切词并转小写；
//! - CJK 连续片段同时产出单字与相邻双字（bigram）token，兼顾单字查询与词组精度。

use std::collections::{HashMap, HashSet};

use unicode_normalization::UnicodeNormalization;

/// 本地哈希向量的维度。
pub const VECTOR_DIM: usize = 128;

/// 是否属于需要按“单字 + 双字”切分的 CJK / 日韩文字字符。
fn is_cjk_like(ch: char) -> bool {
    let code = ch as u32;
    matches!(
        code,
        0x3400..=0x4DBF      // CJK Extension A
            | 0x4E00..=0x9FFF  // CJK Unified Ideographs
            | 0xF900..=0xFAFF  // CJK Compatibility Ideographs
            | 0x3040..=0x30FF  // Hiragana + Katakana
            | 0xAC00..=0xD7AF  // Hangul syllables
            | 0x20000..=0x2A6DF // CJK Extension B
    )
}

/// NFKC 归一化并转小写。
///
/// 全角数字 / 标点会折叠成半角；“Hello” 与 “Ｈｅｌｌｏ” 归一化后一致。
pub fn normalize_text(text: &str) -> String {
    text.nfkc().collect::<String>().to_lowercase()
}

/// 用于“是否完全相同”判断的规范化文本：NFKC、小写、压缩空白。
pub fn canonical_text(text: &str) -> String {
    normalize_text(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn flush_word(word: &mut String, tokens: &mut Vec<String>) {
    let trimmed = word.trim_matches('.');
    if !trimmed.is_empty() {
        tokens.push(trimmed.to_string());
    }
    word.clear();
}

fn flush_cjk(run: &mut Vec<char>, tokens: &mut Vec<String>) {
    if run.is_empty() {
        return;
    }
    if run.len() == 1 {
        tokens.push(run[0].to_string());
    } else {
        for ch in run.iter() {
            tokens.push(ch.to_string());
        }
        for pair in run.windows(2) {
            tokens.push(pair.iter().collect::<String>());
        }
    }
    run.clear();
}

/// 将文本切成检索 token 列表。
pub fn tokenize(text: &str) -> Vec<String> {
    let normalized = normalize_text(text);
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut cjk_run: Vec<char> = Vec::new();
    for ch in normalized.chars() {
        if is_cjk_like(ch) {
            flush_word(&mut word, &mut tokens);
            cjk_run.push(ch);
        } else if ch.is_alphanumeric() || ch == '.' {
            flush_cjk(&mut cjk_run, &mut tokens);
            word.push(ch);
        } else {
            flush_word(&mut word, &mut tokens);
            flush_cjk(&mut cjk_run, &mut tokens);
        }
    }
    flush_word(&mut word, &mut tokens);
    flush_cjk(&mut cjk_run, &mut tokens);
    tokens
}

/// token 列表的词频表。
pub fn token_frequencies(tokens: &[String]) -> HashMap<String, u32> {
    let mut freq = HashMap::new();
    for token in tokens {
        *freq.entry(token.clone()).or_insert(0) += 1;
    }
    freq
}

/// 用 hashing trick 把 token 序列映射成 L2 归一化的 TF 向量。
///
/// 使用 CRC32 稳定哈希，同一段文本在任何进程、任何平台都得到同一个向量。
/// 本质是词袋哈希向量，**不是**语义 embedding。
pub fn hashed_vector(tokens: &[String], dim: usize) -> Vec<f32> {
    let dim = dim.max(1);
    let mut vector = vec![0.0f32; dim];
    for token in tokens {
        let index = crc32fast::hash(token.as_bytes()) as usize % dim;
        vector[index] += 1.0;
    }
    let norm = vector
        .iter()
        .map(|value| (*value as f64) * (*value as f64))
        .sum::<f64>()
        .sqrt();
    if norm > 0.0 {
        for value in &mut vector {
            *value = ((*value as f64) / norm) as f32;
        }
    }
    vector
}

/// 文本的本地哈希向量。
pub fn text_vector(text: &str) -> Vec<f32> {
    hashed_vector(&tokenize(text), VECTOR_DIM)
}

/// 余弦相似度。
///
/// 只比较相同维度的向量；长度不同或任一为空返回 `0.0`。调用方需要区分“不相似”
/// 与“输入非法”时，应先校验向量维度并返回明确错误，而不是比较部分维度。
pub fn cosine(a: &[f32], b: &[f32]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let len = a.len();
    let mut dot = 0.0f64;
    let mut norm_a = 0.0f64;
    let mut norm_b = 0.0f64;
    for index in 0..len {
        let x = a[index] as f64;
        let y = b[index] as f64;
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    dot / (norm_a.sqrt() * norm_b.sqrt())
}

/// 两个 token 集合的 Jaccard 相似度；空集返回 `0.0`。
pub fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 0.0;
    }
    let intersection = a.iter().filter(|token| b.contains(*token)).count();
    let union = a.len() + b.len() - intersection;
    if union == 0 {
        0.0
    } else {
        intersection as f64 / union as f64
    }
}

/// 文本的 token 集合。
pub fn token_set(text: &str) -> HashSet<String> {
    tokenize(text).into_iter().collect()
}

/// 从文本中截取一段围绕命中词的摘要片段（按字符数截断）。
pub fn snippet(text: &str, query_tokens: &[String], max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    if max_chars == 0 {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    // 必须对整串做与索引完全相同的规范化；NFKC 与小写都不是字符局部操作
    // （e + 组合尖音符会合成 é；某些字符小写后会扩张码点数）。
    let lower = normalize_text(text);
    // 先尝试更长的 token（中文 bigram / 完整英文词），避免常见的单字把窗口拉偏
    let mut ordered: Vec<&String> = query_tokens.iter().collect();
    ordered.sort_by_key(|token| std::cmp::Reverse(token.chars().count()));
    let mut anchor_char: Option<usize> = None;
    for token in ordered {
        if token.is_empty() {
            continue;
        }
        if let Some(byte_pos) = lower.find(token.as_str()) {
            let normalized_char = lower[..byte_pos].chars().count();
            // 用原文前缀规范化后的字符数做二分，找到包含该规范化字符的原文字符。
            // 规范化前缀的字符数随前缀增长单调不减，因此无需逐字符近似 NFKC。
            let mut low = 0usize;
            let mut high = chars.len();
            while low < high {
                let mid = (low + high) / 2;
                let prefix: String = chars[..=mid].iter().collect();
                if normalize_text(&prefix).chars().count() > normalized_char {
                    high = mid;
                } else {
                    low = mid + 1;
                }
            }
            anchor_char = Some(low.min(chars.len() - 1));
            break;
        }
    }
    let start = match anchor_char {
        Some(pos) => {
            let lead = max_chars / 3;
            pos.saturating_sub(lead).min(count - max_chars)
        }
        None => 0,
    };
    let end = (start + max_chars).min(count);
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(chars[start..end].iter());
    if end < count {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_ascii_words_lowercase_and_numbers() {
        let tokens = tokenize("Player HP is 100. Retry.Timeout");
        assert!(tokens.contains(&"player".to_string()));
        assert!(tokens.contains(&"100".to_string()));
        assert!(tokens.contains(&"retry.timeout".to_string()));
        assert!(!tokens.iter().any(|token| token == "Player"));
    }

    #[test]
    fn tokenizes_cjk_as_unigrams_and_bigrams_separated_by_punctuation() {
        let tokens = tokenize("超时怎么处理？");
        assert!(tokens.contains(&"超".to_string()));
        assert!(tokens.contains(&"超时".to_string()));
        assert!(tokens.contains(&"处理".to_string()));
        // 标点把 CJK 连续片段隔开，不会跨标点产生 bigram
        let separated = tokenize("超时，怎么处理？");
        assert!(!separated.contains(&"时怎".to_string()));
        assert!(separated.contains(&"超时".to_string()));
        assert!(separated.contains(&"怎么".to_string()));
        let mixed = tokenize("玩家HP上限100");
        assert!(mixed.contains(&"玩家".to_string()));
        assert!(mixed.contains(&"hp".to_string()));
        assert!(mixed.contains(&"100".to_string()));
    }

    #[test]
    fn nfkc_normalizes_fullwidth_characters() {
        assert_eq!(normalize_text("ＡＢＣ　１２３"), "abc 123");
        assert_eq!(tokenize("ＡＢＣ１２３"), tokenize("abc123"));
    }

    #[test]
    fn vectors_are_normalized_and_stable() {
        let v = text_vector("超时处理 timeout");
        let norm: f64 = v
            .iter()
            .map(|x| (*x as f64) * (*x as f64))
            .sum::<f64>()
            .sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
        assert_eq!(v, text_vector("超时处理 timeout"));
        assert!(cosine(&v, &v) > 0.999);
        assert_eq!(cosine(&v, &vec![0.0; VECTOR_DIM]), 0.0);
    }

    #[test]
    fn cosine_rejects_different_dimensions() {
        assert_eq!(cosine(&[1.0, 0.0], &[1.0, 0.0, 5.0]), 0.0);
        assert_eq!(cosine(&[], &[1.0]), 0.0);
    }

    #[test]
    fn jaccard_handles_empty_and_identical_sets() {
        let a: HashSet<String> = ["a", "b"].into_iter().map(String::from).collect();
        let b: HashSet<String> = ["b", "c"].into_iter().map(String::from).collect();
        assert!((jaccard(&a, &b) - 1.0 / 3.0).abs() < 1e-9);
        assert_eq!(jaccard(&a, &a), 1.0);
        assert_eq!(jaccard(&HashSet::new(), &HashSet::new()), 0.0);
    }

    #[test]
    fn similar_sentences_score_higher_than_unrelated() {
        let base = token_set("玩家的 HP 上限是 100");
        let similar = token_set("玩家的 HP 上限是 200");
        let unrelated = token_set("今天天气很好");
        assert!(jaccard(&base, &similar) > jaccard(&base, &unrelated));
    }

    #[test]
    fn snippet_centers_on_match_and_marks_ellipsis() {
        let text = format!("{}关键命中{}", "前".repeat(100), "后".repeat(100));
        let out = snippet(&text, &["关键".to_string()], 60);
        assert!(out.contains("关键"));
        assert!(out.starts_with('…'));
        assert!(out.ends_with('…'));
        assert!(out.chars().count() <= 62);
        assert_eq!(snippet("短文本", &[], 60), "短文本");
    }
}
