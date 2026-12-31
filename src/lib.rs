//! AGFM Core — 面向本地 / 离线 AI 应用与 Agent 的分层记忆引擎。
#![forbid(unsafe_code)]
//!
//! 纯 Rust、纯文件（JSON / JSONL），无网络服务或数据库。入口是 [`MemoryHub`]，写方法需要 `&mut self`，
//! 一个 workspace 同时只有一个持有独占锁的实例。当前发布版是 0.11.2（2026-12-31）。
//!
//! # 从哪里找能力
//!
//! - **过程与工作记忆**：`staging` / `archival` 保存流水与归档；`context` 是有界窗口；`snapshot` 保存调用方 state 与可选上下文。
//! - **知识**：`knowledge` 提供来源治理、冲突确认、修订、标签 / 向量检索与生命周期；写用 `RememberRequest`，
//!   查用 [`MemoryHub::search`]。可改元数据或显式归档，模型自述默认 `verified=false`。
//! - **检索**：`search` 是整篇 BM25 / 哈希向量 / hybrid；`search_passages` 是固定字符窗口；[`recall`] 的
//!   [`MemoryHub::recall_evidence`] 在 token 预算内组合知识、passage、Episode 与图关联并返回理由、引用和分数分解。
//! - **事件与关系**：`episode` 保存参与者、时间、直接因果、撤回 / 更正与显式巩固；`graph` 保存宿主显式维护的概念、加权关系和联想。
//! - **治理**：`access` 提供命名空间、能力令牌、[`MemorySession`] 与审计；`lifecycle` 用宿主逻辑时钟做软归档与强化；
//!   0.10.0 的 `derivation` 审计并隔离引用失效 Episode 的派生知识。
//! - **恢复与写入边界**：`checkpoint` 是全部业务层的完整副本与分支；`snapshot` 不是它的替代。`batch` 的
//!   [`MemoryHub::write_batch`] 对知识 / Episode / 图做有限事务；`quota` 和 [`WorkspaceUsage`] 分别报告记录配额与目录占用。
//!   恢复 / 回滚失败后 hub 可进入 poisoned，必须丢弃句柄重新打开。
//! - **0.11.0 新增能力**：知识可选主张时间字段与 `as_of` 检索、[`MemoryHub::claim_timeline`]、显式 [`MemoryHub::run_maintenance`]、
//!   固定 [`run_memory_quality_suite`]、定向 [`MemoryHub::erase_knowledge`] 与残留报告。
//! - **0.11.1 新增能力**：[`EvidenceOptions::min_trust`] 候选信任下限、JSONL 追加默认逐条同步与
//!   [`Config::sync_jsonl_writes`] 显式退出；CLI 新增 `--min-trust`、`--context-max-tokens` / `--context-eviction-ratio`
//!   与 `--no-sync-jsonl-writes`。schema 7 与协议 v10 不变。
//! - **0.11.2 新增能力**：更保守的默认 token 估算、单查询／多变体的宿主真实计数、宿主查询融合、
//!   [`MemoryHub::render_evidence_for_model`] 可读图证据、只读且有预算的原始历史回找，以及 Basalt 擦除宿主协作。
//!   CLI 新增 `--query-variant`、`evidence --prompt`、`history-search` 与扫描预算；schema 7 与协议 v10 不变。
//!
//! 未用 `pub` 暴露的内部模块是实现细节。完整说明见文档根：`docs/USAGE.md`（逐层用法）、
//! `docs/CLI.md`、`docs/PROTOCOL.md`、`docs/OPERATIONS.md` 与 `docs/DESIGN.md`；文档总索引 `docs/README.md`。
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
pub mod history;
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
pub use history::{
    search_raw_history, search_raw_history_with_options, HistoryCitation, HistoryCorruptLine,
    HistoryLayer, HistoryScanIncomplete, RawHistoryHit, RawHistorySearchOptions,
    RawHistorySearchReport, DEFAULT_HISTORY_MAX_RECORDS, DEFAULT_HISTORY_SCAN_BYTES,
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
