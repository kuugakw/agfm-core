//! 记忆生命周期：重要度、强化、衰减与不破坏性软归档的共享类型。
//!
//! core 不跑任何后台线程、也不按真实墙钟自动调度：宿主在合适的时刻把自己的**逻辑时钟**
//! 传进来，显式调用 `sweep_lifecycle` 预览 / 应用。归档只把 `status` 改为 `Archived`，
//! 文件和全文原样保留；`reinforce_knowledge` 可重新激活并强化。
//!
//! 它是游戏线 `lifecycle` 与插件「重要度 / TTL」在 OS 通用内核里的汇合点：
//! - 游戏线贡献了重要度衰减、`pinned`、`reinforce` 与可解释的逐条报告；
//! - 插件贡献了显式 TTL、到期软归档不删除的约束；
//! - core 用通用的 `now: i64` 逻辑时钟与文档自带的 `ttl`（相对寿命）表达两者。

use serde::{Deserialize, Serialize};

use crate::error::{MemoryError, Result};

/// 重要度的最小值。
pub const MIN_MEMORY_IMPORTANCE: u8 = 1;
/// 重要度的最大值。
pub const MAX_MEMORY_IMPORTANCE: u8 = 5;
/// 缺省重要度。
pub const DEFAULT_MEMORY_IMPORTANCE: u8 = 3;

/// 生命周期状态；归档不等于删除。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleStatus {
    /// 正常参与默认检索。
    #[default]
    Active,
    /// 软归档：文件与完整内容保留，默认检索跳过，`include_archived(true)` 可查。
    Archived,
}

/// 校验重要度在 `1..=5`。
pub fn validate_importance(importance: u8) -> Result<()> {
    if (MIN_MEMORY_IMPORTANCE..=MAX_MEMORY_IMPORTANCE).contains(&importance) {
        Ok(())
    } else {
        Err(MemoryError::InvalidInput(format!(
            "importance 必须在 {MIN_MEMORY_IMPORTANCE}..={MAX_MEMORY_IMPORTANCE} 范围内"
        )))
    }
}

/// 校验显式 TTL：必须是正的逻辑时钟单位数。
pub fn validate_ttl(ttl: i64) -> Result<()> {
    if ttl > 0 {
        Ok(())
    } else {
        Err(MemoryError::InvalidInput("ttl 必须大于 0".into()))
    }
}

/// 宿主显式提供的衰减 / 归档策略（逻辑时钟单位由宿主定义，内核不解释其物理含义）。
///
/// - `stale_after`：距上次强化（`last_reinforced_at`）多少个时钟单位后开始衰减，每过一个周期
///   有效重要度降 1 级；必须大于 0。没有锚点的文档不衰减。
/// - `archive_at_or_below`：衰减后的有效重要度不高于此值时归档；`0` 关闭“因衰减而归档”。
/// - `archive_expired`：是否归档 `ttl` 已到期的文档（`now >= last_reinforced_at + ttl`）。
///   没有设置 `ttl` 或没有锚点的文档不受影响。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecyclePolicy {
    /// 衰减一个等级所需的时钟刻度数（> 0）。
    pub stale_after: i64,
    /// 衰减后的有效重要度不高于该值时归档；0 表示不因衰减归档。
    pub archive_at_or_below: u8,
    /// 是否归档 TTL 已到期的知识。
    pub archive_expired: bool,
}

impl LifecyclePolicy {
    /// 创建默认策略：每 `stale_after` 个刻度衰减一级，衰减到 1 级才归档，TTL 到期归档。
    pub fn new(stale_after: i64) -> Self {
        Self {
            stale_after,
            archive_at_or_below: 1,
            archive_expired: true,
        }
    }

    /// 设置“衰减后的有效重要度 ≤ 此值”时归档；0 关闭衰减归档。
    pub fn archive_at_or_below(mut self, importance: u8) -> Self {
        self.archive_at_or_below = importance;
        self
    }

    /// 设置是否归档 TTL 已到期的知识。
    pub fn archive_expired(mut self, archive: bool) -> Self {
        self.archive_expired = archive;
        self
    }

    /// 校验策略参数。
    pub fn validate(&self) -> Result<()> {
        if self.stale_after <= 0 {
            return Err(MemoryError::InvalidInput(
                "lifecycle stale_after 必须大于 0".into(),
            ));
        }
        if self.archive_at_or_below > MAX_MEMORY_IMPORTANCE {
            return Err(MemoryError::InvalidInput(format!(
                "archive_at_or_below 必须在 0..={MAX_MEMORY_IMPORTANCE} 范围内"
            )));
        }
        Ok(())
    }
}

/// 为什么被软归档。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleArchiveReason {
    /// 显式 `ttl` 已到期（`last_reinforced_at + ttl <= now`）。
    TtlExpired,
    /// 长期未强化，衰减后的有效重要度触达归档阈值。
    Decayed,
}

/// 报告中的一条归档记录（预览时是“将被归档”）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleArchivedItem {
    /// 知识 `doc_id`。
    pub doc_id: String,
    /// 文档所属命名空间（使用反馈按文档所在命名空间记账）。
    pub namespace: String,
    /// 归档原因。
    pub reason: LifecycleArchiveReason,
    /// 按本次逻辑时间计算的有效重要度（不写回原字段）。
    pub effective_importance: u8,
    /// 距强化锚点已经历的完整衰减周期数。
    pub decay_steps: u32,
}

/// `sweep_lifecycle` 的汇总报告。
///
/// `applied == false`（预览）时，`archived`、`active`、`archived_total` 都是“如果本次应用”
/// 的预计值，磁盘与内存都没有被改动；`applied == true` 时它们是本次调用后的真实值。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleReport {
    /// 本次评估使用的逻辑时钟值。
    pub now: i64,
    /// 是否真的写盘归档（`false` 为只读预览）。
    pub applied: bool,
    /// 本次被（或将被）从 Active 软归档的条目。
    pub archived: Vec<LifecycleArchivedItem>,
    /// 仍为 Active 且 `pinned` 的条目数量：它们跳过自动生命周期归档。
    pub skipped_pinned: usize,
    /// 报告时仍为 Active 的知识数（预览时为预计值）。
    pub active: usize,
    /// 报告时 `status = Archived` 的知识数（预览时为预计值）。
    pub archived_total: usize,
}

/// 计算距强化锚点的完整衰减周期数；锚点为 `None` 表示没有起点，不衰减。
pub(crate) fn decay_steps(anchor: Option<i64>, now: i64, stale_after: i64) -> u32 {
    let Some(anchor) = anchor else {
        return 0;
    };
    if stale_after <= 0 || now <= anchor {
        return 0;
    }
    let elapsed = (now as i128) - (anchor as i128);
    let steps = elapsed / (stale_after as i128);
    steps.clamp(0, u32::MAX as i128) as u32
}

/// 每个衰减周期降低一级，最低保持 1 级；只是计算值，不改写原始重要度。
pub(crate) fn decayed_importance(importance: u8, steps: u32) -> u8 {
    importance
        .saturating_sub(steps.min(u8::MAX as u32) as u8)
        .max(MIN_MEMORY_IMPORTANCE)
}

/// 显式 TTL 是否已在逻辑时间 `now` 到期。
///
/// TTL 从强化锚点 `last_reinforced_at` 起算（每次 `reinforce` 刷新锚点，相当于续期）；
/// 没有 `ttl` 或没有锚点时不计算到期。用 `i128` 避免 `anchor + ttl` 的 i64 溢出。
pub(crate) fn ttl_expired(ttl: Option<i64>, anchor: Option<i64>, now: i64) -> bool {
    let (Some(ttl), Some(anchor)) = (ttl, anchor) else {
        return false;
    };
    ttl > 0 && (now as i128) >= (anchor as i128) + (ttl as i128)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decay_steps_respect_anchor_and_overflow() {
        assert_eq!(decay_steps(None, 1_000, 10), 0);
        assert_eq!(decay_steps(Some(100), 100, 10), 0);
        assert_eq!(decay_steps(Some(100), 99, 10), 0);
        assert_eq!(decay_steps(Some(100), 109, 10), 0);
        assert_eq!(decay_steps(Some(100), 110, 10), 1);
        assert_eq!(decay_steps(Some(100), 135, 10), 3);
        assert_eq!(decay_steps(Some(i64::MIN), i64::MAX, 1), u32::MAX);
        assert_eq!(decay_steps(Some(0), 100, 0), 0);
    }

    #[test]
    fn decayed_importance_never_goes_below_one() {
        assert_eq!(decayed_importance(5, 0), 5);
        assert_eq!(decayed_importance(5, 1), 4);
        assert_eq!(decayed_importance(5, 4), 1);
        assert_eq!(decayed_importance(5, 999), 1);
        assert_eq!(decayed_importance(1, 0), 1);
        assert_eq!(decayed_importance(3, u32::MAX), 1);
    }

    #[test]
    fn ttl_expiry_is_inclusive_and_overflow_safe() {
        assert!(!ttl_expired(None, Some(0), 1_000));
        assert!(!ttl_expired(Some(10), None, 1_000));
        assert!(!ttl_expired(Some(10), Some(100), 109));
        assert!(ttl_expired(Some(10), Some(100), 110));
        assert!(ttl_expired(Some(10), Some(100), 111));
        assert!(!ttl_expired(Some(0), Some(100), 1_000));
        assert!(!ttl_expired(Some(-5), Some(100), 1_000));
        // anchor + ttl 用 i128 计算，不会因为 i64 溢出而误判到期。
        assert!(!ttl_expired(Some(i64::MAX), Some(i64::MAX), i64::MAX));
        assert!(!ttl_expired(Some(i64::MAX), Some(1), i64::MAX));
        assert!(ttl_expired(Some(i64::MAX), Some(0), i64::MAX));
        assert!(ttl_expired(Some(i64::MAX), Some(-1), i64::MAX));
    }

    #[test]
    fn policy_and_importance_validation() {
        assert!(LifecyclePolicy::new(1).validate().is_ok());
        assert!(LifecyclePolicy::new(0).validate().is_err());
        assert!(LifecyclePolicy::new(-3).validate().is_err());
        assert!(LifecyclePolicy::new(1)
            .archive_at_or_below(5)
            .validate()
            .is_ok());
        assert!(LifecyclePolicy::new(1)
            .archive_at_or_below(6)
            .validate()
            .is_err());
        assert!(validate_importance(1).is_ok());
        assert!(validate_importance(5).is_ok());
        assert!(validate_importance(0).is_err());
        assert!(validate_importance(6).is_err());
        assert!(validate_ttl(1).is_ok());
        assert!(validate_ttl(0).is_err());
        assert!(validate_ttl(-1).is_err());
    }
}
