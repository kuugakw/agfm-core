//! 定向硬擦除报告（0.11.0 未发布增量）。
//!
//! `MemoryHub::erase_knowledge` 清除活知识文档、其它文档对它的证据引用，以及包含它的
//! 快照 / 全量检查点副本。它不是整库清除；第三方导出、staging / archival 历史日志和
//! 访问审计中的自由文本不在本报告保证内，仍须宿主在自己的数据生命周期中处理。

use std::path::Path;

use serde::{Deserialize, Serialize};

/// 一次定向硬擦除的结果。重复调用是安全的；`doc_removed` 表示本次之前是否存在。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErasureReport {
    /// 被擦除的知识文档 ID。
    pub doc_id: String,
    /// 本次是否删除了活知识文件。
    pub doc_removed: bool,
    /// 从其它知识证据链中移除的、引用该 ID 的证据条数。
    pub evidence_references_scrubbed: usize,
    /// 因包含该 ID 的副本而被整份删除的快照 ID。
    pub snapshots_deleted: Vec<String>,
    /// 是否清空了全量检查点历史（任一检查点含目标时采取的保护性策略）。
    pub checkpoint_history_cleared: bool,
    /// 清空前存在的检查点 ID；没有清空则为空。
    pub checkpoints_deleted: Vec<String>,
    /// 擦除后的进程内复核：活知识、证据引用、快照与检查点副本均未再发现目标 ID。
    pub verified_clean: bool,
}

pub(crate) fn file_contains_identifier(path: &Path, identifier: &str) -> std::io::Result<bool> {
    let bytes = std::fs::read(path)?;
    let content = String::from_utf8_lossy(&bytes);
    let quote = serde_json::to_string(identifier).unwrap_or_default();
    let escaped = quote
        .get(1..quote.len().saturating_sub(1))
        .unwrap_or_default();
    Ok(content.contains(identifier) || content.contains(escaped))
}

pub(crate) fn dir_contains_identifier(dir: &Path, identifier: &str) -> std::io::Result<bool> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if dir_contains_identifier(&path, identifier)? {
                return Ok(true);
            }
        } else if kind.is_file() && file_contains_identifier(&path, identifier)? {
            return Ok(true);
        }
    }
    Ok(false)
}
