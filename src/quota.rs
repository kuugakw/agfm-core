//! 0.8：显式、opt-in 的资源配额。
//!
//! 默认 [`QuotaPolicy::default`] 全部为 `None`（不设上限），保持旧行为。
//! 配额在写入前检查；超限返回 [`MemoryError::QuotaExceeded`]，不修改磁盘或内存。

use serde::{Deserialize, Serialize};

use crate::error::{MemoryError, Result};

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

    /// 设置单次批量写操作数上限。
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
        Ok(())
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
            .with_max_batch_operations(4)
            .validate()
            .is_ok());
        for policy in [
            QuotaPolicy::new().with_max_knowledge_docs_per_namespace(0),
            QuotaPolicy::new().with_max_episodes_per_namespace(0),
            QuotaPolicy::new().with_max_record_bytes(0),
            QuotaPolicy::new().with_max_batch_operations(0),
        ] {
            assert!(matches!(policy.validate(), Err(MemoryError::Config(_))));
        }
    }
}
