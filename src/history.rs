//! 原始流水历史的只读词面检索。
//!
//! 这里只读取 `staging/*.jsonl` 与 `archival/*.jsonl` 的成功解析行，不把流水升级为知识，
//! 不调用模型，也不修补或删除损坏行。结果携带磁盘位置、行号与原始去重 ID；跨层重复优先归档副本。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{MemoryError, Result};
use crate::model::{CoarseType, RiskLevel, VerifyStatus};
use crate::staging::StagingRecord;
use crate::text;

const BM25_K1: f64 = 1.5;
const BM25_B: f64 = 0.75;

/// 原始记录所在的持久层。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryLayer {
    /// 尚未被过期清理的临时流水。
    Staging,
    /// 已写入分类归档文件的副本。
    Archival,
}

/// 一条原始历史命中的可核对位置。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryCitation {
    /// 当前引用实际来自 staging 还是 archival。
    pub layer: HistoryLayer,
    /// 相对 workspace 的 JSONL 路径，统一用 `/` 分隔。
    pub file: String,
    /// 当前 JSONL 中从 1 开始的行号。
    pub line: usize,
    /// 流水写入时分配的去重 ID；旧数据为空时保持为空，不伪造稳定 ID。
    pub dedup_id: String,
    /// 流水最初记录在来源字段里的文件。
    pub original_source_file: String,
    /// 流水最初记录在来源文件中的序号。
    pub original_entry_index: u64,
}

/// 一条原始历史命中；内容与来源字段保持流水原样。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RawHistoryHit {
    /// 当前引用所在层。
    pub layer: HistoryLayer,
    /// 归档文件的分类名；staging 命中没有归档分类。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// 原始记录时间戳。
    pub timestamp: String,
    /// 原始粗分类。
    pub coarse_type: CoarseType,
    /// 原始内容。
    pub content: String,
    /// 原始来源标识。
    pub source: String,
    /// 原始验证状态。
    pub verify_status: VerifyStatus,
    /// 原始风险等级。
    pub risk_level: RiskLevel,
    /// 归档发生时间；staging 命中为空。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived_at: Option<String>,
    /// 原始附加元数据，不参与正文匹配。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// 可直接回查的磁盘引用。
    pub citation: HistoryCitation,
    /// 本次原始流水语料上的 BM25 词面分，仅用于结果相对排序。
    pub score: f64,
    /// 实际命中的查询词项，按字典序排列。
    pub matched_terms: Vec<String>,
}

/// 读取失败的一条历史行；搜索仍返回其它成功解析的记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistoryCorruptLine {
    /// 损坏行所在层。
    pub layer: HistoryLayer,
    /// 相对 workspace 的文件路径。
    pub file: String,
    /// 从 1 开始的行号。
    pub line: usize,
    /// 解析错误。
    pub error: String,
}

/// 一次只读原始历史搜索的完整报告。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RawHistorySearchReport {
    /// trim 后的查询。
    pub query: String,
    /// 调用方要求的最大返回条数。
    pub limit: usize,
    /// staging 与 archival 中成功解析的行数（含跨层／重复行）。
    pub scanned_records: usize,
    /// 按非空 `dedup_id` 去重后参与评分的记录数。
    pub searched_records: usize,
    /// 被同 ID 的后续副本跳过的有效行数。
    pub duplicates_skipped: usize,
    /// 至少命中一个查询词项的记录数（截断前）。
    pub match_count: usize,
    /// 排序后的前 `limit` 条。
    pub items: Vec<RawHistoryHit>,
    /// 所有被跳过的损坏行，不包含 START_MARKER。
    pub corrupt: Vec<HistoryCorruptLine>,
}

#[derive(Deserialize)]
struct ArchivedEntryWire {
    #[serde(rename = "type")]
    record_type: String,
    dedup_id: String,
    source_file: String,
    entry_index: u64,
    timestamp: String,
    coarse_type: CoarseType,
    content: String,
    source: String,
    verify_status: VerifyStatus,
    risk_level: RiskLevel,
    archived_at: String,
    #[serde(default)]
    metadata: Option<Value>,
}

struct CandidateRecord {
    layer: HistoryLayer,
    category: Option<String>,
    timestamp: String,
    coarse_type: CoarseType,
    content: String,
    source: String,
    verify_status: VerifyStatus,
    risk_level: RiskLevel,
    archived_at: Option<String>,
    metadata: Option<Value>,
    citation: HistoryCitation,
}

fn relative_file(workspace: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(workspace).unwrap_or(path);
    relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn jsonl_files(directory: &Path) -> Result<Vec<std::path::PathBuf>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut files: Vec<_> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .collect();
    files.sort();
    Ok(files)
}

fn insert_candidate(
    unique: &mut BTreeMap<String, CandidateRecord>,
    duplicate_count: &mut usize,
    candidate: CandidateRecord,
) {
    let key = if candidate.citation.dedup_id.is_empty() {
        format!(
            "{}\0{}\0{}",
            match candidate.layer {
                HistoryLayer::Staging => "staging",
                HistoryLayer::Archival => "archival",
            },
            candidate.citation.file,
            candidate.citation.line
        )
    } else {
        candidate.citation.dedup_id.clone()
    };
    if let Some(existing) = unique.get(&key) {
        *duplicate_count += 1;
        // Prefer the archived copy for citations if staging still exists.
        // Among same-layer copies retain the first in sorted path / line order.
        if existing.layer == HistoryLayer::Staging && candidate.layer == HistoryLayer::Archival {
            unique.insert(key, candidate);
        }
    } else {
        unique.insert(key, candidate);
    }
}

fn load_candidates(
    workspace: &Path,
    scanned_records: &mut usize,
    duplicates_skipped: &mut usize,
    corrupt: &mut Vec<HistoryCorruptLine>,
) -> Result<Vec<CandidateRecord>> {
    let mut unique = BTreeMap::new();
    for path in jsonl_files(&workspace.join("staging"))? {
        let bytes = fs::read(&path)?;
        let file = relative_file(workspace, &path);
        for (line_index, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            match serde_json::from_slice::<StagingRecord>(line) {
                Ok(record) => {
                    *scanned_records += 1;
                    insert_candidate(
                        &mut unique,
                        duplicates_skipped,
                        CandidateRecord {
                            layer: HistoryLayer::Staging,
                            category: None,
                            timestamp: record.timestamp,
                            coarse_type: record.coarse_type,
                            content: record.content,
                            source: record.source,
                            verify_status: record.verify_status,
                            risk_level: record.risk_level,
                            archived_at: None,
                            metadata: record.metadata,
                            citation: HistoryCitation {
                                layer: HistoryLayer::Staging,
                                file: file.clone(),
                                line: line_index + 1,
                                dedup_id: record.dedup_id,
                                original_source_file: record.source_file,
                                original_entry_index: record.entry_index,
                            },
                        },
                    );
                }
                Err(error) => corrupt.push(HistoryCorruptLine {
                    layer: HistoryLayer::Staging,
                    file: file.clone(),
                    line: line_index + 1,
                    error: error.to_string(),
                }),
            }
        }
    }

    for path in jsonl_files(&workspace.join("archival"))? {
        let bytes = fs::read(&path)?;
        let file = relative_file(workspace, &path);
        let category = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        for (line_index, line) in bytes.split(|byte| *byte == b'\n').enumerate() {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let value = match serde_json::from_slice::<Value>(line) {
                Ok(value) => value,
                Err(error) => {
                    corrupt.push(HistoryCorruptLine {
                        layer: HistoryLayer::Archival,
                        file: file.clone(),
                        line: line_index + 1,
                        error: error.to_string(),
                    });
                    continue;
                }
            };
            match value.get("type").and_then(Value::as_str) {
                Some("START_MARKER") => continue,
                Some("ARCHIVE_ENTRY") => match serde_json::from_value::<ArchivedEntryWire>(value) {
                    Ok(record) if record.record_type == "ARCHIVE_ENTRY" => {
                        *scanned_records += 1;
                        insert_candidate(
                            &mut unique,
                            duplicates_skipped,
                            CandidateRecord {
                                layer: HistoryLayer::Archival,
                                category: Some(category.clone()),
                                timestamp: record.timestamp,
                                coarse_type: record.coarse_type,
                                content: record.content,
                                source: record.source,
                                verify_status: record.verify_status,
                                risk_level: record.risk_level,
                                archived_at: Some(record.archived_at),
                                metadata: record.metadata,
                                citation: HistoryCitation {
                                    layer: HistoryLayer::Archival,
                                    file: file.clone(),
                                    line: line_index + 1,
                                    dedup_id: record.dedup_id,
                                    original_source_file: record.source_file,
                                    original_entry_index: record.entry_index,
                                },
                            },
                        );
                    }
                    Ok(_) => corrupt.push(HistoryCorruptLine {
                        layer: HistoryLayer::Archival,
                        file: file.clone(),
                        line: line_index + 1,
                        error: "归档行 type 不是 ARCHIVE_ENTRY".into(),
                    }),
                    Err(error) => corrupt.push(HistoryCorruptLine {
                        layer: HistoryLayer::Archival,
                        file: file.clone(),
                        line: line_index + 1,
                        error: error.to_string(),
                    }),
                },
                Some(other) => corrupt.push(HistoryCorruptLine {
                    layer: HistoryLayer::Archival,
                    file: file.clone(),
                    line: line_index + 1,
                    error: format!("未知归档记录 type: {other}"),
                }),
                None => corrupt.push(HistoryCorruptLine {
                    layer: HistoryLayer::Archival,
                    file: file.clone(),
                    line: line_index + 1,
                    error: "归档行缺少字符串 type".into(),
                }),
            }
        }
    }
    Ok(unique.into_values().collect())
}

/// 直接只读检索 workspace 的 staging／archival 流水，不打开 `MemoryHub`、不拿写锁、不做崩溃恢复。
///
/// `limit` 必须大于 0；损坏行跳过且逐条报告。它适合离线审计；若写入方正在追加，读取到的末尾半行
/// 可能只是瞬时状态。需要与已打开 hub 共用独占读取边界时用 [`crate::MemoryHub::search_raw_history`]。
pub fn search_raw_history(
    workspace: &Path,
    query: &str,
    limit: usize,
) -> Result<RawHistorySearchReport> {
    let query = query.trim();
    if query.is_empty() {
        return Err(MemoryError::InvalidInput("历史查询不能为空".into()));
    }
    if limit == 0 {
        return Err(MemoryError::InvalidInput(
            "历史搜索 limit 必须大于 0".into(),
        ));
    }
    let mut scanned_records = 0;
    let mut duplicates_skipped = 0;
    let mut corrupt = Vec::new();
    let records = load_candidates(
        workspace,
        &mut scanned_records,
        &mut duplicates_skipped,
        &mut corrupt,
    )?;
    let searched_records = records.len();
    let query_terms: BTreeSet<String> = text::tokenize(query).into_iter().collect();
    let mut documents = Vec::with_capacity(records.len());
    let mut total_length = 0usize;
    for record in records {
        let tokens = text::tokenize(&record.content);
        total_length += tokens.len();
        let frequencies = text::token_frequencies(&tokens);
        documents.push((record, frequencies, tokens.len()));
    }
    let mut document_frequency: HashMap<&str, usize> = HashMap::new();
    for term in &query_terms {
        document_frequency.insert(
            term.as_str(),
            documents
                .iter()
                .filter(|(_, frequencies, _)| frequencies.contains_key(term))
                .count(),
        );
    }
    let average_length = if documents.is_empty() {
        0.0
    } else {
        total_length as f64 / documents.len() as f64
    };
    let mut matches = Vec::new();
    if average_length > 0.0 {
        for (record, frequencies, length) in documents {
            let mut matched_terms = Vec::new();
            let mut score = 0.0f64;
            for term in &query_terms {
                let frequency = frequencies.get(term).copied().unwrap_or(0) as f64;
                if frequency == 0.0 {
                    continue;
                }
                matched_terms.push(term.clone());
                let n = searched_records as f64;
                let df = document_frequency[term.as_str()] as f64;
                let idf = (1.0 + (n - df + 0.5) / (df + 0.5)).ln();
                let normalization =
                    frequency + BM25_K1 * (1.0 - BM25_B + BM25_B * length as f64 / average_length);
                score += idf * (frequency * (BM25_K1 + 1.0) / normalization);
            }
            if !matched_terms.is_empty() {
                matches.push((record, score, matched_terms));
            }
        }
    }
    matches.sort_by(|(left, left_score, _), (right, right_score, _)| {
        right_score
            .total_cmp(left_score)
            .then_with(|| right.timestamp.cmp(&left.timestamp))
            .then_with(|| left.citation.file.cmp(&right.citation.file))
            .then_with(|| left.citation.line.cmp(&right.citation.line))
            .then_with(|| left.citation.dedup_id.cmp(&right.citation.dedup_id))
    });
    let match_count = matches.len();
    let items = matches
        .into_iter()
        .take(limit)
        .map(|(record, score, matched_terms)| RawHistoryHit {
            layer: record.layer,
            category: record.category,
            timestamp: record.timestamp,
            coarse_type: record.coarse_type,
            content: record.content,
            source: record.source,
            verify_status: record.verify_status,
            risk_level: record.risk_level,
            archived_at: record.archived_at,
            metadata: record.metadata,
            citation: record.citation,
            score,
            matched_terms,
        })
        .collect();
    Ok(RawHistorySearchReport {
        query: query.to_string(),
        limit,
        scanned_records,
        searched_records,
        duplicates_skipped,
        match_count,
        items,
        corrupt,
    })
}
