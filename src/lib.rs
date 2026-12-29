//! AGFM Core — 面向本地 / 离线 AI 应用与 Agent 的分层记忆引擎。
#![forbid(unsafe_code)]
//!
//! - 纯 Rust、纯文件（JSON / JSONL）、无网络、无向量数据库依赖；
//! - 入口是 [`MemoryHub`]；
//! - **本质是通用记忆内核**：OS 是当前的方向与广度来源，不是领域限定——隔离、回收、恢复、审计、稳定接口，
//!   插件、游戏、Agent、本地服务同样需要；
//! - 0.2.0 起提供 OS 方向的**保护域**：命名空间（`KnowledgeDoc.namespace`）、能力令牌
//!   （[`GrantRequest`] / [`AccessRight`]）、受限会话 [`MemorySession`] 与访问审计 [`AccessAuditEvent`]；
//! - 0.3 起加入**生命周期与回收**：重要度 / `pinned` / 软归档、逻辑时钟驱动的
//!   `sweep_lifecycle` 预览与应用、`reinforce_knowledge` 强化与复活（见 [`lifecycle`]）；
//! - 0.4 起加入**通用事件记忆**：[`Episode`]、参与者角色、直接因果、撤回 / 更正、
//!   显式巩固为知识（见 [`episode`] / [`consolidation`]）；
//! - 0.5 起加入**概念关系图**：[`Concept`] / [`Relation`] / [`AssociationOptions`] 的有界多跳联想，
//!   知识文档用 `concepts` 引用概念（见 [`graph`]）；
//! - 0.6 起加入**全量记忆检查点与时间线分支**：保存 / 恢复全部业务层，命名分支保留独立检查点头
//!   （见 [`checkpoint`]；不包含 `access/` 保护域、`meta.json` 与锁）；
//! - 0.8 起加入**写侧资源配额与有限批量写 / 删事务**：[`QuotaPolicy`]、[`QuotaUsage`]、[`BatchWrite`]、
//!   [`BatchReport`] 与 [`MemoryHub::write_batch`]；[`WorkspaceUsage`] /
//!   [`MemoryHub::workspace_usage`] 观测全部 workspace 常规文件占用（非配额）；[`MemoryHub::set_quota_policy`]
//!   可运行时替换策略，`Config.persist_quota_policy` 可选持久化到 `quota_policy.json`；poisoned 的拒绝范围覆盖 `close`；
//! - 文档总索引见 `docs/README.md`；使用手册 `docs/USAGE.md`，CLI `docs/CLI.md`，设计说明 `docs/DESIGN.md`。
//!
//! ```
//! use agfm_core::{AccessRight, GrantRequest, MemoryHub, RememberRequest, SearchOptions};
//!
//! # fn main() -> Result<(), agfm_core::MemoryError> {
//! let dir = tempfile::tempdir()?;
//! let mut hub = MemoryHub::open(dir.path())?;
//! hub.stage_action("打开设置页", Default::default())?;
//! let stats = hub.process_archival(None)?;
//! assert_eq!(stats.archived, 1);
//!
//! let result = hub.remember(RememberRequest::new("服务默认端口是 8080", "system_facts"))?;
//! assert!(result.is_written());
//! let hits = hub.search("默认端口", &SearchOptions::default())?;
//! assert!(!hits.is_empty());
//!
//! // 保护域：命名空间互相隔离，能力令牌只带被显式授予的权利。
//! hub.create_namespace("alpha")?;
//! hub.remember(RememberRequest::new("alpha 端口是 7000", "system_facts").namespace("alpha"))?;
//! let grant = hub.grant_capability(
//!     GrantRequest::new("reader").right(AccessRight::Read).namespace("alpha"),
//! )?;
//! let mut session = hub.session(&grant.token)?;
//! let outcome = session.search("端口", &SearchOptions::default())?;
//! assert!(outcome.hits.iter().all(|hit| hit.namespace == "alpha"));
//! # Ok(())
//! # }
//! ```

pub mod access;
pub mod archival;
pub mod batch;
pub mod behavior;
pub mod checkpoint;
pub mod config;
pub mod consolidation;
pub mod context;
pub mod decision;
pub mod derivation;
pub mod doctor;
pub mod episode;
pub mod erasure;
pub mod error;
pub mod graph;
pub mod hub;
pub mod knowledge;
pub mod lifecycle;
mod lock;
pub mod maintenance;
pub mod model;
pub mod quality;
pub mod quota;
pub mod recall;
pub mod snapshot;
pub mod staging;
pub mod text;
pub mod usage;
pub mod util;

pub use access::{
    AccessAuditEvent, AccessAuditKind, AccessRight, CapabilityInfo, GrantRequest,
    GrantedCapability, MemorySession, NamespaceInfo, DEFAULT_NAMESPACE, MAX_LABEL_CHARS,
    MAX_NAMESPACE_LEN,
};
pub use archival::{ArchivalStats, ArchivalStore};
pub use batch::{BatchOutcome, BatchReport, BatchWrite};
pub use behavior::{Behavior, BehaviorStore, BehaviorTransition};
pub use checkpoint::{
    MemoryBranch, MemoryCheckpoint, MemoryCheckpointStore, MemoryRestoreOptions,
    MemoryRestoreReport,
};
pub use config::Config;
pub use consolidation::{
    ConsolidationItem, ConsolidationOutcome, ConsolidationPolicy, ConsolidationReport,
};
pub use context::{ContextEntry, ContextInfo, ContextState, ContextWindow};
pub use decision::{DecisionAudit, DecisionGate, DecisionRequest, DecisionReview, DecisionStore};
pub use derivation::{
    DerivedEvidenceIssue, DerivedEvidenceState, DerivedMemoryAudit, DerivedMemoryImpact,
    DerivedQuarantineReport,
};
pub use doctor::{
    diagnose_workspace, diagnose_workspace_with_transaction_alert_after, DoctorReport, HealthIssue,
    DEFAULT_TRANSACTION_RESIDUE_ALERT_AFTER_SECONDS,
};
pub use episode::{
    Episode, EpisodeCorrection, EpisodeHit, EpisodeParticipantRole, EpisodeRequest, EpisodeRole,
    EpisodeSearchOptions, EpisodeSearchOutcome, EpisodeStatus, EpisodeStore,
    DEFAULT_EPISODE_IMPORTANCE, DEFAULT_EPISODE_TOP_K, MAX_EPISODE_IMPORTANCE,
    MIN_EPISODE_IMPORTANCE,
};
pub use erasure::ErasureReport;
pub use error::{MemoryError, Result};
pub use graph::{
    AssociatedKnowledge, AssociationOptions, AssociationResult, Concept, ConceptHit,
    ConceptRequest, GraphAssociation, GraphStore, Relation, RelationRequest,
};
pub use hub::{
    CleanupReport, HubStats, MemoryHub, FORMAT_NAME, LEGACY_FORMAT_NAME, SCHEMA_VERSION,
};
pub use knowledge::{
    ClaimTimelineEntry, ConflictReason, Evidence, KnowledgeChange, KnowledgeDoc, KnowledgeStore,
    KnowledgeUpdate, PassageHit, PassageIndexReport, RememberRequest, RememberResult,
    RememberStatus, SearchHit, SearchOptions, SearchOutcome, StructuredConflict,
    StructuredConflictKind,
};
pub use lifecycle::{
    validate_importance, validate_ttl, LifecycleArchiveReason, LifecycleArchivedItem,
    LifecyclePolicy, LifecycleReport, LifecycleStatus, DEFAULT_MEMORY_IMPORTANCE,
    MAX_MEMORY_IMPORTANCE, MIN_MEMORY_IMPORTANCE,
};
pub use maintenance::{MaintenancePolicy, MaintenanceReport};
pub use model::{
    ArchiveCategory, BehaviorStatus, CoarseType, Provenance, ReviewOutcome, RiskLevel, SearchMode,
    VerifyStatus,
};
pub use quality::{
    run_memory_quality_suite, MemoryQualityMetrics, MemoryQualityReport,
    MEMORY_QUALITY_SUITE_VERSION,
};
pub use quota::{QuotaPolicy, QuotaUsage};
pub use recall::{
    EvidenceCitation, EvidenceItem, EvidenceKind, EvidenceOptions, EvidencePack, EvidenceReason,
    EvidenceScore, EvidenceWeights,
};
pub use snapshot::{Snapshot, SnapshotContext, SnapshotMeta, SnapshotStore};
pub use staging::{
    CorruptLine, CurrentFileInfo, StageOptions, StagingLog, StagingRecord, StagingScan,
};
pub use usage::WorkspaceUsage;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;

#[cfg(doctest)]
#[doc = include_str!("../docs/OPERATIONS.md")]
pub struct OperationsExamples;

#[cfg(doctest)]
#[doc = include_str!("../docs/USAGE.md")]
pub struct UsageExamples;
