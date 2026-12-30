//! 配置项。

use std::path::PathBuf;

use crate::error::{MemoryError, Result};
use crate::quota::QuotaPolicy;

/// 记忆引擎配置。
///
/// 用 `Config::new(workspace)` 取得默认值，再通过 `with_*` 方法覆盖需要的字段。
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// 数据目录（workspace）根路径。
    pub workspace: PathBuf,
    /// 上下文窗口的估算 token 上限。
    pub context_max_tokens: usize,
    /// 超过上限时一次淘汰最旧内容的比例，取值 `(0, 1]`。
    pub context_eviction_ratio: f64,
    /// 临时流水按几小时滚动一次，取值 `1..=24`。
    pub staging_roll_hours: u32,
    /// 知识检索默认返回条数。
    pub rag_top_k: usize,
    /// 是否仅对高风险决策启动正反合审查（中风险在 `false` 时才审查）。
    pub review_high_risk_only: bool,
    /// 清除上下文前是否自动创建快照。
    pub snapshot_on_context_clear: bool,
    /// 临时流水文件保留天数；超过后可被 `full_cleanup` 清理。
    pub retention_days: u32,
    /// 每次 JSONL 追加（流水、归档、访问审计、行为迁移）完成 flush 后是否同步数据到稳定存储；
    /// 默认 `true`，让已返回成功的单条追加不再只停留在进程 / OS 缓存。设为 `false` 可换追加吞吐。
    pub sync_jsonl_writes: bool,
    /// 知识冲突检测的 Jaccard 相似度阈值，取值 `[0, 1]`；`0` 表示关闭相似文本拦截。
    pub conflict_threshold: f64,
    /// hybrid 检索中向量通道在 RRF 融合里的权重（BM25 通道固定为 1.0）。
    pub hybrid_vector_weight: f64,
    /// 知识整篇 / passage 检索、Episode 检索与图关联结果各自的内存 LRU 条目上限；`0` 关闭缓存（也关闭 passage
    /// 窗口分词索引）。缓存按完整参数 / 可读命名空间区分，对应数据写入、删除 / 撤回 / 更正或清空都会失效；
    /// 不影响结果，只减少重复计算。
    pub search_cache_entries: usize,
    /// 0.8 的显式写侧配额；默认全部不限制。
    pub quotas: QuotaPolicy,
    /// 是否把 `set_quota_policy` 的策略持久化到 `<workspace>/quota_policy.json` 并在打开时加载；默认 `false`。
    pub persist_quota_policy: bool,
    /// 可选的 workspace 写入门槛（常规文件总字节）。当前占用达到 / 超过该值时，可能增长磁盘的写入会被
    /// 拒绝为 `QuotaExceeded`；删除、清理、恢复以及只读操作仍可用。这是准入闸门，不保证单次跨线写入绝不超过。
    pub workspace_admission_bytes: Option<u64>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            workspace: PathBuf::from("agfm_core_data"),
            context_max_tokens: 128_000,
            context_eviction_ratio: 0.5,
            staging_roll_hours: 1,
            rag_top_k: 5,
            review_high_risk_only: true,
            snapshot_on_context_clear: true,
            retention_days: 7,
            sync_jsonl_writes: true,
            conflict_threshold: 0.6,
            hybrid_vector_weight: 0.5,
            search_cache_entries: 32,
            quotas: QuotaPolicy::default(),
            persist_quota_policy: false,
            workspace_admission_bytes: None,
        }
    }
}

impl Config {
    /// 使用指定 workspace 的默认配置。
    pub fn new(workspace: impl Into<PathBuf>) -> Self {
        Self {
            workspace: workspace.into(),
            ..Self::default()
        }
    }

    /// 校验所有字段。非法配置返回 [`MemoryError::Config`]。
    pub fn validate(&self) -> Result<()> {
        if self.workspace.as_os_str().is_empty() {
            return Err(MemoryError::Config("workspace 不能为空".into()));
        }
        if self.context_max_tokens == 0 {
            return Err(MemoryError::Config("context_max_tokens 必须大于 0".into()));
        }
        if !(self.context_eviction_ratio.is_finite()
            && self.context_eviction_ratio > 0.0
            && self.context_eviction_ratio <= 1.0)
        {
            return Err(MemoryError::Config(
                "context_eviction_ratio 必须在 (0.0, 1.0] 范围内".into(),
            ));
        }
        if !(1..=24).contains(&self.staging_roll_hours) {
            return Err(MemoryError::Config(
                "staging_roll_hours 必须是 1~24 之间的整数".into(),
            ));
        }
        if self.rag_top_k == 0 {
            return Err(MemoryError::Config("rag_top_k 必须大于 0".into()));
        }
        if self.retention_days == 0 {
            return Err(MemoryError::Config("retention_days 必须大于 0".into()));
        }
        if !(self.conflict_threshold.is_finite() && (0.0..=1.0).contains(&self.conflict_threshold))
        {
            return Err(MemoryError::Config(
                "conflict_threshold 必须在 [0.0, 1.0] 范围内".into(),
            ));
        }
        if !(self.hybrid_vector_weight.is_finite()
            && (0.0..=1.0).contains(&self.hybrid_vector_weight))
        {
            return Err(MemoryError::Config(
                "hybrid_vector_weight 必须在 [0.0, 1.0] 范围内".into(),
            ));
        }
        self.quotas.validate()?;
        if self.workspace_admission_bytes == Some(0) {
            return Err(MemoryError::Config(
                "workspace_admission_bytes 必须大于 0（省略表示不设写入门槛）".into(),
            ));
        }
        Ok(())
    }

    /// 设置上下文 token 上限。
    pub fn with_context_max_tokens(mut self, value: usize) -> Self {
        self.context_max_tokens = value;
        self
    }

    /// 设置超出上限时的淘汰比例。
    pub fn with_context_eviction_ratio(mut self, value: f64) -> Self {
        self.context_eviction_ratio = value;
        self
    }

    /// 设置临时流水滚动小时数。
    pub fn with_staging_roll_hours(mut self, value: u32) -> Self {
        self.staging_roll_hours = value;
        self
    }

    /// 设置检索默认条数。
    pub fn with_rag_top_k(mut self, value: usize) -> Self {
        self.rag_top_k = value;
        self
    }

    /// 设置是否只审查高风险决策。
    pub fn with_review_high_risk_only(mut self, value: bool) -> Self {
        self.review_high_risk_only = value;
        self
    }

    /// 设置清空上下文前是否自动快照。
    pub fn with_snapshot_on_context_clear(mut self, value: bool) -> Self {
        self.snapshot_on_context_clear = value;
        self
    }

    /// 设置临时流水保留天数。
    pub fn with_retention_days(mut self, value: u32) -> Self {
        self.retention_days = value;
        self
    }

    /// 设置 JSONL 追加是否逐条同步到稳定存储。默认开启；关闭后只 flush，进程仍活但真正掉电
    /// 可能丢最后几条已追加记录。本开关不改变 staging 的小时文件格式或轮转边界。
    pub fn with_sync_jsonl_writes(mut self, enabled: bool) -> Self {
        self.sync_jsonl_writes = enabled;
        self
    }

    /// 设置知识相似文本冲突阈值（`0` 关闭相似拦截）。
    pub fn with_conflict_threshold(mut self, value: f64) -> Self {
        self.conflict_threshold = value;
        self
    }

    /// 设置 hybrid 融合中的向量通道权重。
    pub fn with_hybrid_vector_weight(mut self, value: f64) -> Self {
        self.hybrid_vector_weight = value;
        self
    }

    /// 设置知识、Episode 检索与图关联结果各自内存 LRU 的条目上限；`0` 关闭缓存。
    pub fn with_search_cache_entries(mut self, value: usize) -> Self {
        self.search_cache_entries = value;
        self
    }

    /// 设置 0.8 写侧配额（知识 / Episode 计数、单条大小与批量操作数）。
    pub fn with_quota_policy(mut self, quotas: QuotaPolicy) -> Self {
        self.quotas = quotas;
        self
    }

    /// 启用 / 关闭配额策略的 workspace 持久化（默认关闭；启用后 `set_quota_policy` 写
    /// `<workspace>/quota_policy.json`，下次以相同选项打开时优先加载该文件）。
    pub fn with_quota_policy_persistence(mut self, enabled: bool) -> Self {
        self.persist_quota_policy = enabled;
        self
    }

    /// 设置 workspace 写入门槛（常规文件总字节）。达到或超过后，可能增长的写入返回 `QuotaExceeded`；
    /// 删除 / 清理 / 恢复与只读操作仍可用。默认不设门槛。
    pub fn with_workspace_admission_bytes(mut self, limit: u64) -> Self {
        self.workspace_admission_bytes = Some(limit);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        let config = Config::default();
        assert!(config.validate().is_ok());
        assert_eq!(config.context_max_tokens, 128_000);
        assert_eq!(config.rag_top_k, 5);
        assert!(config.snapshot_on_context_clear);
        assert!(config.sync_jsonl_writes);
    }

    #[test]
    fn invalid_values_are_rejected() {
        let bad = [
            Config::new("").with_context_max_tokens(0),
            Config::new("w").with_context_eviction_ratio(0.0),
            Config::new("w").with_context_eviction_ratio(1.5),
            Config::new("w").with_context_eviction_ratio(f64::NAN),
            Config::new("w").with_staging_roll_hours(0),
            Config::new("w").with_staging_roll_hours(25),
            Config::new("w").with_rag_top_k(0),
            Config::new("w").with_retention_days(0),
            Config::new("w").with_conflict_threshold(1.1),
            Config::new("w").with_hybrid_vector_weight(-0.1),
            Config::new("w").with_quota_policy(QuotaPolicy::new().with_max_record_bytes(0)),
            Config::new("w").with_workspace_admission_bytes(0),
        ];
        for config in bad {
            match config.validate() {
                Err(MemoryError::Config(_)) => {}
                other => panic!("expected Config error, got {other:?}"),
            }
        }
    }

    #[test]
    fn builders_apply_values() {
        let config = Config::new("data")
            .with_context_max_tokens(100)
            .with_context_eviction_ratio(0.25)
            .with_staging_roll_hours(6)
            .with_rag_top_k(3)
            .with_review_high_risk_only(false)
            .with_snapshot_on_context_clear(false)
            .with_retention_days(2)
            .with_sync_jsonl_writes(false)
            .with_conflict_threshold(0.0)
            .with_hybrid_vector_weight(0.3)
            .with_quota_policy(QuotaPolicy::new().with_max_batch_operations(8))
            .with_quota_policy_persistence(true)
            .with_workspace_admission_bytes(4096);
        assert!(config.validate().is_ok());
        assert_eq!(config.workspace, PathBuf::from("data"));
        assert_eq!(config.context_max_tokens, 100);
        assert_eq!(config.staging_roll_hours, 6);
        assert!(!config.review_high_risk_only);
        assert!(!config.sync_jsonl_writes);
        assert_eq!(config.conflict_threshold, 0.0);
        assert_eq!(config.quotas.max_batch_operations, Some(8));
        assert!(config.persist_quota_policy);
        assert_eq!(config.workspace_admission_bytes, Some(4096));
    }
}
