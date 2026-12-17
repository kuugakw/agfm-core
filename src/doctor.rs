//! 数据体检：只读扫描 workspace 里的全部 JSON / JSONL 文件，报告损坏的行或文件。
//!
//! 引擎读取时会跳过坏行以保证可用性；`doctor()` 则把这些“被跳过的东西”明确列出来。

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::behavior::Behavior;
use crate::decision::DecisionReview;
use crate::error::Result;
use crate::hub::MemoryHub;
use crate::knowledge::KnowledgeDoc;
use crate::snapshot::Snapshot;
use crate::staging::StagingRecord;

/// 一条体检问题。
#[derive(Debug, Clone, Serialize)]
pub struct HealthIssue {
    /// 所属层 / 类别，如 `staging`、`archival`、`knowledge`。
    pub layer: String,
    /// 相对 workspace 的文件路径。
    pub path: String,
    /// 出错行号（JSONL 才有，从 1 开始）。
    pub line: Option<usize>,
    /// 错误描述。
    pub message: String,
}

/// 体检报告。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    /// 是否没有任何问题。
    pub healthy: bool,
    /// 实际读取检查的文件数。
    pub checked_files: usize,
    /// 发现的问题列表。
    pub issues: Vec<HealthIssue>,
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn list_files(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == extension))
        .collect();
    paths.sort();
    paths
}

fn push_issue(
    issues: &mut Vec<HealthIssue>,
    root: &Path,
    layer: &str,
    path: &Path,
    line: Option<usize>,
    message: String,
) {
    issues.push(HealthIssue {
        layer: layer.to_string(),
        path: relative(root, path),
        line,
        message,
    });
}

fn check_json_file<T: DeserializeOwned>(
    root: &Path,
    path: &Path,
    layer: &str,
    checked: &mut usize,
    issues: &mut Vec<HealthIssue>,
) {
    if !path.exists() {
        return;
    }
    *checked += 1;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            push_issue(issues, root, layer, path, None, err.to_string());
            return;
        }
    };
    if let Err(err) = serde_json::from_slice::<T>(&bytes) {
        push_issue(issues, root, layer, path, None, err.to_string());
    }
}

fn check_jsonl_file<T: DeserializeOwned>(
    root: &Path,
    path: &Path,
    layer: &str,
    checked: &mut usize,
    issues: &mut Vec<HealthIssue>,
) {
    *checked += 1;
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            push_issue(issues, root, layer, path, None, err.to_string());
            return;
        }
    };
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Err(err) = serde_json::from_str::<T>(line) {
            push_issue(issues, root, layer, path, Some(index + 1), err.to_string());
        }
    }
}

fn check_archive_file(
    root: &Path,
    path: &Path,
    checked: &mut usize,
    issues: &mut Vec<HealthIssue>,
) {
    *checked += 1;
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            push_issue(issues, root, "archival", path, None, err.to_string());
            return;
        }
    };
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let value = match serde_json::from_str::<Value>(line) {
            Ok(value) => value,
            Err(err) => {
                push_issue(
                    issues,
                    root,
                    "archival",
                    path,
                    Some(index + 1),
                    err.to_string(),
                );
                continue;
            }
        };
        let record_type = value.get("type").and_then(Value::as_str);
        match record_type {
            Some("START_MARKER") | Some("ARCHIVE_ENTRY") => {
                if record_type == Some("ARCHIVE_ENTRY") {
                    let has_id = value
                        .get("dedup_id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.is_empty());
                    if !has_id {
                        push_issue(
                            issues,
                            root,
                            "archival",
                            path,
                            Some(index + 1),
                            "ARCHIVE_ENTRY 缺少 dedup_id".to_string(),
                        );
                    }
                }
            }
            _ => push_issue(
                issues,
                root,
                "archival",
                path,
                Some(index + 1),
                "未知的归档记录类型".to_string(),
            ),
        }
    }
}

pub(crate) fn check(hub: &MemoryHub) -> Result<DoctorReport> {
    let root = hub.workspace();
    let mut issues = Vec::new();
    let mut checked = 0usize;

    check_json_file::<Value>(
        root,
        &root.join("meta.json"),
        "meta",
        &mut checked,
        &mut issues,
    );
    check_json_file::<Value>(
        root,
        &root.join("context_state.json"),
        "context",
        &mut checked,
        &mut issues,
    );

    for path in list_files(&root.join("staging"), "jsonl") {
        check_jsonl_file::<StagingRecord>(root, &path, "staging", &mut checked, &mut issues);
    }
    for path in list_files(&root.join("archival"), "jsonl") {
        check_archive_file(root, &path, &mut checked, &mut issues);
    }
    for path in list_files(&root.join("snapshots"), "json") {
        check_json_file::<Snapshot>(root, &path, "snapshots", &mut checked, &mut issues);
    }
    for path in list_files(&root.join("knowledge"), "json") {
        check_json_file::<KnowledgeDoc>(root, &path, "knowledge", &mut checked, &mut issues);
    }
    for path in list_files(&root.join("workflow").join("behaviors"), "json") {
        check_json_file::<Behavior>(root, &path, "behaviors", &mut checked, &mut issues);
    }
    for path in list_files(&root.join("workflow").join("reviews"), "json") {
        check_json_file::<DecisionReview>(root, &path, "reviews", &mut checked, &mut issues);
    }
    let transitions = root.join("workflow").join("transitions.log");
    if transitions.exists() {
        check_jsonl_file::<Value>(root, &transitions, "behaviors", &mut checked, &mut issues);
    }

    Ok(DoctorReport {
        healthy: issues.is_empty(),
        checked_files: checked,
        issues,
    })
}
