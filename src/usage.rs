//! workspace 实际占用观测：只读扫描全部常规文件并按区域汇总。
//!
//! 这是磁盘占用的观测口径（逻辑文件字节数），不是全局磁盘配额，也不把符号链接当作文件占用。
//! 配额仍只约束知识 + Episode；该 API 为后续工作区级别的存储治理提供完整基线。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{MemoryError, Result};

const AREAS: [&str; 13] = [
    "knowledge",
    "episodes",
    "graph",
    "staging",
    "archival",
    "snapshots",
    "checkpoints",
    "workflow",
    "access",
    "context",
    "metadata",
    "transactions",
    "other",
];

/// workspace 常规文件当前逻辑字节数的只读快照。
///
/// - `total_bytes` 是扫描到的所有常规文件大小之和，包含锁定文件、检查点副本与事务目录；不是 `du` 的分配块统计。
/// - `by_area` 总是包含固定的 13 个区域键（即使为 0）：`knowledge` / `episodes` / `graph` / `staging` /
///   `archival` / `snapshots` / `checkpoints` / `workflow` / `access` / `context` / `metadata` /
///   `transactions` / `other`。`transactions` 是 `.agfm-batch-tx` / `.agfm-restore-tx` / `.agfm-clear-tx`
///   的残留；`metadata` 是根 `meta.json`、`.agfm.lock` 与可选 `quota_policy.json`；`other` 是任何未归入上述区域的常规文件。
/// - 符号链接既不跟随也不计入；非常规文件（目录、设备等）不计入；扫描失败返回 `Io`。
/// - 这是观测，不是配额；运行时写入不会因占用变大而被该 API 拒绝。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceUsage {
    /// 全部常规文件的逻辑字节数总和。
    pub total_bytes: u64,
    /// 按固定区域名分组的字节数（固定 13 个键）。
    pub by_area: BTreeMap<String, u64>,
}

pub(crate) fn measure(workspace: &Path) -> Result<WorkspaceUsage> {
    let mut by_area: BTreeMap<String, u64> = AREAS
        .iter()
        .map(|area| ((*area).to_string(), 0u64))
        .collect();
    let mut total_bytes = 0u64;
    let mut stack = vec![workspace.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err.into()),
        };
        for entry in entries {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                stack.push(entry.path());
                continue;
            }
            if !file_type.is_file() {
                // 符号链接、reparse point 等不跟随、不计入。
                continue;
            }
            let path = entry.path();
            let bytes = entry.metadata()?.len();
            let area = area_of(workspace, &path);
            let slot = by_area.entry(area.to_string()).or_insert(0);
            *slot = slot
                .checked_add(bytes)
                .ok_or_else(|| MemoryError::QuotaExceeded("workspace 实际占用字节数溢出".into()))?;
            total_bytes = total_bytes
                .checked_add(bytes)
                .ok_or_else(|| MemoryError::QuotaExceeded("workspace 实际占用字节数溢出".into()))?;
        }
    }
    Ok(WorkspaceUsage {
        total_bytes,
        by_area,
    })
}

fn area_of(workspace: &Path, path: &Path) -> &'static str {
    let Ok(relative) = path.strip_prefix(workspace) else {
        return "other";
    };
    let mut components = relative.components();
    let Some(first) = components.next() else {
        return "other";
    };
    let name = first.as_os_str().to_string_lossy();
    if components.next().is_none() {
        return match name.as_ref() {
            "meta.json" | ".agfm.lock" | "quota_policy.json" => "metadata",
            "context_state.json" => "context",
            _ => "other",
        };
    }
    match name.as_ref() {
        "knowledge" => "knowledge",
        "episodes" => "episodes",
        "graph" => "graph",
        "staging" => "staging",
        "archival" => "archival",
        "snapshots" => "snapshots",
        "checkpoints" => "checkpoints",
        "workflow" => "workflow",
        "access" => "access",
        ".agfm-batch-tx" | ".agfm-restore-tx" | ".agfm-clear-tx" => "transactions",
        _ => "other",
    }
}
