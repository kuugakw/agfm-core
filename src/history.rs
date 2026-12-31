//! 原始流水历史的只读词面检索。
//!
//! 这里只读取 `staging/*.jsonl` 与 `archival/*.jsonl` 的成功解析行，不把流水升级为知识，
//! 不调用模型，也不修补或删除损坏行。结果携带磁盘位置、行号与原始去重 ID；跨层重复优先归档副本。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{MemoryError, Result};
use crate::model::{CoarseType, RiskLevel, VerifyStatus};
use crate::staging::StagingRecord;
use crate::text;

const BM25_K1: f64 = 1.5;
const BM25_B: f64 = 0.75;
/// 默认最多实际读取的历史日志字节数（不是结果条数）。
pub const DEFAULT_HISTORY_SCAN_BYTES: usize = 32 * 1024 * 1024;
/// 默认最多检查的非空历史行数（含损坏、重复与 marker）。
pub const DEFAULT_HISTORY_MAX_RECORDS: usize = 50_000;

/// 原始历史扫描的硬预算。`limit` 只限制结果，下面两个预算限制实际读取与解析量。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RawHistorySearchOptions {
    /// 最多返回的命中条数，必须大于 0。
    pub limit: usize,
    /// 单次查询最多读取的原始 JSONL 字节数，必须大于 0。
    pub max_scan_bytes: usize,
    /// 单次查询最多检查的非空历史行数（含有效、重复、损坏行与归档 marker），必须大于 0。
    /// 这也限制 `corrupt` 列表长度，避免大量坏行绕过内存边界。
    pub max_records: usize,
}

impl RawHistorySearchOptions {
    /// 使用默认 32 MiB 扫描字节预算与 50,000 条历史行检查预算。
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            max_scan_bytes: DEFAULT_HISTORY_SCAN_BYTES,
            max_records: DEFAULT_HISTORY_MAX_RECORDS,
        }
    }

    /// 覆盖扫描字节预算。
    pub fn with_max_scan_bytes(mut self, bytes: usize) -> Self {
        self.max_scan_bytes = bytes;
        self
    }

    /// 覆盖非空历史行检查预算。
    pub fn with_max_records(mut self, records: usize) -> Self {
        self.max_records = records;
        self
    }
}

/// 扫描为何提前停止；只要存在该值，命中与计数就只描述已读前缀。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryScanIncomplete {
    /// 达到原始字节预算；正在读取的文件可能还有未读内容。
    ByteBudget,
    /// 下一条非空历史行会超过记录预算；它和之后的历史没有参与搜索／损坏校验。
    RecordBudget,
}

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
    /// 本次扫描的字节预算。
    pub max_scan_bytes: usize,
    /// 本次扫描的非空历史行检查预算（不是只统计成功解析的记录）。
    pub max_records: usize,
    /// 实际读取的原始 JSONL 字节数（含被预算截开而未解析的半行）。
    pub bytes_read: usize,
    /// 实际检查的非空历史行数（含有效、重复、损坏行与归档 marker）。
    pub examined_lines: usize,
    /// 是否读到所有日志的末尾；false 时下方命中只是已扫描前缀的结果。
    pub scan_complete: bool,
    /// 提前停止的原因；完整扫描时为空。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incomplete_reason: Option<HistoryScanIncomplete>,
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

fn read_bounded(path: &Path, remaining: &mut usize) -> Result<(Vec<u8>, bool)> {
    let length = fs::metadata(path)?.len();
    let mut bytes = Vec::new();
    File::open(path)?
        .take(*remaining as u64)
        .read_to_end(&mut bytes)?;
    *remaining -= bytes.len();
    let truncated = length > bytes.len() as u64;
    Ok((bytes, truncated))
}

fn bounded_complete_lines(bytes: &[u8], truncated: bool) -> &[u8] {
    if truncated && bytes.last().is_some_and(|byte| *byte != b'\n') {
        match bytes.iter().rposition(|byte| *byte == b'\n') {
            Some(last_newline) => &bytes[..last_newline + 1],
            None => &[],
        }
    } else {
        bytes
    }
}

#[derive(Default)]
struct HistoryLoadStats {
    scanned_records: usize,
    duplicates_skipped: usize,
    corrupt: Vec<HistoryCorruptLine>,
    bytes_read: usize,
    examined_lines: usize,
}

fn load_candidates(
    workspace: &Path,
    max_scan_bytes: usize,
    max_records: usize,
) -> Result<(
    Vec<CandidateRecord>,
    HistoryLoadStats,
    Option<HistoryScanIncomplete>,
)> {
    let mut unique = BTreeMap::new();
    let mut stats = HistoryLoadStats::default();
    let mut remaining = max_scan_bytes;
    let mut stop_reason = None;
    'layers: for layer in [HistoryLayer::Staging, HistoryLayer::Archival] {
        let directory = match layer {
            HistoryLayer::Staging => "staging",
            HistoryLayer::Archival => "archival",
        };
        for path in jsonl_files(&workspace.join(directory))? {
            let (bytes, truncated) = read_bounded(&path, &mut remaining)?;
            stats.bytes_read += bytes.len();
            let complete = bounded_complete_lines(&bytes, truncated);
            let file = relative_file(workspace, &path);
            if layer == HistoryLayer::Staging {
                for (line_index, line) in complete.split(|byte| *byte == b'\n').enumerate() {
                    if line.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    if stats.examined_lines >= max_records {
                        stop_reason = Some(HistoryScanIncomplete::RecordBudget);
                        break;
                    }
                    stats.examined_lines += 1;
                    match serde_json::from_slice::<StagingRecord>(line) {
                        Ok(record) => {
                            stats.scanned_records += 1;
                            insert_candidate(
                                &mut unique,
                                &mut stats.duplicates_skipped,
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
                        Err(error) => stats.corrupt.push(HistoryCorruptLine {
                            layer: HistoryLayer::Staging,
                            file: file.clone(),
                            line: line_index + 1,
                            error: error.to_string(),
                        }),
                    }
                }
            } else {
                let category = path
                    .file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_default();
                for (line_index, line) in complete.split(|byte| *byte == b'\n').enumerate() {
                    if line.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    if stats.examined_lines >= max_records {
                        stop_reason = Some(HistoryScanIncomplete::RecordBudget);
                        break;
                    }
                    stats.examined_lines += 1;
                    let value = match serde_json::from_slice::<Value>(line) {
                        Ok(value) => value,
                        Err(error) => {
                            stats.corrupt.push(HistoryCorruptLine {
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
                        Some("ARCHIVE_ENTRY") => {
                            match serde_json::from_value::<ArchivedEntryWire>(value) {
                                Ok(record) if record.record_type == "ARCHIVE_ENTRY" => {
                                    stats.scanned_records += 1;
                                    insert_candidate(
                                        &mut unique,
                                        &mut stats.duplicates_skipped,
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
                                Ok(_) => stats.corrupt.push(HistoryCorruptLine {
                                    layer: HistoryLayer::Archival,
                                    file: file.clone(),
                                    line: line_index + 1,
                                    error: "归档行 type 不是 ARCHIVE_ENTRY".into(),
                                }),
                                Err(error) => stats.corrupt.push(HistoryCorruptLine {
                                    layer: HistoryLayer::Archival,
                                    file: file.clone(),
                                    line: line_index + 1,
                                    error: error.to_string(),
                                }),
                            }
                        }
                        Some(other) => stats.corrupt.push(HistoryCorruptLine {
                            layer: HistoryLayer::Archival,
                            file: file.clone(),
                            line: line_index + 1,
                            error: format!("未知归档记录 type: {other}"),
                        }),
                        None => stats.corrupt.push(HistoryCorruptLine {
                            layer: HistoryLayer::Archival,
                            file: file.clone(),
                            line: line_index + 1,
                            error: "归档行缺少字符串 type".into(),
                        }),
                    }
                }
            }
            if stop_reason.is_some() {
                break 'layers;
            }
            if truncated {
                stop_reason = Some(HistoryScanIncomplete::ByteBudget);
                break 'layers;
            }
        }
    }
    Ok((unique.into_values().collect(), stats, stop_reason))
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
    search_raw_history_with_options(workspace, query, &RawHistorySearchOptions::new(limit))
}

/// 与 [`search_raw_history`] 相同，但显式给出读取字节与有效记录次数预算。
///
/// 任一预算耗尽时 `scan_complete=false` 并给出 `incomplete_reason`；命中、计数和 BM25 统计仅基于已读前缀。
/// 为预算而截开的半行不当作损坏行。扫描内存由两个预算约束（`limit` 仍只限制输出），不随归档无限增长。
pub fn search_raw_history_with_options(
    workspace: &Path,
    query: &str,
    options: &RawHistorySearchOptions,
) -> Result<RawHistorySearchReport> {
    let query = query.trim();
    if query.is_empty() {
        return Err(MemoryError::InvalidInput("历史查询不能为空".into()));
    }
    if options.limit == 0 {
        return Err(MemoryError::InvalidInput(
            "历史搜索 limit 必须大于 0".into(),
        ));
    }
    if options.max_scan_bytes == 0 {
        return Err(MemoryError::InvalidInput(
            "历史搜索 max_scan_bytes 必须大于 0".into(),
        ));
    }
    if options.max_records == 0 {
        return Err(MemoryError::InvalidInput(
            "历史搜索 max_records 必须大于 0".into(),
        ));
    }
    let (records, stats, incomplete_reason) =
        load_candidates(workspace, options.max_scan_bytes, options.max_records)?;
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
        .take(options.limit)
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
        limit: options.limit,
        max_scan_bytes: options.max_scan_bytes,
        max_records: options.max_records,
        bytes_read: stats.bytes_read,
        examined_lines: stats.examined_lines,
        scan_complete: incomplete_reason.is_none(),
        incomplete_reason,
        scanned_records: stats.scanned_records,
        searched_records,
        duplicates_skipped: stats.duplicates_skipped,
        match_count,
        items,
        corrupt: stats.corrupt,
    })
}
