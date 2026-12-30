//! 第二层记忆：分类归档（Archival）。
//!
//! - 把临时流水按粗分类路由到 `archival/<category>.jsonl`；
//! - 幂等：每条记录有 `dedup_id`，已出现在目标分类文件里的会被跳过；
//! - 每批真正写入的整理会在各目标分类文件里写一行 `START_MARKER` 作为审计；
//! - 崩溃后重放 `process_staging` 会补齐缺失条目，不会重复。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::error::{MemoryError, Result};
use crate::model::{ArchiveCategory, CoarseType, RiskLevel, VerifyStatus};
use crate::staging::{StagingLog, StagingRecord};
use crate::util;

/// 一次整理的结果统计。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ArchivalStats {
    /// 新写入归档的条目数。
    pub archived: usize,
    /// 已经归档过、本次跳过的条目数。
    pub skipped: usize,
    /// 无法处理的条目数（无法解析的坏行，或缺少 `dedup_id` 的记录）。
    ///
    /// `failed > 0` 时 [`crate::hub::MemoryHub::full_cleanup`] 不会删除任何过期 staging 文件。
    pub failed: usize,
}

#[derive(Serialize)]
struct StartMarker<'a> {
    #[serde(rename = "type")]
    record_type: &'static str,
    batch_id: &'a str,
    timestamp: &'a str,
    source_files: &'a [String],
    category: ArchiveCategory,
}

#[derive(Serialize)]
struct ArchiveEntry<'a> {
    #[serde(rename = "type")]
    record_type: &'static str,
    dedup_id: &'a str,
    source_file: &'a str,
    entry_index: u64,
    timestamp: &'a str,
    coarse_type: CoarseType,
    content: &'a str,
    source: &'a str,
    verify_status: VerifyStatus,
    risk_level: RiskLevel,
    archived_at: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata: Option<&'a Value>,
}

/// 分类归档管理器。
pub struct ArchivalStore {
    archival_dir: PathBuf,
    processed: HashMap<ArchiveCategory, HashSet<String>>,
    sync_jsonl_writes: bool,
}

impl ArchivalStore {
    /// 打开（或创建）`<workspace>/archival/`。
    pub(crate) fn new(workspace: &Path, sync_jsonl_writes: bool) -> Result<Self> {
        let archival_dir = workspace.join("archival");
        fs::create_dir_all(&archival_dir)?;
        Ok(Self {
            archival_dir,
            processed: HashMap::new(),
            sync_jsonl_writes,
        })
    }

    /// 归档目录。
    pub fn archival_dir(&self) -> &Path {
        &self.archival_dir
    }

    fn category_file(&self, category: ArchiveCategory) -> PathBuf {
        self.archival_dir.join(format!("{category}.jsonl"))
    }

    fn load_processed(&mut self, category: ArchiveCategory) -> Result<()> {
        if self.processed.contains_key(&category) {
            return Ok(());
        }
        let path = self.category_file(category);
        let mut ids = HashSet::new();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(err) => return Err(err.into()),
        };
        for line in bytes.split(|byte| *byte == b'\n') {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let Ok(value) = serde_json::from_slice::<Value>(line) else {
                // 崩溃留下的坏行：跳过，真正的诊断由 doctor() 给出
                continue;
            };
            if value.get("type").and_then(Value::as_str) == Some("START_MARKER") {
                continue;
            }
            if let Some(id) = value.get("dedup_id").and_then(Value::as_str) {
                if !id.is_empty() {
                    ids.insert(id.to_string());
                }
            }
        }
        self.processed.insert(category, ids);
        Ok(())
    }

    fn is_processed(&mut self, category: ArchiveCategory, dedup: &str) -> Result<bool> {
        self.load_processed(category)?;
        Ok(self
            .processed
            .get(&category)
            .is_some_and(|ids| ids.contains(dedup)))
    }

    /// 手动把一条记录归档到指定分类。
    ///
    /// 已归档过返回 `Ok(false)`；记录 `dedup_id` 为空返回 [`MemoryError::InvalidInput`]。
    pub fn archive_entry(
        &mut self,
        category: ArchiveCategory,
        record: &StagingRecord,
    ) -> Result<bool> {
        if record.dedup_id.is_empty() {
            return Err(MemoryError::InvalidInput(
                "记录缺少 dedup_id，无法归档".into(),
            ));
        }
        if self.is_processed(category, &record.dedup_id)? {
            return Ok(false);
        }
        let archived_at = util::now_timestamp();
        let entry = ArchiveEntry {
            record_type: "ARCHIVE_ENTRY",
            dedup_id: &record.dedup_id,
            source_file: &record.source_file,
            entry_index: record.entry_index,
            timestamp: &record.timestamp,
            coarse_type: record.coarse_type,
            content: &record.content,
            source: &record.source,
            verify_status: record.verify_status,
            risk_level: record.risk_level,
            archived_at: &archived_at,
            metadata: record.metadata.as_ref(),
        };
        let line = serde_json::to_string(&entry)?;
        let appended = if self.sync_jsonl_writes {
            util::append_json_lines_durable(&self.category_file(category), &[line])
        } else {
            util::append_json_lines(&self.category_file(category), &[line])
        };
        if let Err(err) = appended {
            // 失败后丢弃缓存：下次重新从文件读取，避免与磁盘不一致
            self.processed.remove(&category);
            return Err(err);
        }
        self.processed
            .entry(category)
            .or_default()
            .insert(record.dedup_id.clone());
        Ok(true)
    }

    /// 处理临时流水：未指定分类时按 `coarse_type` 自动路由，否则全部写入指定分类。
    pub fn process_staging(
        &mut self,
        staging: &StagingLog,
        category: Option<ArchiveCategory>,
    ) -> Result<ArchivalStats> {
        let scan = staging.scan()?;
        let mut stats = ArchivalStats {
            // 坏行也算 failed：它们是尚未归档、且可能含原始内容的条目，
            // 不能被 full_cleanup 当作“全部归档成功”而删掉。
            failed: scan.corrupt.len(),
            ..ArchivalStats::default()
        };
        let mut pending: Vec<(&StagingRecord, ArchiveCategory)> = Vec::new();
        let mut queued: HashSet<(ArchiveCategory, String)> = HashSet::new();
        for record in &scan.records {
            if record.dedup_id.is_empty() {
                stats.failed += 1;
                continue;
            }
            let target = category.unwrap_or_else(|| record.coarse_type.archive_category());
            if self.is_processed(target, &record.dedup_id)? {
                stats.skipped += 1;
                continue;
            }
            // 同一批 scan 里可能出现重复的 dedup_id（复制行 / 重放文件）；
            // 先去重再分组，否则一次 append 会写入两条相同 ARCHIVE_ENTRY。
            if !queued.insert((target, record.dedup_id.clone())) {
                stats.skipped += 1;
                continue;
            }
            pending.push((record, target));
        }
        if pending.is_empty() {
            return Ok(stats);
        }

        let mut source_files: Vec<String> = pending
            .iter()
            .map(|(record, _)| record.source_file.clone())
            .collect();
        source_files.sort();
        source_files.dedup();

        let mut groups: BTreeMap<ArchiveCategory, Vec<&StagingRecord>> = BTreeMap::new();
        for (record, target) in &pending {
            groups.entry(*target).or_default().push(record);
        }

        let archived_at = util::now_timestamp();
        let batch_id = util::unique_hex(12);
        for (target, records) in groups {
            let marker = StartMarker {
                record_type: "START_MARKER",
                batch_id: &batch_id,
                timestamp: &archived_at,
                source_files: &source_files,
                category: target,
            };
            let mut lines = Vec::with_capacity(records.len() + 1);
            lines.push(serde_json::to_string(&marker)?);
            for record in &records {
                let entry = ArchiveEntry {
                    record_type: "ARCHIVE_ENTRY",
                    dedup_id: &record.dedup_id,
                    source_file: &record.source_file,
                    entry_index: record.entry_index,
                    timestamp: &record.timestamp,
                    coarse_type: record.coarse_type,
                    content: &record.content,
                    source: &record.source,
                    verify_status: record.verify_status,
                    risk_level: record.risk_level,
                    archived_at: &archived_at,
                    metadata: record.metadata.as_ref(),
                };
                lines.push(serde_json::to_string(&entry)?);
            }
            let appended = if self.sync_jsonl_writes {
                util::append_json_lines_durable(&self.category_file(target), &lines)
            } else {
                util::append_json_lines(&self.category_file(target), &lines)
            };
            if let Err(err) = appended {
                self.processed.remove(&target);
                return Err(err);
            }
            let set = self.processed.entry(target).or_default();
            for record in &records {
                if set.insert(record.dedup_id.clone()) {
                    stats.archived += 1;
                }
            }
        }
        Ok(stats)
    }

    /// 统计归档条目数（不含 `START_MARKER`）。`category` 为 `None` 时统计全部。
    pub fn get_archived_count(&self, category: Option<ArchiveCategory>) -> Result<usize> {
        match category {
            Some(category) => self.count_file(&self.category_file(category)),
            None => {
                let mut total = 0;
                for path in self.archive_files()? {
                    total += self.count_file(&path)?;
                }
                Ok(total)
            }
        }
    }

    fn count_file(&self, path: &Path) -> Result<usize> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(err) => return Err(err.into()),
        };
        let mut count = 0;
        for line in bytes.split(|byte| *byte == b'\n') {
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let Ok(value) = serde_json::from_slice::<Value>(line) else {
                continue;
            };
            if value.get("type").and_then(Value::as_str) != Some("START_MARKER") {
                count += 1;
            }
        }
        Ok(count)
    }

    fn archive_files(&self) -> Result<Vec<PathBuf>> {
        let entries = match fs::read_dir(&self.archival_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
            .collect();
        files.sort();
        Ok(files)
    }

    /// 列出已有归档文件的分类名（排序后）。
    pub fn list_categories(&self) -> Result<Vec<String>> {
        Ok(self
            .archive_files()?
            .iter()
            .filter_map(|path| {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            })
            .collect())
    }

    /// 删除所有归档文件并清空内存缓存；返回删除的文件数。
    pub fn clear_all(&mut self) -> Result<usize> {
        self.processed.clear();
        let files = self.archive_files()?;
        let mut removed = 0;
        for path in files {
            match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
        Ok(removed)
    }

    /// 仅在磁盘数据已由外部事务移走后重置内存；不触碰文件。
    pub(crate) fn reset_after_clear(&mut self) {
        self.processed.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_file_names_are_stable() {
        assert_eq!(ArchiveCategory::UiFacts.as_str(), "ui_facts");
        assert_eq!(ArchiveCategory::ErrorsFixes.as_str(), "errors_fixes");
    }
}
