//! 宿主显式调用的确定性维护：隔离失效派生证据、巩固 Episode、软归档遗忘。
//!
//! 不启动后台线程、不读墙钟、不调用模型。每次调用由宿主传入逻辑时钟和策略；
//! 各步骤复用既有审计与事务边界。失败时返回错误，先前步骤可能已写入，可重试。

use serde::{Deserialize, Serialize};

use crate::consolidation::{ConsolidationPolicy, ConsolidationReport};
use crate::derivation::DerivedQuarantineReport;
use crate::error::Result;
use crate::hub::MemoryHub;
use crate::lifecycle::{LifecyclePolicy, LifecycleReport};

/// 一次维护的显式策略；没有启用的步骤跳过。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaintenancePolicy {
    /// 维护使用的宿主逻辑时钟。
    pub now: i64,
    /// 可选的 Episode → 知识巩固策略；`None` 跳过。
    pub consolidation: Option<ConsolidationPolicy>,
    /// 可选的生命周期软归档策略；`None` 跳过。
    pub lifecycle: Option<LifecyclePolicy>,
    /// 是否先把 Episode 来源已失效的 Active 派生知识软归档隔离。
    pub quarantine_invalid_derived: bool,
}

impl MaintenancePolicy {
    /// 只设置逻辑时钟，其余步骤默认关闭。
    pub fn new(now: i64) -> Self {
        Self {
            now,
            consolidation: None,
            lifecycle: None,
            quarantine_invalid_derived: false,
        }
    }

    /// 启用显式 Episode 巩固策略。
    pub fn consolidation(mut self, policy: ConsolidationPolicy) -> Self {
        self.consolidation = Some(policy);
        self
    }

    /// 启用生命周期软归档（遗忘）策略。
    pub fn lifecycle(mut self, policy: LifecyclePolicy) -> Self {
        self.lifecycle = Some(policy);
        self
    }

    /// 启用失效派生知识隔离。
    pub fn quarantine_invalid_derived(mut self, enabled: bool) -> Self {
        self.quarantine_invalid_derived = enabled;
        self
    }
}

/// 各启用步骤的完整报告；未启用步骤为 `None`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaintenanceReport {
    /// 本次使用的宿主逻辑时钟。
    pub now: i64,
    /// 失效派生知识隔离结果（若启用）。
    pub derived: Option<DerivedQuarantineReport>,
    /// Episode 显式巩固结果（若启用）。
    pub consolidation: Option<ConsolidationReport>,
    /// 生命周期软归档结果（若启用）。
    pub lifecycle: Option<LifecycleReport>,
}

impl MemoryHub {
    /// 运行一次确定性的显式维护；不是后台自动任务，也不创建定时器。
    ///
    /// 顺序：先隔离失效 Episode 来源的 Active 派生知识，再用既有确认闸门显式巩固 Episode，
    /// 最后按逻辑时钟执行生命周期软归档。`quarantine_invalid_derived`、巩固和清理都不删除文件；
    /// 三者都幂等或可重试。任一步失败立即返回错误，先前成功步骤不回滚；没有全局跨步骤事务。
    pub fn run_maintenance(&mut self, policy: &MaintenancePolicy) -> Result<MaintenanceReport> {
        self.ensure_usable()?;
        if let Some(lifecycle) = &policy.lifecycle {
            lifecycle.validate()?;
        }
        if let Some(consolidation) = &policy.consolidation {
            consolidation.validate()?;
        }
        let derived = if policy.quarantine_invalid_derived {
            Some(self.quarantine_invalid_derived_memory()?)
        } else {
            None
        };
        let consolidation = match &policy.consolidation {
            Some(step) => Some(self.consolidate_episodes(step)?),
            None => None,
        };
        let lifecycle = match &policy.lifecycle {
            Some(step) => Some(self.sweep_lifecycle(policy.now, step, true)?),
            None => None,
        };
        Ok(MaintenanceReport {
            now: policy.now,
            derived,
            consolidation,
            lifecycle,
        })
    }
}
