//! 定向硬擦除与残留报告（0.11.0）。
//!
//! `MemoryHub::erase_knowledge` 清除活知识文档、其它文档对它的证据引用，以及包含它的
//! 快照 / 全量检查点副本。隐私优先的保护性策略还会在标识命中时整类清除 staging、archival、
//! 访问审计、上下文、Episode、图和 workflow 记录，并由 [`ErasureReport`] 逐项报告。
//! 擦除末尾扫描 workspace 常规文件，未命中范围之外的备份 / 导出 / 系统日志不在保证内。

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
    /// 从后续版本 / 其它知识中清空的、指向被擦除版本的 `supersedes` 引用条数。
    pub supersedes_references_cleared: usize,
    /// 因包含目标标识而整批清除的 staging 临时流水文件数。
    pub staging_files_cleared: usize,
    /// 因包含目标标识而整批清除的 archival 归档文件数。
    pub archival_files_cleared: usize,
    /// 因自由文本含目标标识而整份删除的访问审计事件数。
    pub access_audit_events_cleared: usize,
    /// 因目标标识出现在上下文持久化文件而清空的上下文条目数。
    pub context_entries_cleared: usize,
    /// Episode 历史含目标标识时是否保护性清空全部 Episode；`false` 表示未触发。
    pub episodes_history_cleared: bool,
    /// 清空 Episode 时一并脱去的知识证据引用条数。
    pub episode_evidence_references_scrubbed: usize,
    /// 图历史含目标标识时是否保护性清空全部概念 / 关系；`false` 表示未触发。
    pub graph_history_cleared: bool,
    /// 因含目标标识而清除的决策审查文件数。
    pub review_files_cleared: usize,
    /// 因含目标标识而清除的行为文件数。
    pub behavior_files_cleared: usize,
    /// 因包含该 ID 的副本而被整份删除的快照 ID。
    pub snapshots_deleted: Vec<String>,
    /// 是否清空了全量检查点历史（任一检查点含目标时采取的保护性策略）。
    pub checkpoint_history_cleared: bool,
    /// 清空前存在的检查点 ID；没有清空则为空。
    pub checkpoints_deleted: Vec<String>,
    /// 擦除后仍包含目标标识的 workspace 常规文件相对路径；健康完成时应为空。
    pub residual_files: Vec<String>,
    /// 擦除后的进程内复核：活知识、证据引用、staging / archival / 访问审计、快照与检查点副本均未再发现目标 ID。
    pub verified_clean: bool,
}

/// 扫描 workspace 常规文件中仍含目标标识的路径（相对路径、正斜杠）。
/// 锁文件被当前进程独占，不读取；其内容为空且承载锁状态，不是记忆副本。
pub(crate) fn residual_files(workspace: &Path, identifier: &str) -> std::io::Result<Vec<String>> {
    fn walk(
        root: &Path,
        dir: &Path,
        identifier: &str,
        out: &mut Vec<String>,
    ) -> std::io::Result<()> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err),
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(root, &path, identifier, out)?;
            } else if kind.is_file()
                && path.file_name().is_none_or(|name| name != ".agfm.lock")
                && file_contains_identifier(&path, identifier)?
            {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(workspace, workspace, identifier, &mut out)?;
    out.sort();
    Ok(out)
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
