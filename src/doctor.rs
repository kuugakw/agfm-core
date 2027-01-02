//! 数据体检：只读扫描 workspace 里的全部 JSON / JSONL 文件，报告损坏的行或文件。
//!
//! 诊断入口 [`diagnose_workspace`] 不构造 `MemoryHub`、不取独占锁、不创建目录或文件，
//! 因而在 `meta.json` / `context_state.json` 已损坏时仍然能给出报告。
//! 锁文件已存在且可见时，活跃写者只会得到 `busy = true` 的“未扫描”报告，不会把正在追加的
//! 尾行误报为损坏。锁文件不存在时仍保持只读、不创建文件；与首次 `open` 的窄竞态见
//! [`diagnose_workspace`] 的边界说明。
//! 引擎读取时会跳过坏行以保证可用性；这里的诊断则把这些“被跳过的东西”明确列出来。

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::access::{AccessAuditEvent, CapabilitiesFile, NamespacesFile};
use crate::behavior::Behavior;
use crate::context;
use crate::decision::DecisionReview;
use crate::episode::{Episode, MAX_EPISODE_IMPORTANCE, MIN_EPISODE_IMPORTANCE};
use crate::error::Result;
use crate::hub::{is_supported_format, FORMAT_NAME, LEGACY_FORMAT_NAME, SCHEMA_VERSION};
use crate::knowledge::KnowledgeDoc;
use crate::lock::{try_shared_for_diagnostics, DiagnosticLock};
use crate::snapshot::Snapshot;
use crate::staging::StagingRecord;
use crate::usage::WorkspaceUsage;

/// 默认的中断事务残留告警阈值：3600 秒（1 小时）。
pub const DEFAULT_TRANSACTION_RESIDUE_ALERT_AFTER_SECONDS: u64 = 3600;

/// 一条体检问题。
#[derive(Debug, Clone, Serialize)]
pub struct HealthIssue {
    /// 所属层 / 类别，如 `staging`、`archival`、`knowledge`。
    pub layer: String,
    /// 相对 workspace 的文件路径；workspace 本身不存在时为 `.`。
    pub path: String,
    /// 出错行号（JSONL 才有，从 1 开始）。
    pub line: Option<usize>,
    /// 错误描述。
    pub message: String,
    /// 仅 `transactions` 问题可能带：事务目录年龄（秒）。优先取清单 `created_at`，否则取目录修改时间；
    /// 时间无法解析 / 读取时为 `None`。
    pub age_seconds: Option<u64>,
    /// 仅 `transactions` 问题可能为 `true`：年龄达到本次诊断的残留告警阈值。
    pub stale: bool,
}

/// 体检报告。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    /// 是否没有任何问题。
    pub healthy: bool,
    /// workspace 正被活跃写者占用，本次没有扫描；不是数据损坏。
    pub busy: bool,
    /// 实际读取检查的文件数。
    pub checked_files: usize,
    /// 发现的问题列表。
    pub issues: Vec<HealthIssue>,
    /// 成功扫描后的整个 workspace 实际占用快照（与 [`crate::MemoryHub::workspace_usage`] 同口径）。
    /// busy、锁探测失败或 workspace 不是可读目录时为 `None`；占用统计失败本身会进入 `issues`。
    pub workspace_usage: Option<WorkspaceUsage>,
}

fn relative(root: &Path, path: &Path) -> String {
    let stripped = path.strip_prefix(root).unwrap_or(path);
    if stripped.as_os_str().is_empty() {
        ".".to_string()
    } else {
        stripped.to_string_lossy().into_owned()
    }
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
        age_seconds: None,
        stale: false,
    });
}

/// 枚举一个目录中的指定扩展名文件。
///
/// 目录不存在（例如尚未产生任何数据）视为空；其他读取错误与单个目录项读取错误
/// 都会进入 issues，不能被静默当成健康。
fn list_files(
    root: &Path,
    dir: &Path,
    extension: &str,
    layer: &str,
    issues: &mut Vec<HealthIssue>,
) -> Vec<PathBuf> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            push_issue(
                issues,
                root,
                layer,
                dir,
                None,
                format!("无法读取目录: {err}"),
            );
            return Vec::new();
        }
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                push_issue(
                    issues,
                    root,
                    layer,
                    dir,
                    None,
                    format!("无法读取目录项: {err}"),
                );
                continue;
            }
        };
        let path = entry.path();
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
        {
            paths.push(path);
        }
    }
    paths.sort();
    paths
}

fn check_json_file<T: DeserializeOwned>(
    root: &Path,
    path: &Path,
    layer: &str,
    checked: &mut usize,
    issues: &mut Vec<HealthIssue>,
) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => {
            *checked += 1;
            push_issue(issues, root, layer, path, None, err.to_string());
            return;
        }
    };
    *checked += 1;
    if let Err(err) = serde_json::from_slice::<T>(&bytes) {
        push_issue(issues, root, layer, path, None, err.to_string());
    }
}

/// 检查“文件名由内嵌 ID 派生”的 JSON 文件：ID 非空、路径与 `hashed_stem` 一致、ID 不重复。
#[allow(clippy::too_many_arguments)]
fn check_bound_json_files<T: DeserializeOwned>(
    root: &Path,
    dir: &Path,
    paths: &[PathBuf],
    fallback: &str,
    layer: &str,
    id_of: impl Fn(&T) -> String,
    checked: &mut usize,
    issues: &mut Vec<HealthIssue>,
) {
    let mut seen = HashSet::new();
    for path in paths {
        *checked += 1;
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                push_issue(issues, root, layer, path, None, err.to_string());
                continue;
            }
        };
        let value = match serde_json::from_slice::<T>(&bytes) {
            Ok(value) => value,
            Err(err) => {
                push_issue(issues, root, layer, path, None, err.to_string());
                continue;
            }
        };
        let id = id_of(&value);
        if id.trim().is_empty() {
            push_issue(
                issues,
                root,
                layer,
                path,
                None,
                format!("{layer} 内嵌 ID 为空"),
            );
            continue;
        }
        let expected = dir.join(format!("{}.json", crate::util::hashed_stem(&id, fallback)));
        if *path != expected {
            push_issue(
                issues,
                root,
                layer,
                path,
                None,
                format!(
                    "内嵌 ID `{id}` 与文件名不匹配（期望 {}）；存储加载会拒绝它",
                    expected.strip_prefix(root).unwrap_or(&expected).display()
                ),
            );
        }
        if !seen.insert(id.clone()) {
            push_issue(
                issues,
                root,
                layer,
                path,
                None,
                format!("重复的 {layer} ID `{id}`；同 ID 的多个文件会造成歧义"),
            );
        }
    }
}

/// 优先用清单里的 RFC 3339 `created_at` 计算年龄；旧清单没有该字段或无法解析时退回目录 mtime。
fn transaction_residue_age_seconds(path: &Path, manifest: Option<&Value>) -> Option<u64> {
    if let Some(created_at) = manifest
        .and_then(|value| value.get("created_at"))
        .and_then(Value::as_str)
    {
        if let Ok(created) = DateTime::parse_from_rfc3339(created_at) {
            let seconds = Utc::now()
                .signed_duration_since(created.with_timezone(&Utc))
                .num_seconds();
            return Some(seconds.max(0) as u64);
        }
    }
    let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    SystemTime::now()
        .duration_since(modified)
        .ok()
        .map(|duration| duration.as_secs())
}

/// 报告尚未被 `open` 恢复 / 清理的事务目录（只读诊断不会动它们）。
fn check_transactions(
    root: &Path,
    checked: &mut usize,
    issues: &mut Vec<HealthIssue>,
    alert_after_seconds: u64,
) {
    for dir_name in [".agfm-restore-tx", ".agfm-clear-tx", ".agfm-batch-tx"] {
        let tx_root = root.join(dir_name);
        let entries = match fs::read_dir(&tx_root) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                push_issue(
                    issues,
                    root,
                    "transactions",
                    &tx_root,
                    None,
                    format!("无法读取事务目录: {err}"),
                );
                continue;
            }
        };
        for entry in entries {
            match entry {
                Ok(entry) => {
                    let path = entry.path();
                    let kind = match entry.file_type() {
                        Ok(kind) => kind,
                        Err(err) => {
                            push_issue(
                                issues,
                                root,
                                "transactions",
                                &path,
                                None,
                                format!("无法读取事务目录项类型: {err}"),
                            );
                            continue;
                        }
                    };
                    if !kind.is_dir() {
                        continue;
                    }
                    *checked += 1;
                    let manifest_path = path.join("manifest.json");
                    let manifest = fs::read(&manifest_path)
                        .ok()
                        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
                    let state = manifest
                        .as_ref()
                        .and_then(|value| value.get("state"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    let age_seconds = transaction_residue_age_seconds(&path, manifest.as_ref());
                    let stale = age_seconds.is_some_and(|age| age >= alert_after_seconds);
                    let age_note = match age_seconds {
                        Some(age) if stale => {
                            format!("；已残留约 {age} 秒，达到告警阈值 {alert_after_seconds} 秒")
                        }
                        Some(age) => {
                            format!("；已残留约 {age} 秒（告警阈值 {alert_after_seconds} 秒）")
                        }
                        None => format!("；无法确定残留年龄（告警阈值 {alert_after_seconds} 秒）"),
                    };
                    let message = match state {
                        Some(state) => format!(
                            "发现尚未恢复 / 清理的事务（state={state}）；请备份并用当前版本重新打开 workspace 完成恢复，doctor 不会修改它"
                        ) + &age_note,
                        None => {
                            "发现事务目录但 manifest.json 缺失或无法解析；请保留备份并人工检查"
                                .to_string()
                                + &age_note
                        }
                    };
                    push_issue(issues, root, "transactions", &path, None, message);
                    if let Some(issue) = issues.last_mut() {
                        issue.age_seconds = age_seconds;
                        issue.stale = stale;
                    }
                }
                Err(err) => push_issue(
                    issues,
                    root,
                    "transactions",
                    &tx_root,
                    None,
                    format!("无法读取事务目录项: {err}"),
                ),
            }
        }
    }
}

/// 报告知识文档里越界 / 无意义的手工生命周期字段（只读，不自动改写数据）。
///
/// 写 API 在写入前都会校验；这里兜底的是手动编辑、从旧版本拷贝或未知来源的数据，
/// 让它们不会被静默当作“正常值”使用。
fn check_knowledge_lifecycle_fields(root: &Path, paths: &[PathBuf], issues: &mut Vec<HealthIssue>) {
    use crate::lifecycle::{MAX_MEMORY_IMPORTANCE, MIN_MEMORY_IMPORTANCE};
    for path in paths {
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        let Ok(doc) = serde_json::from_slice::<KnowledgeDoc>(&bytes) else {
            continue;
        };
        if !(MIN_MEMORY_IMPORTANCE..=MAX_MEMORY_IMPORTANCE).contains(&doc.importance) {
            push_issue(
                issues,
                root,
                "knowledge",
                path,
                None,
                format!(
                    "importance={} 超出 {MIN_MEMORY_IMPORTANCE}..={MAX_MEMORY_IMPORTANCE}；请用 knowledge update 修正",
                    doc.importance
                ),
            );
        }
        if let Some(ttl) = doc.ttl {
            if ttl <= 0 {
                push_issue(
                    issues,
                    root,
                    "knowledge",
                    path,
                    None,
                    format!("ttl={ttl} 必须大于 0；非正 TTL 不会生效，建议用 knowledge update 修正或清除"),
                );
            }
        }
    }
}

/// 报告 Episode 文档里越界的 `importance` 或非法命名空间（只读，不自动改写）。
fn check_episode_fields(root: &Path, paths: &[PathBuf], issues: &mut Vec<HealthIssue>) {
    for path in paths {
        let Ok(bytes) = fs::read(path) else {
            continue;
        };
        let Ok(episode) = serde_json::from_slice::<Episode>(&bytes) else {
            continue;
        };
        if !(MIN_EPISODE_IMPORTANCE..=MAX_EPISODE_IMPORTANCE).contains(&episode.importance) {
            push_issue(
                issues,
                root,
                "episodes",
                path,
                None,
                format!(
                    "importance={} 超出 {MIN_EPISODE_IMPORTANCE}..={MAX_EPISODE_IMPORTANCE}",
                    episode.importance
                ),
            );
        }
        if let Err(err) = crate::access::validate_namespace_name(&episode.namespace) {
            push_issue(
                issues,
                root,
                "episodes",
                path,
                None,
                format!("namespace 非法：{err}"),
            );
        }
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
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) => {
            push_issue(issues, root, layer, path, None, err.to_string());
            return;
        }
    };
    // 按字节流逐行：非法 UTF-8 的行本身被报告为坏行，不会遮住同文件里的其它行。
    scan_jsonl_lines(
        root,
        path,
        layer,
        &mut BufReader::new(file),
        MAX_DOCTOR_JSONL_LINE_BYTES,
        issues,
        |line| {
            serde_json::from_slice::<T>(line)
                .err()
                .map(|err| vec![err.to_string()])
                .unwrap_or_default()
        },
    );
}

const MAX_DOCTOR_JSONL_LINE_BYTES: usize = 8 * 1024 * 1024;

/// Read one logical JSONL line at a time. A line above the validation limit is
/// drained without being retained, reported once, and never parsed as clean.
fn scan_jsonl_lines<R: BufRead>(
    root: &Path,
    path: &Path,
    layer: &str,
    reader: &mut R,
    max_line_bytes: usize,
    issues: &mut Vec<HealthIssue>,
    mut validate: impl FnMut(&[u8]) -> Vec<String>,
) {
    let mut line = Vec::new();
    let mut line_number = 0usize;
    let mut oversized = false;
    let mut oversized_has_content = false;
    let mut saw_line_bytes = false;
    loop {
        let available = match reader.fill_buf() {
            Ok(bytes) => bytes,
            Err(err) => {
                push_issue(issues, root, layer, path, None, err.to_string());
                return;
            }
        };
        if available.is_empty() {
            break;
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let content_length = newline.unwrap_or(available.len());
        let chunk = &available[..content_length];
        saw_line_bytes = true;
        if !oversized {
            if line.len().saturating_add(content_length) > max_line_bytes {
                oversized = true;
                oversized_has_content = line
                    .iter()
                    .chain(chunk.iter())
                    .any(|byte| !byte.is_ascii_whitespace());
                line.clear();
            } else {
                line.extend_from_slice(chunk);
            }
        } else if chunk.iter().any(|byte| !byte.is_ascii_whitespace()) {
            oversized_has_content = true;
        }
        let consume = content_length + usize::from(newline.is_some());
        reader.consume(consume);
        if newline.is_some() {
            line_number += 1;
            if oversized {
                if oversized_has_content {
                    push_issue(
                        issues,
                        root,
                        layer,
                        path,
                        Some(line_number),
                        format!(
                            "单行超过 doctor 的 {max_line_bytes} 字节验证上限；该行未校验，不表示合法"
                        ),
                    );
                }
            } else if !line.iter().all(u8::is_ascii_whitespace) {
                for message in validate(&line) {
                    push_issue(issues, root, layer, path, Some(line_number), message);
                }
            }
            line.clear();
            oversized = false;
            oversized_has_content = false;
            saw_line_bytes = false;
        }
    }
    if saw_line_bytes {
        line_number += 1;
        if oversized {
            if oversized_has_content {
                push_issue(
                    issues,
                    root,
                    layer,
                    path,
                    Some(line_number),
                    format!(
                        "单行超过 doctor 的 {max_line_bytes} 字节验证上限；该行未校验，不表示合法"
                    ),
                );
            }
        } else if !line.iter().all(u8::is_ascii_whitespace) {
            for message in validate(&line) {
                push_issue(issues, root, layer, path, Some(line_number), message);
            }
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
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) => {
            push_issue(issues, root, "archival", path, None, err.to_string());
            return;
        }
    };
    scan_jsonl_lines(
        root,
        path,
        "archival",
        &mut BufReader::new(file),
        MAX_DOCTOR_JSONL_LINE_BYTES,
        issues,
        |line| {
            let value = match serde_json::from_slice::<Value>(line) {
                Ok(value) => value,
                Err(err) => return vec![err.to_string()],
            };
            let record_type = value.get("type").and_then(Value::as_str);
            match record_type {
                Some("START_MARKER") => Vec::new(),
                Some("ARCHIVE_ENTRY") => {
                    let has_id = value
                        .get("dedup_id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.is_empty());
                    if has_id {
                        Vec::new()
                    } else {
                        vec!["ARCHIVE_ENTRY 缺少 dedup_id".to_string()]
                    }
                }
                _ => vec!["未知的归档记录类型".to_string()],
            }
        },
    );
}

fn check_meta_file(root: &Path, path: &Path, checked: &mut usize, issues: &mut Vec<HealthIssue>) {
    *checked += 1;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            push_issue(issues, root, "meta", path, None, err.to_string());
            return;
        }
    };
    let value: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(err) => {
            push_issue(issues, root, "meta", path, None, err.to_string());
            return;
        }
    };
    if !value.is_object() {
        push_issue(
            issues,
            root,
            "meta",
            path,
            None,
            "meta.json 必须是 JSON 对象".to_string(),
        );
        return;
    }
    if value
        .get("format")
        .and_then(Value::as_str)
        .is_none_or(|name| !is_supported_format(name))
    {
        push_issue(
            issues,
            root,
            "meta",
            path,
            None,
            format!("meta.json 的 format 不是 {FORMAT_NAME} 或兼容标识 {LEGACY_FORMAT_NAME}"),
        );
    }
    match value.get("schema_version").and_then(Value::as_u64) {
        None => push_issue(
            issues,
            root,
            "meta",
            path,
            None,
            "meta.json 缺少合法的整数 schema_version".to_string(),
        ),
        Some(version) if version > SCHEMA_VERSION => push_issue(
            issues,
            root,
            "meta",
            path,
            None,
            format!("schema_version={version} 高于当前支持的 {SCHEMA_VERSION}"),
        ),
        Some(_) => {}
    }
}

fn check_context_file(
    root: &Path,
    path: &Path,
    checked: &mut usize,
    issues: &mut Vec<HealthIssue>,
) {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => {
            *checked += 1;
            push_issue(issues, root, "context", path, None, err.to_string());
            return;
        }
    };
    *checked += 1;
    if let Err(err) = context::parse_state_bytes(&bytes) {
        push_issue(issues, root, "context", path, None, err.to_string());
    }
}

fn busy_report() -> DoctorReport {
    DoctorReport {
        healthy: false,
        busy: true,
        checked_files: 0,
        issues: vec![HealthIssue {
            layer: "workspace".to_string(),
            path: ".".to_string(),
            line: None,
            message: "workspace 正被活跃写者占用，本次未扫描；请在写者关闭后重试".to_string(),
            age_seconds: None,
            stale: false,
        }],
        workspace_usage: None,
    }
}

/// 只读检查 `access/` 保护域状态（v2 引入）：命名空间、能力令牌、审计日志。
/// 这些文件在旧 workspace 里不存在，缺失不是问题。
fn check_access_files(root: &Path, checked: &mut usize, issues: &mut Vec<HealthIssue>) {
    let dir = root.join("access");
    let namespaces_path = dir.join("namespaces.json");
    match fs::read(&namespaces_path) {
        Ok(bytes) => {
            *checked += 1;
            match serde_json::from_slice::<NamespacesFile>(&bytes) {
                Ok(file) => {
                    if let Err(detail) = file.validate() {
                        push_issue(issues, root, "access", &namespaces_path, None, detail);
                    }
                }
                Err(err) => push_issue(
                    issues,
                    root,
                    "access",
                    &namespaces_path,
                    None,
                    err.to_string(),
                ),
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            *checked += 1;
            push_issue(
                issues,
                root,
                "access",
                &namespaces_path,
                None,
                err.to_string(),
            );
        }
    }

    let capabilities_path = dir.join("capabilities.json");
    match fs::read(&capabilities_path) {
        Ok(bytes) => {
            *checked += 1;
            match serde_json::from_slice::<CapabilitiesFile>(&bytes) {
                Ok(file) => {
                    if let Err(detail) = file.validate() {
                        push_issue(issues, root, "access", &capabilities_path, None, detail);
                    }
                }
                Err(err) => push_issue(
                    issues,
                    root,
                    "access",
                    &capabilities_path,
                    None,
                    err.to_string(),
                ),
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            *checked += 1;
            push_issue(
                issues,
                root,
                "access",
                &capabilities_path,
                None,
                err.to_string(),
            );
        }
    }

    let audit_path = dir.join("audit.log");
    match fs::metadata(&audit_path) {
        Ok(_) => {
            check_jsonl_file::<AccessAuditEvent>(root, &audit_path, "access", checked, issues);
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            *checked += 1;
            push_issue(issues, root, "access", &audit_path, None, err.to_string());
        }
    }
}

/// 独立、只读地诊断一个 workspace。
///
/// 不要求 workspace 已初始化，不获取独占锁，不创建目录或文件，也不修改文件内容。
/// 它会尝试取得已存在锁文件的共享锁，使扫描期间写者不能同时写入；若已有活跃写者，
/// 返回 `busy = true`、`checked_files = 0` 的未扫描报告，而不是误报正在写入的尾行为损坏。
/// 锁文件不存在时不创建它（保持只读），因此与并发首次 `open` 的窄窗口没有共同锁；
/// 该窗口可能看到追加中的尾行，写者稳定后应重新诊断。
/// 不存在、不是目录、元数据不合法、任一数据目录不可读都会作为 issue 报告。
pub fn diagnose_workspace(workspace: impl AsRef<Path>) -> DoctorReport {
    diagnose_workspace_with_transaction_alert_after(
        workspace,
        DEFAULT_TRANSACTION_RESIDUE_ALERT_AFTER_SECONDS,
    )
}

/// 与 [`diagnose_workspace`] 相同，但可指定未恢复事务目录的残留告警阈值（秒）。
///
/// `transactions` 问题的 `stale` 在可确定年龄且 `age_seconds >= alert_after_seconds` 时为 `true`；
/// 所有残留仍照常使 `healthy=false`。该阈值只影响告警标记与描述，不触发自动清理或修改数据。
pub fn diagnose_workspace_with_transaction_alert_after(
    workspace: impl AsRef<Path>,
    alert_after_seconds: u64,
) -> DoctorReport {
    let root = workspace.as_ref();
    let _guard = match try_shared_for_diagnostics(root) {
        Ok(DiagnosticLock::WriterActive) => return busy_report(),
        Ok(DiagnosticLock::Acquired(file)) => Some(file),
        Ok(DiagnosticLock::NoLockFile) => None,
        Err(err) => {
            return DoctorReport {
                healthy: false,
                busy: false,
                checked_files: 0,
                issues: vec![HealthIssue {
                    layer: "workspace".to_string(),
                    path: ".".to_string(),
                    line: None,
                    message: format!("无法探测 workspace 锁，未执行扫描: {err}"),
                    age_seconds: None,
                    stale: false,
                }],
                workspace_usage: None,
            };
        }
    };
    diagnose_workspace_unlocked(root, alert_after_seconds)
}

fn diagnose_workspace_unlocked(
    workspace: impl AsRef<Path>,
    alert_after_seconds: u64,
) -> DoctorReport {
    let root = workspace.as_ref();
    let mut issues = Vec::new();
    let mut checked = 0usize;

    match fs::metadata(root) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            push_issue(
                &mut issues,
                root,
                "workspace",
                root,
                None,
                "workspace 路径不是目录".to_string(),
            );
            return DoctorReport {
                healthy: false,
                busy: false,
                checked_files: checked,
                issues,
                workspace_usage: None,
            };
        }
        Err(err) => {
            push_issue(
                &mut issues,
                root,
                "workspace",
                root,
                None,
                format!("无法读取 workspace: {err}"),
            );
            return DoctorReport {
                healthy: false,
                busy: false,
                checked_files: checked,
                issues,
                workspace_usage: None,
            };
        }
    }

    let meta_path = root.join("meta.json");
    match fs::metadata(&meta_path) {
        Ok(_) => check_meta_file(root, &meta_path, &mut checked, &mut issues),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            push_issue(
                &mut issues,
                root,
                "meta",
                &meta_path,
                None,
                "缺少 meta.json".to_string(),
            );
        }
        Err(err) => {
            checked += 1;
            push_issue(
                &mut issues,
                root,
                "meta",
                &meta_path,
                None,
                format!("无法访问 meta.json: {err}"),
            );
        }
    }
    check_context_file(
        root,
        &root.join("context_state.json"),
        &mut checked,
        &mut issues,
    );

    for path in list_files(root, &root.join("staging"), "jsonl", "staging", &mut issues) {
        check_jsonl_file::<StagingRecord>(root, &path, "staging", &mut checked, &mut issues);
    }
    for path in list_files(
        root,
        &root.join("archival"),
        "jsonl",
        "archival",
        &mut issues,
    ) {
        check_archive_file(root, &path, &mut checked, &mut issues);
    }
    for path in list_files(
        root,
        &root.join("snapshots"),
        "json",
        "snapshots",
        &mut issues,
    ) {
        check_snapshot_file(root, &path, &mut checked, &mut issues);
    }
    let knowledge_dir = root.join("knowledge");
    let knowledge_paths = list_files(root, &knowledge_dir, "json", "knowledge", &mut issues);
    check_bound_json_files::<KnowledgeDoc>(
        root,
        &knowledge_dir,
        &knowledge_paths,
        "doc",
        "knowledge",
        |doc| doc.doc_id.clone(),
        &mut checked,
        &mut issues,
    );
    check_knowledge_lifecycle_fields(root, &knowledge_paths, &mut issues);
    let episodes_dir = root.join("episodes");
    let episode_paths = list_files(root, &episodes_dir, "json", "episodes", &mut issues);
    check_bound_json_files::<Episode>(
        root,
        &episodes_dir,
        &episode_paths,
        "episode",
        "episodes",
        |episode| episode.episode_id.clone(),
        &mut checked,
        &mut issues,
    );
    check_episode_fields(root, &episode_paths, &mut issues);
    let (graph_checked, graph_issues) = crate::graph::diagnose(root);
    checked += graph_checked;
    for (path, message) in graph_issues {
        push_issue(&mut issues, root, "graph", &path, None, message);
    }
    let (checkpoint_checked, checkpoint_issues) = crate::checkpoint::diagnose(root);
    checked += checkpoint_checked;
    for (path, message) in checkpoint_issues {
        push_issue(
            &mut issues,
            root,
            "memory_checkpoints",
            &path,
            None,
            message,
        );
    }
    let behaviors_dir = root.join("workflow").join("behaviors");
    let behavior_paths = list_files(root, &behaviors_dir, "json", "behaviors", &mut issues);
    check_bound_json_files::<Behavior>(
        root,
        &behaviors_dir,
        &behavior_paths,
        "behavior",
        "behaviors",
        |behavior| behavior.behavior_id.clone(),
        &mut checked,
        &mut issues,
    );
    for path in list_files(
        root,
        &root.join("workflow").join("reviews"),
        "json",
        "reviews",
        &mut issues,
    ) {
        check_json_file::<DecisionReview>(root, &path, "reviews", &mut checked, &mut issues);
    }
    let transitions = root.join("workflow").join("transitions.log");
    match fs::metadata(&transitions) {
        Ok(_) => {
            check_jsonl_file::<Value>(root, &transitions, "behaviors", &mut checked, &mut issues);
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            checked += 1;
            push_issue(
                &mut issues,
                root,
                "behaviors",
                &transitions,
                None,
                format!("无法访问 transitions.log: {err}"),
            );
        }
    }

    check_transactions(root, &mut checked, &mut issues, alert_after_seconds);
    check_access_files(root, &mut checked, &mut issues);
    let workspace_usage = match crate::usage::measure(root) {
        Ok(usage) => Some(usage),
        Err(err) => {
            push_issue(
                &mut issues,
                root,
                "usage",
                root,
                None,
                format!("无法统计 workspace 实际占用: {err}"),
            );
            None
        }
    };

    DoctorReport {
        healthy: issues.is_empty(),
        busy: false,
        checked_files: checked,
        issues,
        workspace_usage,
    }
}

fn check_snapshot_file(
    root: &Path,
    path: &Path,
    checked: &mut usize,
    issues: &mut Vec<HealthIssue>,
) {
    *checked += 1;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            push_issue(issues, root, "snapshots", path, None, err.to_string());
            return;
        }
    };
    let snapshot = match serde_json::from_slice::<Snapshot>(&bytes) {
        Ok(snapshot) => snapshot,
        Err(err) => {
            push_issue(issues, root, "snapshots", path, None, err.to_string());
            return;
        }
    };
    if let Some(detail) = crate::snapshot::embedded_identity_issue(path, &snapshot) {
        push_issue(issues, root, "snapshots", path, None, detail);
    }
}

/// `MemoryHub::doctor()` 的实现；转调只读诊断入口。
pub(crate) fn check(workspace: &Path) -> Result<DoctorReport> {
    Ok(diagnose_workspace_unlocked(
        workspace,
        DEFAULT_TRANSACTION_RESIDUE_ALERT_AFTER_SECONDS,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn scan_with_small_reads(
        content: &[u8],
        max_line_bytes: usize,
        read_buffer: usize,
        mut validate: impl FnMut(&[u8]) -> Vec<String>,
    ) -> Vec<HealthIssue> {
        let mut reader = BufReader::with_capacity(read_buffer, Cursor::new(content));
        let mut issues = Vec::new();
        scan_jsonl_lines(
            Path::new("."),
            Path::new("test.jsonl"),
            "test",
            &mut reader,
            max_line_bytes,
            &mut issues,
            &mut validate,
        );
        issues
    }

    #[test]
    fn streaming_jsonl_validation_preserves_line_numbers_and_blank_line_skips_across_reads() {
        let content = b"{\"v\":1}\n\n \t\r\nnot-json\n{\"v\":2}";
        let issues = scan_with_small_reads(content, 64, 3, |line| {
            serde_json::from_slice::<Value>(line)
                .err()
                .map(|err| vec![err.to_string()])
                .unwrap_or_default()
        });
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].line, Some(4));
        assert!(issues[0].message.contains("expected"));
    }

    #[test]
    fn exact_line_limit_is_accepted_and_over_limit_is_reported_not_parsed() {
        let issues = scan_with_small_reads(b"12345678\n123456789", 8, 2, |_| Vec::new());
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].line, Some(2));
        assert!(issues[0].message.contains("8 字节验证上限"));
        assert!(issues[0].message.contains("未校验"));
    }

    #[test]
    fn oversized_whitespace_is_drained_without_allocating_a_line_or_false_issue() {
        let content = b"         \t \n\t\r\n1\n";
        let mut validated = 0usize;
        let issues = scan_with_small_reads(content, 4, 2, |_| {
            validated += 1;
            Vec::new()
        });
        assert!(issues.is_empty());
        assert_eq!(validated, 1, "only the final short nonblank line is parsed");
    }

    #[test]
    fn oversized_validation_failure_is_reported_for_whitespace_prefixed_content() {
        let issues = scan_with_small_reads(b"     secret\nok\n", 8, 2, |_| Vec::new());
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].line, Some(1));
        assert!(issues[0].message.contains("验证上限"));
    }
}
