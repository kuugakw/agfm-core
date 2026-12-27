//! 0.8：显式、opt-in 的资源配额。
//!
//! 默认 [`QuotaPolicy::default`] 全部为 `None`（不设上限），保持旧行为。
//! 配额在写入前检查；超限返回 [`MemoryError::QuotaExceeded`]，不修改磁盘或内存。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::error::{MemoryError, Result};

/// 启用 `Config::persist_quota_policy` 后，运行时配额策略在工作区根目录的持久化文件名。
pub(crate) const QUOTA_POLICY_FILE: &str = "quota_policy.json";

/// 写侧资源配额；所有字段 `None` 表示不限制。
///
/// 配额只约束**新写入 / 更新后**的状态，不拒绝打开已有的超限 workspace：
/// 已合法落盘的数据仍可读取、检索、导出 / 删除；更新后大小超过 `max_record_bytes` 会被拒绝。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaPolicy {
    /// 每个命名空间最多保存的知识文档数（含软归档文档）。
    pub max_knowledge_docs_per_namespace: Option<usize>,
    /// 每个命名空间最多保存的 Episode 数（含已撤回 / 已被更正的旧事件）。
    pub max_episodes_per_namespace: Option<usize>,
    /// 单条知识文档或 Episode 的持久化 JSON 字节数上限（不含这些额度以外的 store）。
    pub max_record_bytes: Option<usize>,
    /// 知识文档 + Episode 的**合计**持久化 JSON 字节上限（不含其他 store、检查点备份与临时事务目录）。
    pub max_total_record_bytes: Option<u64>,
    /// 单次 [`crate::MemoryHub::write_batch`] 最多接受的操作数。
    pub max_batch_operations: Option<usize>,
}

impl QuotaPolicy {
    /// 不设任何上限的默认策略。
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置每命名空间知识文档数上限。
    pub fn with_max_knowledge_docs_per_namespace(mut self, limit: usize) -> Self {
        self.max_knowledge_docs_per_namespace = Some(limit);
        self
    }

    /// 设置每命名空间 Episode 数上限。
    pub fn with_max_episodes_per_namespace(mut self, limit: usize) -> Self {
        self.max_episodes_per_namespace = Some(limit);
        self
    }

    /// 设置单条知识 / Episode 持久化 JSON 字节上限。
    pub fn with_max_record_bytes(mut self, limit: usize) -> Self {
        self.max_record_bytes = Some(limit);
        self
    }

    /// 设置知识 + Episode 合计持久化 JSON 字节上限。
    pub fn with_max_total_record_bytes(mut self, limit: u64) -> Self {
        self.max_total_record_bytes = Some(limit);
        self
    }

    /// 设置单次批量操作数上限（`write_batch` 的写入与删除都计数）。
    pub fn with_max_batch_operations(mut self, limit: usize) -> Self {
        self.max_batch_operations = Some(limit);
        self
    }

    pub(crate) fn validate(&self) -> Result<()> {
        for (name, value) in [
            (
                "max_knowledge_docs_per_namespace",
                self.max_knowledge_docs_per_namespace,
            ),
            (
                "max_episodes_per_namespace",
                self.max_episodes_per_namespace,
            ),
            ("max_record_bytes", self.max_record_bytes),
            ("max_batch_operations", self.max_batch_operations),
        ] {
            if value == Some(0) {
                return Err(MemoryError::Config(format!(
                    "{name} 必须大于 0（None 表示不限制）"
                )));
            }
        }
        if self.max_total_record_bytes == Some(0) {
            return Err(MemoryError::Config(
                "max_total_record_bytes 必须大于 0（None 表示不限制）".into(),
            ));
        }
        Ok(())
    }
}

/// 当前知识 + Episode 的配额使用量快照（只读观测，不包含其他 Store / 磁盘文件）。
///
/// 计数包含软归档、已撤回 / 已被更正的旧事件；字节数是按实际持久化格式（pretty JSON + 换行）
/// 序列化当前已加载记录后的规范字节数，与 `QuotaPolicy` 的写侧检查使用同一口径。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaUsage {
    /// 各命名空间当前加载的知识文档数。
    pub knowledge_docs_by_namespace: BTreeMap<String, usize>,
    /// 各命名空间当前加载的 Episode 数（含撤回 / 更正的旧事件）。
    pub episodes_by_namespace: BTreeMap<String, usize>,
    /// 知识文档合计规范持久化 JSON 字节数。
    pub knowledge_bytes: u64,
    /// Episode 合计规范持久化 JSON 字节数。
    pub episode_bytes: u64,
    /// 两个 Store 的合计字节数，即 `max_total_record_bytes` 使用的账本口径。
    pub total_record_bytes: u64,
}

/// 一条知识或 Episode 按实际落盘格式（pretty JSON + 换行）编码后的字节数。
pub(crate) fn persisted_json_len<T: Serialize>(value: &T) -> Result<u64> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes.len() as u64)
}

/// 读取可选的持久化配额策略；不存在返回 `None`，文件损坏返回 `Corrupt`，非法限额返回 `Config`。
pub(crate) fn load_persisted_policy(workspace: &Path) -> Result<Option<QuotaPolicy>> {
    let path = workspace.join(QUOTA_POLICY_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let policy: QuotaPolicy = serde_json::from_slice(&bytes)
        .map_err(|err| MemoryError::Corrupt(format!("解析 {} 失败: {err}", path.display())))?;
    policy.validate()?;
    Ok(Some(policy))
}

/// 原子写入配额策略文件；仅由 `MemoryHub::set_quota_policy` 在配置启用持久化时调用。
pub(crate) fn persist_policy(workspace: &Path, policy: &QuotaPolicy) -> Result<()> {
    crate::util::write_json_atomic(&workspace.join(QUOTA_POLICY_FILE), policy)
}

/// 知识 Store 与 Episode Store 共享的聚合字节账本。
///
/// 所有 Store 写都要求 `&mut self`（且 `MemoryHub` 只有单写者），所以“检查后写盘、成功再提交”
/// 不会与其他写交错。使用原子整数只是为了让两个 Store 持有同一份内部可变账本。
#[derive(Debug)]
pub(crate) struct RecordBudget {
    limit: u64,
    used: AtomicU64,
}

impl RecordBudget {
    pub(crate) fn new(limit: u64, used: u64) -> Arc<Self> {
        Arc::new(Self {
            limit,
            used: AtomicU64::new(used),
        })
    }

    /// 检查把一条已存在记录（或新记录 `old = 0`）变成 `new` 字节后是否仍在上限内。
    pub(crate) fn check_replace(&self, old: u64, new: u64) -> Result<()> {
        let current = self.used.load(Ordering::SeqCst);
        let next = current
            .saturating_sub(old)
            .checked_add(new)
            .ok_or_else(|| MemoryError::QuotaExceeded("知识 / Episode 合计字节数溢出".into()))?;
        if next > self.limit {
            return Err(MemoryError::QuotaExceeded(format!(
                "知识 / Episode 合计持久化状态将达 {next} 字节，超过 max_total_record_bytes={}",
                self.limit
            )));
        }
        Ok(())
    }

    pub(crate) fn commit_replace(&self, old: u64, new: u64) {
        self.update_used(|current| current.saturating_sub(old).saturating_add(new));
    }

    pub(crate) fn release(&self, bytes: u64) {
        self.update_used(|current| current.saturating_sub(bytes));
    }

    pub(crate) fn reset(&self) {
        self.used.store(0, Ordering::SeqCst);
    }

    fn update_used(&self, update: impl Fn(u64) -> u64) {
        let mut current = self.used.load(Ordering::SeqCst);
        loop {
            let next = update(current);
            match self
                .used
                .compare_exchange(current, next, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return,
                Err(actual) => current = actual,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_limits_are_rejected_and_none_means_unlimited() {
        assert!(QuotaPolicy::default().validate().is_ok());
        assert!(QuotaPolicy::new()
            .with_max_knowledge_docs_per_namespace(1)
            .with_max_episodes_per_namespace(2)
            .with_max_record_bytes(3)
            .with_max_total_record_bytes(5)
            .with_max_batch_operations(4)
            .validate()
            .is_ok());
        for policy in [
            QuotaPolicy::new().with_max_knowledge_docs_per_namespace(0),
            QuotaPolicy::new().with_max_episodes_per_namespace(0),
            QuotaPolicy::new().with_max_record_bytes(0),
            QuotaPolicy::new().with_max_total_record_bytes(0),
            QuotaPolicy::new().with_max_batch_operations(0),
        ] {
            assert!(matches!(policy.validate(), Err(MemoryError::Config(_))));
        }
    }
}
