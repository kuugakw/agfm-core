//! 第三层记忆：精确状态快照（Snapshot）。
//!
//! - 快照是全量 JSON 状态 dump，按 `snapshot_id` 精确恢复，不做语义检索；
//! - 可额外保存上下文窗口原文（结构化 [`ContextState`]；也兼容读取原型写出的纯文本 `context`）；
//! - 快照名会脱敏后用于文件名，原始名称保留在内容里；
//! - 同一秒内创建同名快照自动追加序号，不覆盖已有文件；
//! - 通过“临时文件 + fsync + rename”原子写入。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{Datelike, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::context::ContextState;
use crate::error::{MemoryError, Result};
use crate::util;

/// 快照中保存的上下文：新版是结构化状态，旧版原型是纯文本。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SnapshotContext {
    /// 结构化上下文状态（Rust 版）。
    State(ContextState),
    /// 旧版原型保存的原始上下文文本。
    LegacyText(String),
}

/// 一个完整快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// 快照 ID（也是文件名主干）。
    pub snapshot_id: String,
    /// 创建时传入的原始名称。
    pub name: String,
    /// 创建时间（RFC 3339）。
    pub timestamp: String,
    /// 全量状态对象。
    pub state: Value,
    /// 可选的上下文窗口。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<SnapshotContext>,
    /// 可选元数据。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

/// 快照的列表元信息。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SnapshotMeta {
    /// 快照 ID。
    pub snapshot_id: String,
    /// 快照文件路径。
    pub file_path: PathBuf,
    /// 原始名称。
    pub name: String,
    /// 创建时间。
    pub timestamp: String,
    /// `state` 顶层字段数。
    pub state_size: usize,
    /// 是否保存了上下文。
    pub has_context: bool,
}

/// 快照存储。
pub struct SnapshotStore {
    dir: PathBuf,
}

impl SnapshotStore {
    /// 打开（或创建）`<workspace>/snapshots/`。
    pub fn new(workspace: &Path) -> Result<Self> {
        let dir = workspace.join("snapshots");
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    /// 快照目录。
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path_for(&self, snapshot_id: &str) -> PathBuf {
        self.dir.join(format!("{snapshot_id}.json"))
    }

    /// 按写入时间从旧到新返回所有快照 ID。
    fn ids(&self) -> Result<Vec<String>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };
        let mut items: Vec<(SystemTime, String)> = Vec::new();
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let Some(stem) = path.file_stem() else {
                continue;
            };
            let modified = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            items.push((modified, stem.to_string_lossy().into_owned()));
        }
        items.sort();
        Ok(items.into_iter().map(|(_, id)| id).collect())
    }

    /// 创建一个快照。
    ///
    /// `state` 必须是 JSON 对象；`context` 由 `MemoryHub` 传入当前上下文状态。
    pub fn create(
        &self,
        name: &str,
        state: &Value,
        context: Option<SnapshotContext>,
        metadata: Option<Value>,
    ) -> Result<SnapshotMeta> {
        if name.trim().is_empty() {
            return Err(MemoryError::InvalidInput("name 必须为非空字符串".into()));
        }
        if !state.is_object() {
            return Err(MemoryError::InvalidInput(
                "state 必须是 JSON 对象（dict）".into(),
            ));
        }
        let now = util::now_local();
        let stem = util::safe_stem(name, "snapshot");
        let base_id = format!(
            "{stem}_{:04}{:02}{:02}_{:02}{:02}{:02}",
            now.year(),
            now.month(),
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        );
        let mut snapshot_id = base_id.clone();
        let mut suffix = 1u32;
        while self.path_for(&snapshot_id).exists() {
            suffix += 1;
            snapshot_id = format!("{base_id}_{suffix}");
        }
        let timestamp = util::format_timestamp(now);
        let snapshot = Snapshot {
            snapshot_id: snapshot_id.clone(),
            name: name.to_string(),
            timestamp: timestamp.clone(),
            state: state.clone(),
            context,
            metadata,
        };
        let file_path = self.path_for(&snapshot_id);
        util::write_json_atomic(&file_path, &snapshot)?;
        Ok(SnapshotMeta {
            snapshot_id,
            file_path,
            name: snapshot.name.clone(),
            timestamp,
            state_size: state.as_object().map_or(0, |map| map.len()),
            has_context: snapshot.context.is_some(),
        })
    }

    fn read_by_id(&self, snapshot_id: &str) -> Result<Option<Snapshot>> {
        if !is_safe_snapshot_id(snapshot_id) {
            return Ok(None);
        }
        let path = self.path_for(snapshot_id);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path)?;
        match serde_json::from_slice::<Snapshot>(&bytes) {
            Ok(snapshot) => Ok(Some(snapshot)),
            Err(err) => Err(MemoryError::Corrupt(format!(
                "解析快照 {} 失败: {err}",
                path.display()
            ))),
        }
    }

    /// 按精确 ID、名称（取最新）或 ID 前缀（取最新）解析 snapshot_id。
    fn resolve_id(&self, id_or_name: &str) -> Result<Option<String>> {
        if id_or_name.is_empty() {
            return Ok(None);
        }
        let ids = self.ids()?;
        if ids.iter().any(|id| id == id_or_name) {
            return Ok(Some(id_or_name.to_string()));
        }
        let mut by_name: Option<String> = None;
        for id in &ids {
            if let Ok(Some(snapshot)) = self.read_by_id(id) {
                if snapshot.name == id_or_name {
                    by_name = Some(id.clone());
                }
            }
        }
        if by_name.is_some() {
            return Ok(by_name);
        }
        let mut by_prefix: Option<String> = None;
        for id in &ids {
            if id.starts_with(id_or_name) {
                by_prefix = Some(id.clone());
            }
        }
        Ok(by_prefix)
    }

    /// 按 ID / 名称读取完整快照；找不到返回 `Ok(None)`。
    pub fn load(&self, id_or_name: &str) -> Result<Option<Snapshot>> {
        match self.resolve_id(id_or_name)? {
            Some(id) => self.read_by_id(&id),
            None => Ok(None),
        }
    }

    /// 按 ID / 名称恢复快照中的状态对象；找不到返回 `Ok(None)`。
    pub fn restore_state(&self, id_or_name: &str) -> Result<Option<Value>> {
        Ok(self.load(id_or_name)?.map(|snapshot| snapshot.state))
    }

    /// 列出所有快照元信息（按创建时间从旧到新；损坏文件被跳过，由 `doctor()` 报告）。
    pub fn list(&self) -> Result<Vec<SnapshotMeta>> {
        let mut metas = Vec::new();
        for id in self.ids()? {
            let Ok(Some(snapshot)) = self.read_by_id(&id) else {
                continue;
            };
            metas.push(SnapshotMeta {
                snapshot_id: snapshot.snapshot_id,
                file_path: self.path_for(&id),
                name: snapshot.name,
                timestamp: snapshot.timestamp,
                state_size: snapshot.state.as_object().map_or(0, |map| map.len()),
                has_context: snapshot.context.is_some(),
            });
        }
        Ok(metas)
    }

    /// 按精确 snapshot_id 删除快照。
    pub fn delete(&self, snapshot_id: &str) -> Result<bool> {
        if !is_safe_snapshot_id(snapshot_id) {
            return Ok(false);
        }
        let path = self.path_for(snapshot_id);
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(err.into()),
        }
    }

    /// 删除所有快照文件；返回删除的数量。
    pub fn clear_all(&self) -> Result<usize> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(err) => return Err(err.into()),
        };
        let mut removed = 0;
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                match fs::remove_file(&path) {
                    Ok(()) => removed += 1,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err.into()),
                }
            }
        }
        Ok(removed)
    }
}

fn is_safe_snapshot_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_snapshot_id_rejects_path_components() {
        assert!(is_safe_snapshot_id("before_delete_20261217_190000"));
        assert!(!is_safe_snapshot_id("../evil"));
        assert!(!is_safe_snapshot_id("a/b"));
        assert!(!is_safe_snapshot_id(""));
    }
}
