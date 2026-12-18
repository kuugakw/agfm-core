//! AGFM Core — 面向本地 / 离线 AI 应用与 Agent 的分层记忆引擎。
#![forbid(unsafe_code)]
//!
//! - 纯 Rust、纯文件（JSON / JSONL）、无网络、无向量数据库依赖；
//! - 入口是 [`MemoryHub`]；
//! - 完整文档见仓库 README 与 `docs/DESIGN.md`。
//!
//! ```
//! use agfm_core::{MemoryHub, RememberRequest, SearchOptions};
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
//! # Ok(())
//! # }
//! ```

pub mod archival;
pub mod behavior;
pub mod config;
pub mod context;
pub mod decision;
pub mod doctor;
pub mod error;
pub mod hub;
pub mod knowledge;
mod lock;
pub mod model;
pub mod snapshot;
pub mod staging;
pub mod text;
pub mod util;

pub use archival::{ArchivalStats, ArchivalStore};
pub use behavior::{Behavior, BehaviorStore, BehaviorTransition};
pub use config::Config;
pub use context::{ContextEntry, ContextInfo, ContextState, ContextWindow};
pub use decision::{DecisionAudit, DecisionGate, DecisionRequest, DecisionReview, DecisionStore};
pub use doctor::{diagnose_workspace, DoctorReport, HealthIssue};
pub use error::{MemoryError, Result};
pub use hub::{
    CleanupReport, HubStats, MemoryHub, FORMAT_NAME, LEGACY_FORMAT_NAME, SCHEMA_VERSION,
};
pub use knowledge::{
    ConflictReason, Evidence, KnowledgeChange, KnowledgeDoc, KnowledgeStore, KnowledgeUpdate,
    RememberRequest, RememberResult, RememberStatus, SearchHit, SearchOptions,
};
pub use model::{
    ArchiveCategory, BehaviorStatus, CoarseType, Provenance, ReviewOutcome, RiskLevel, SearchMode,
    VerifyStatus,
};
pub use snapshot::{Snapshot, SnapshotContext, SnapshotMeta, SnapshotStore};
pub use staging::{
    CorruptLine, CurrentFileInfo, StageOptions, StagingLog, StagingRecord, StagingScan,
};
