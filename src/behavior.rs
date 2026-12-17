//! 行为三态：`in_progress` / `done` / `retired`，以及状态切换审计日志。
//!
//! 行为模式是“可复用的做事方法”：例如 NPC 的某个应对策略、Agent 的某个处理流程。
//! 每个行为一个 JSON 文件；每次状态变化追加一行到 `workflow/transitions.log`。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{MemoryError, Result};
use crate::model::BehaviorStatus;
use crate::util;

/// 一个行为模式记录。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Behavior {
    /// 唯一标识。
    pub behavior_id: String,
    /// 行为模式（步骤 / 规则）。
    pub pattern: String,
    /// 说明。
    #[serde(default)]
    pub description: String,
    /// 当前状态。
    pub status: BehaviorStatus,
    /// 创建时间。
    pub created_at: String,
    /// 最近更新时间。
    pub updated_at: String,
}

#[derive(Serialize)]
struct Transition {
    timestamp: String,
    behavior_id: String,
    from: BehaviorStatus,
    to: BehaviorStatus,
}

/// 行为三态存储。
pub struct BehaviorStore {
    behaviors_dir: PathBuf,
    transitions_log: PathBuf,
    behaviors: BTreeMap<String, Behavior>,
}

impl BehaviorStore {
    /// 打开（或创建）`<workspace>/workflow/behaviors/` 并加载已有行为。
    pub fn new(workspace: &Path) -> Result<Self> {
        let workflow_dir = workspace.join("workflow");
        let behaviors_dir = workflow_dir.join("behaviors");
        fs::create_dir_all(&behaviors_dir)?;
        let mut store = Self {
            behaviors_dir,
            transitions_log: workflow_dir.join("transitions.log"),
            behaviors: BTreeMap::new(),
        };
        store.load()?;
        Ok(store)
    }

    fn load(&mut self) -> Result<()> {
        self.behaviors.clear();
        let entries = match fs::read_dir(&self.behaviors_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let bytes = fs::read(&path)?;
            let Ok(behavior) = serde_json::from_slice::<Behavior>(&bytes) else {
                continue;
            };
            if behavior.behavior_id.is_empty() {
                continue;
            }
            self.behaviors
                .insert(behavior.behavior_id.clone(), behavior);
        }
        Ok(())
    }

    fn file_path(&self, behavior_id: &str) -> PathBuf {
        self.behaviors_dir.join(format!(
            "{}.json",
            util::hashed_stem(behavior_id, "behavior")
        ))
    }

    /// 注册或更新一个行为模式。
    ///
    /// 已存在时更新 `pattern / description / status`；若状态发生变化会追加审计日志。
    pub fn register(
        &mut self,
        behavior_id: &str,
        pattern: &str,
        description: &str,
        status: BehaviorStatus,
    ) -> Result<Behavior> {
        if behavior_id.trim().is_empty() {
            return Err(MemoryError::InvalidInput(
                "behavior_id 必须为非空字符串".into(),
            ));
        }
        let now = util::now_timestamp();
        let previous = self.behaviors.get(behavior_id).cloned();
        let behavior = match &previous {
            Some(existing) => Behavior {
                behavior_id: existing.behavior_id.clone(),
                pattern: pattern.to_string(),
                description: description.to_string(),
                status,
                created_at: existing.created_at.clone(),
                updated_at: now,
            },
            None => Behavior {
                behavior_id: behavior_id.to_string(),
                pattern: pattern.to_string(),
                description: description.to_string(),
                status,
                created_at: now.clone(),
                updated_at: now,
            },
        };
        util::write_json_atomic(&self.file_path(behavior_id), &behavior)?;
        self.behaviors
            .insert(behavior_id.to_string(), behavior.clone());
        if let Some(existing) = &previous {
            if existing.status != status {
                let transition = Transition {
                    timestamp: util::now_timestamp(),
                    behavior_id: behavior_id.to_string(),
                    from: existing.status,
                    to: status,
                };
                let line = serde_json::to_string(&transition)?;
                util::append_json_lines(&self.transitions_log, &[line])?;
            }
        }
        Ok(behavior)
    }

    /// 更新行为状态；未知 ID 返回 `Ok(false)`。
    pub fn update_status(&mut self, behavior_id: &str, new_status: BehaviorStatus) -> Result<bool> {
        let Some(existing) = self.behaviors.get(behavior_id).cloned() else {
            return Ok(false);
        };
        if existing.status == new_status {
            return Ok(true);
        }
        let mut updated = existing.clone();
        updated.status = new_status;
        updated.updated_at = util::now_timestamp();
        util::write_json_atomic(&self.file_path(behavior_id), &updated)?;
        self.behaviors.insert(behavior_id.to_string(), updated);
        let transition = Transition {
            timestamp: util::now_timestamp(),
            behavior_id: behavior_id.to_string(),
            from: existing.status,
            to: new_status,
        };
        let line = serde_json::to_string(&transition)?;
        util::append_json_lines(&self.transitions_log, &[line])?;
        Ok(true)
    }

    /// 标记为 `in_progress`。
    pub fn activate(&mut self, behavior_id: &str) -> Result<bool> {
        self.update_status(behavior_id, BehaviorStatus::InProgress)
    }

    /// 标记为 `done`。
    pub fn complete(&mut self, behavior_id: &str) -> Result<bool> {
        self.update_status(behavior_id, BehaviorStatus::Done)
    }

    /// 标记为 `retired`。
    pub fn retire(&mut self, behavior_id: &str) -> Result<bool> {
        self.update_status(behavior_id, BehaviorStatus::Retired)
    }

    /// 获取一个行为。
    pub fn get(&self, behavior_id: &str) -> Option<&Behavior> {
        self.behaviors.get(behavior_id)
    }

    /// 列出行为模式（可按状态过滤），按 ID 排序。
    pub fn list(&self, status: Option<BehaviorStatus>) -> Vec<Behavior> {
        self.behaviors
            .values()
            .filter(|behavior| status.is_none_or(|wanted| behavior.status == wanted))
            .cloned()
            .collect()
    }

    /// 删除所有行为文件与切换日志；返回删除的文件数。
    pub fn clear_all(&mut self) -> Result<usize> {
        self.behaviors.clear();
        let mut removed = 0;
        if let Ok(entries) = fs::read_dir(&self.behaviors_dir) {
            for entry in entries {
                let path = entry?.path();
                if path.extension().is_some_and(|ext| ext == "json") {
                    match fs::remove_file(&path) {
                        Ok(()) => removed += 1,
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                        Err(err) => return Err(err.into()),
                    }
                }
            }
        }
        match fs::remove_file(&self.transitions_log) {
            Ok(()) => removed += 1,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        Ok(removed)
    }
}
