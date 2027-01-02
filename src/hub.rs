//! `MemoryHub`：整个记忆引擎的统一入口。
//!
//! 它协调以下存储、工作记忆与治理层：
//! - [`StagingLog`] 临时流水
//! - [`ArchivalStore`] 分类归档
//! - [`SnapshotStore`] 精确状态快照
//! - [`KnowledgeStore`] 知识库 + 本地检索
//! - [`EpisodeStore`] 通用事件记忆（0.4）
//! - [`GraphStore`] 概念关系图与有界多跳联想（0.5）
//! - [`MemoryCheckpointStore`] 全量记忆检查点与时间线分支（0.6）
//! - [`DecisionStore`] 决策审查
//! - [`BehaviorStore`] 行为三态
//! - [`ContextWindow`] 有上界的上下文窗口
//! - `AccessStore`（`crate::access`）保护域：命名空间、能力令牌、访问审计（0.2.0）
//!
//! 打开 workspace 时会获取操作系统级独占文件锁；同一个 workspace 只允许一个
//! `MemoryHub` 实例（同进程 / 跨进程都会得到 [`MemoryError::Locked`]）。

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::access::{
    AccessAuditEvent, AccessStore, CapabilityInfo, GrantRequest, GrantedCapability, MemorySession,
    NamespaceInfo,
};
use crate::archival::{ArchivalStats, ArchivalStore};
use crate::batch::{self, BatchOutcome, BatchReport, BatchTransaction, BatchWrite};
use crate::behavior::{Behavior, BehaviorStore};
use crate::checkpoint::{
    self, MemoryBranch, MemoryCheckpoint, MemoryCheckpointStore, MemoryRestoreOptions,
    MemoryRestoreReport,
};
use crate::config::Config;
use crate::consolidation::{
    ConsolidationItem, ConsolidationOutcome, ConsolidationPolicy, ConsolidationReport,
};
use crate::context::{ContextInfo, ContextWindow};
use crate::decision::{DecisionRequest, DecisionReview, DecisionStore};
use crate::doctor::DoctorReport;
use crate::episode::{
    Episode, EpisodeCorrection, EpisodeHit, EpisodeRequest, EpisodeSearchOptions, EpisodeStore,
};
use crate::error::{MemoryError, Result};
use crate::graph::{
    AssociatedKnowledge, AssociationOptions, AssociationResult, Concept, ConceptRequest,
    GraphStore, Relation, RelationRequest,
};
use crate::knowledge::{
    KnowledgeDoc, KnowledgeStore, KnowledgeUpdate, PassageHit, PassageIndexReport, RememberRequest,
    RememberResult, RememberStatus, SearchHit, SearchOptions,
};
use crate::lifecycle::{LifecyclePolicy, LifecycleReport};
use crate::lock::WorkspaceLock;
use crate::model::{
    ArchiveCategory, BehaviorStatus, CoarseType, RiskLevel, SearchMode, VerifyStatus,
};
use crate::quota::{QuotaPolicy, QuotaUsage, RecordBudget};
use crate::snapshot::{Snapshot, SnapshotContext, SnapshotMeta, SnapshotStore};
use crate::staging::{StageOptions, StagingLog, StagingRecord, StagingScan};
use crate::text;
use crate::usage::WorkspaceUsage;
use crate::util;

/// 当前磁盘格式版本；出现在 `<workspace>/meta.json`。
///
/// v2 起知识文档带 `namespace`、workspace 多出 `access/` 保护域状态。
/// v3 起知识文档带生命周期字段（`importance / pinned / status / reinforcement_count /
/// last_reinforced_at / ttl`）；旧二进制不识别它们，打开 v2 workspace 会先升级 meta 再读取。
/// v4 起新增 `episodes/` 事件目录（通用事件记忆）；旧二进制不识别它，打开 v3 workspace 会先升级 meta。
/// v5 起新增 `graph/` 概念关系图与知识文档的 `concepts` 引用字段；旧二进制不识别它们，打开 v4 会先升级 meta。
/// v6 起新增 `checkpoints/` 全量记忆检查点与分支注册表；旧二进制不识别它们，打开 v5 会先升级 meta。
pub const SCHEMA_VERSION: u64 = 7;
/// 当前磁盘格式的标识名。
pub const FORMAT_NAME: &str = "agfm-core";
/// 更名前的磁盘格式标识。已有 workspace 继续可读，不需要手工改 `meta.json`。
pub const LEGACY_FORMAT_NAME: &str = "ai-game-for-memory";
/// `clear_all` 的事务目录；位于 workspace 根下，不属于业务数据。
const CLEAR_TX_DIR: &str = ".agfm-clear-tx";
const CLEAR_TX_FORMAT: &str = "agfm-clear-transaction";
const CLEAR_TX_VERSION: u32 = 1;
/// clear_all 纳入同一事务的路径（相对 workspace）。meta.json 与文件锁不在其中。
const CLEAR_TARGETS: [&str; 11] = [
    "staging",
    "archival",
    "snapshots",
    "knowledge",
    "episodes",
    "graph",
    "checkpoints",
    "workflow/behaviors",
    "workflow/reviews",
    "workflow/transitions.log",
    "context_state.json",
];

/// 返回磁盘格式标识是否受支持。除当前名称外，也接受旧包名写入的 workspace。
pub(crate) fn is_supported_format(name: &str) -> bool {
    name == FORMAT_NAME || name == LEGACY_FORMAT_NAME
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ClearTxState {
    Preparing,
    Committed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClearTxManifest {
    format: String,
    version: u32,
    state: ClearTxState,
    entries: Vec<String>,
    created_at: String,
}

fn count_files(path: &Path) -> Result<usize> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() {
        return Ok(1);
    }
    let mut count = 0;
    for entry in fs::read_dir(path)? {
        count += count_files(&entry?.path())?;
    }
    Ok(count)
}

/// 把已经移入事务备份的路径按相反顺序移回原位。
fn rollback_clear_moves(
    workspace: &Path,
    tx_dir: &Path,
    entries: &[String],
) -> std::io::Result<()> {
    let backup_dir = tx_dir.join("backup");
    for (index, original) in entries.iter().enumerate().rev() {
        let backup = backup_dir.join(format!("b{index}"));
        match fs::symlink_metadata(&backup) {
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        }
        let destination = workspace.join(original);
        match fs::symlink_metadata(&destination) {
            Ok(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!(
                        "回滚目标 {} 已存在，无法自动恢复事务备份",
                        destination.display()
                    ),
                ));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&backup, &destination)?;
    }
    Ok(())
}

fn load_clear_manifest(tx_dir: &Path) -> Result<Option<ClearTxManifest>> {
    let path = tx_dir.join("manifest.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let manifest: ClearTxManifest = serde_json::from_slice(&bytes)
        .map_err(|err| MemoryError::Corrupt(format!("解析 {} 失败: {err}", path.display())))?;
    if manifest.format != CLEAR_TX_FORMAT || manifest.version != CLEAR_TX_VERSION {
        return Err(MemoryError::Corrupt(format!(
            "{} 不是受支持的 clear_all 事务清单",
            path.display()
        )));
    }
    if manifest
        .entries
        .iter()
        .any(|entry| !CLEAR_TARGETS.contains(&entry.as_str()))
    {
        return Err(MemoryError::Corrupt(format!(
            "{} 含有非 clear_all 目标的路径",
            path.display()
        )));
    }
    Ok(Some(manifest))
}

/// 打开 workspace 时恢复中断的 clear_all 事务。
///
/// - `preparing`：尚未提交，把已移走的业务数据全部移回原位；
/// - `committed`：清理已经提交，仅删除事务备份，业务目录保持为空。
fn recover_clear_transactions(workspace: &Path) -> Result<()> {
    let tx_root = workspace.join(CLEAR_TX_DIR);
    let entries = match fs::read_dir(&tx_root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry?;
        // 恢复扫描不能使用 Path::is_dir()：它把权限 / 共享冲突等 metadata 错误
        // 当成“不是目录”并跳过事务。只有明确读到目录类型才入队。
        if entry.file_type()?.is_dir() {
            dirs.push(entry.path());
        }
    }
    dirs.sort();
    for tx_dir in dirs {
        // 清单是原子写的；确认 NotFound 才能认定还没移动任何数据。权限 /
        // 共享冲突等元数据错误不能当成“没有清单”，否则会先 open 成功，
        // 下一次可读时却回滚并覆盖其间新写入。
        let manifest = match load_clear_manifest(&tx_dir)? {
            Some(manifest) => manifest,
            None => {
                match fs::remove_dir_all(&tx_dir) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err.into()),
                }
                continue;
            }
        };
        if manifest.state == ClearTxState::Preparing {
            rollback_clear_moves(workspace, &tx_dir, &manifest.entries).map_err(|err| {
                MemoryError::Io(std::io::Error::other(format!(
                    "恢复未提交的 clear_all 事务 {} 失败: {err}",
                    tx_dir.display()
                )))
            })?;
        }
        // committed 的数据已经不可见；preparing 已完整回滚。备份现在都只是垃圾。
        match fs::remove_dir_all(&tx_dir) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    let _ = fs::remove_dir(&tx_root);
    Ok(())
}

/// `full_cleanup` 的结果报告。
#[derive(Debug, Clone, Serialize)]
pub struct CleanupReport {
    /// 本次归档统计。
    pub archival: ArchivalStats,
    /// 被清理的过期临时流水文件数（归档失败时为 0）。
    pub expired_staging_removed: usize,
    /// 当前已有归档文件的分类名。
    pub archival_categories: Vec<String>,
    /// 各知识分类的文档数。
    pub knowledge_category_stats: BTreeMap<String, usize>,
    /// 上下文窗口信息。
    pub context_info: ContextInfo,
    /// 当前快照数量。
    pub snapshots: usize,
    /// 当前全量记忆检查点数量。
    pub memory_checkpoints: usize,
}

/// `MemoryHub::stats` 的总体统计。
#[derive(Debug, Clone, Serialize)]
pub struct HubStats {
    /// workspace 路径。
    pub workspace: String,
    /// 临时流水记录总数（已解析成功的）。
    pub staging_records: usize,
    /// 各归档分类的条目数。
    pub archived_by_category: BTreeMap<String, usize>,
    /// 快照数量。
    pub snapshots: usize,
    /// 全量记忆检查点数量。
    pub memory_checkpoints: usize,
    /// 记忆时间线分支数量。
    pub memory_branches: usize,
    /// 当前活动记忆分支。
    pub memory_branch: String,
    /// 知识文档总数。
    pub knowledge_docs: usize,
    /// 各知识分类的文档数。
    pub knowledge_by_category: BTreeMap<String, usize>,
    /// Episode 事件总数（含已撤回 / 已更正的旧事件）。
    pub episodes: usize,
    /// 各命名空间的 Episode 数量。
    pub episodes_by_namespace: BTreeMap<String, usize>,
    /// 概念节点总数。
    pub concepts: usize,
    /// 关系总数。
    pub relations: usize,
    /// 各命名空间的概念数量。
    pub concepts_by_namespace: BTreeMap<String, usize>,
    /// 行为模式数量。
    pub behaviors: usize,
    /// 上下文窗口信息。
    pub context: ContextInfo,
    /// 当前正在写的临时流水文件（未写入过则为 `None`）。
    pub active_staging_file: Option<String>,
    /// 已注册的命名空间数量（含 `default`）。
    pub namespaces: usize,
    /// 当前仍有效（未撤销且未过期）的能力令牌数量。
    pub active_capabilities: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct AssociationCacheKey {
    query: String,
    options: AssociationOptions,
    readable: Option<Vec<String>>,
    graph_generation: u64,
    knowledge_generation: u64,
}

struct AssociationCache {
    capacity: usize,
    entries: VecDeque<(AssociationCacheKey, AssociationResult)>,
}

impl AssociationCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &AssociationCacheKey) -> Option<AssociationResult> {
        let position = self
            .entries
            .iter()
            .position(|(cached_key, _)| cached_key == key)?;
        let (cached_key, result) = self
            .entries
            .remove(position)
            .expect("position came from the same queue");
        let cloned = result.clone();
        self.entries.push_back((cached_key, result));
        Some(cloned)
    }

    fn put(&mut self, key: AssociationCacheKey, result: AssociationResult) {
        if self.capacity == 0 {
            return;
        }
        if let Some(position) = self
            .entries
            .iter()
            .position(|(cached_key, _)| *cached_key == key)
        {
            self.entries.remove(position);
        }
        while self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back((key, result));
    }
}

/// 分层记忆引擎的统一入口。
pub struct MemoryHub {
    config: Config,
    workspace: PathBuf,
    _lock: WorkspaceLock,
    staging: StagingLog,
    archival: ArchivalStore,
    snapshots: SnapshotStore,
    pub(crate) knowledge: KnowledgeStore,
    pub(crate) episodes: EpisodeStore,
    pub(crate) graph: GraphStore,
    checkpoints: MemoryCheckpointStore,
    decisions: DecisionStore,
    behaviors: BehaviorStore,
    context: ContextWindow,
    pub(crate) access: AccessStore,
    /// 恢复 / 清空事务回滚失败后，磁盘状态只能由下一次 open 修复。
    /// 在此之前拒绝所有会改变状态的调用，避免已确认的新写入被延迟回滚删除。
    poisoned: Option<String>,
    /// 图关联结果的三层联查缓存；键含图与知识的变更代次，任一边写入都会自动失配。
    association_cache: RefCell<AssociationCache>,
    /// `write_batch` 的入口准入通过后，其目录备份与批内逐项写不得再次测量同一个门槛。
    workspace_admission_deferred: Cell<bool>,
}

struct LoadedStores {
    staging: StagingLog,
    archival: ArchivalStore,
    snapshots: SnapshotStore,
    knowledge: KnowledgeStore,
    episodes: EpisodeStore,
    graph: GraphStore,
    decisions: DecisionStore,
    behaviors: BehaviorStore,
    context: ContextWindow,
}

impl LoadedStores {
    fn load(config: &Config, workspace: &Path) -> Result<Self> {
        let mut knowledge = KnowledgeStore::new(
            workspace,
            config.rag_top_k,
            config.conflict_threshold,
            config.hybrid_vector_weight,
            config.search_cache_entries,
            config.quotas.max_knowledge_docs_per_namespace,
            config.quotas.max_record_bytes,
        )?;
        let mut episodes = EpisodeStore::new(
            workspace,
            config.search_cache_entries,
            config.quotas.max_episodes_per_namespace,
            config.quotas.max_record_bytes,
        )?;
        attach_record_budget(
            config.quotas.max_total_record_bytes,
            &mut knowledge,
            &mut episodes,
        )?;
        Ok(Self {
            staging: StagingLog::new_with_durability(
                workspace,
                config.staging_roll_hours,
                config.sync_jsonl_writes,
            )?,
            archival: ArchivalStore::new(workspace, config.sync_jsonl_writes)?,
            snapshots: SnapshotStore::new(workspace)?,
            knowledge,
            episodes,
            graph: GraphStore::new(workspace)?,
            decisions: DecisionStore::new(workspace, config.review_high_risk_only)?,
            behaviors: BehaviorStore::new(workspace, config.sync_jsonl_writes)?,
            context: ContextWindow::open(
                workspace,
                config.context_max_tokens,
                config.context_eviction_ratio,
            )?,
        })
    }
}

fn attach_record_budget(
    limit: Option<u64>,
    knowledge: &mut KnowledgeStore,
    episodes: &mut EpisodeStore,
) -> Result<()> {
    let Some(limit) = limit else {
        return Ok(());
    };
    let used = knowledge
        .persisted_state_bytes()?
        .checked_add(episodes.persisted_state_bytes()?)
        .ok_or_else(|| MemoryError::QuotaExceeded("知识 / Episode 合计字节数溢出".into()))?;
    let budget = RecordBudget::new(limit, used);
    knowledge.set_record_budget(Some(budget.clone()));
    episodes.set_record_budget(Some(budget));
    Ok(())
}

impl MemoryHub {
    /// 使用默认配置打开（或创建）一个 workspace。
    pub fn open(workspace: impl AsRef<Path>) -> Result<Self> {
        Self::with_config(Config::new(workspace.as_ref()))
    }

    /// 使用完整配置打开（或创建）一个 workspace。
    pub fn with_config(mut config: Config) -> Result<Self> {
        config.validate()?;
        let workspace = config.workspace.clone();
        fs::create_dir_all(&workspace)?;
        let lock = WorkspaceLock::acquire(&workspace)?;
        if config.persist_quota_policy {
            if let Some(persisted) = crate::quota::load_persisted_policy(&workspace)? {
                // 显式启用持久化时，已存在的策略文件优先于 Config.quotas。
                config.quotas = persisted;
            }
        }

        let meta_path = workspace.join("meta.json");
        let mut meta_to_upgrade: Option<Value> = None;
        match fs::read(&meta_path) {
            Ok(bytes) => {
                let meta: Value = serde_json::from_slice(&bytes).map_err(|err| {
                    MemoryError::Corrupt(format!("解析 {} 失败: {err}", meta_path.display()))
                })?;
                let format = meta.get("format").and_then(Value::as_str);
                if format.is_none_or(|name| !is_supported_format(name)) {
                    return Err(MemoryError::Corrupt(format!(
                        "{} 的 format 不受支持（当前为 {FORMAT_NAME}，兼容 {LEGACY_FORMAT_NAME}）",
                        meta_path.display(),
                    )));
                }
                let version = meta
                    .get("schema_version")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| {
                        MemoryError::Corrupt(format!(
                            "{} 缺少合法的整数 schema_version",
                            meta_path.display()
                        ))
                    })?;
                if version > SCHEMA_VERSION {
                    return Err(MemoryError::UnsupportedFormat(format!(
                        "{} 的 schema_version={version} 高于当前支持的 {SCHEMA_VERSION}",
                        meta_path.display()
                    )));
                }
                if version < SCHEMA_VERSION {
                    meta_to_upgrade = Some(meta);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                util::write_json_atomic(
                    &meta_path,
                    &json!({
                        "format": FORMAT_NAME,
                        "schema_version": SCHEMA_VERSION,
                        "created_at": util::now_timestamp(),
                    }),
                )?;
            }
            Err(err) => return Err(err.into()),
        }

        // 必须在加载各 Store 之前完成中断的恢复 / clear_all / 批量操作事务。
        checkpoint::recover_restore_transactions(&workspace)?;
        recover_clear_transactions(&workspace)?;
        batch::recover_batch_transactions(&workspace)?;

        let loaded = LoadedStores::load(&config, &workspace)?;
        let checkpoints = MemoryCheckpointStore::new(&workspace)?;
        let access = AccessStore::new(&workspace, config.sync_jsonl_writes)?;
        if let Some(mut meta) = meta_to_upgrade {
            // 所有 Store 成功加载后才升级标记；写入失败则本次打开失败且旧标记保持不变。
            meta["schema_version"] = json!(SCHEMA_VERSION);
            util::write_json_atomic(&meta_path, &meta)?;
        }

        let association_cache_entries = config.search_cache_entries;
        Ok(Self {
            config,
            workspace,
            _lock: lock,
            staging: loaded.staging,
            archival: loaded.archival,
            snapshots: loaded.snapshots,
            knowledge: loaded.knowledge,
            episodes: loaded.episodes,
            graph: loaded.graph,
            checkpoints,
            decisions: loaded.decisions,
            behaviors: loaded.behaviors,
            context: loaded.context,
            access,
            poisoned: None,
            association_cache: RefCell::new(AssociationCache::new(association_cache_entries)),
            workspace_admission_deferred: Cell::new(false),
        })
    }

    /// 当前配置。
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// workspace 根路径。
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }

    /// 因恢复 / 清空事务未能回滚而隔离时返回原因；此时必须 drop 后重新 open。
    pub fn poisoned_reason(&self) -> Option<&str> {
        self.poisoned.as_deref()
    }

    pub(crate) fn ensure_usable(&self) -> Result<()> {
        if let Some(reason) = &self.poisoned {
            return Err(MemoryError::Io(std::io::Error::other(format!(
                "MemoryHub 因未完成的恢复事务被隔离：{reason}；请 drop 后重新 open 再继续"
            ))));
        }
        Ok(())
    }

    /// 可选的高水位准入闸门：在可能增长磁盘的操作前重新测量 workspace。
    pub(crate) fn ensure_workspace_admission(&self) -> Result<()> {
        if self.workspace_admission_deferred.get() {
            return Ok(());
        }
        let Some(limit) = self.config.workspace_admission_bytes else {
            return Ok(());
        };
        let usage = self.workspace_usage()?;
        if usage.total_bytes >= limit {
            return Err(MemoryError::QuotaExceeded(format!(
                "workspace 常规文件占用 {} 字节已达到 / 超过写入门槛 {} 字节；只读、删除 / 清理与恢复仍可继续",
                usage.total_bytes, limit
            )));
        }
        Ok(())
    }

    fn poison(&mut self, message: String) -> MemoryError {
        self.poisoned = Some(message.clone());
        MemoryError::Io(std::io::Error::other(message))
    }

    #[cfg(test)]
    pub(crate) fn poison_for_test(&mut self, reason: &str) {
        self.poisoned = Some(reason.to_string());
    }

    // ------------------------------------------------------------------
    // 第一层：临时流水
    // ------------------------------------------------------------------

    /// 追加一条临时流水，并（与原型一致）把它写入上下文窗口。
    ///
    /// 风险 / 验证状态的默认值按类型确定：`error` 默认 `fail` / `medium`，
    /// 其余类型默认 `pending` / `low`；可在 `opts` 里覆盖。
    pub fn stage(
        &mut self,
        coarse_type: CoarseType,
        content: &str,
        opts: StageOptions,
    ) -> Result<StagingRecord> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        let StageOptions {
            source,
            verify_status,
            risk_level,
            metadata,
        } = opts;
        let (default_verify, default_risk) = match coarse_type {
            CoarseType::Error => (VerifyStatus::Fail, RiskLevel::Medium),
            _ => (VerifyStatus::Pending, RiskLevel::Low),
        };
        let verify = verify_status.unwrap_or(default_verify);
        let risk = risk_level.unwrap_or(default_risk);
        let record = self
            .staging
            .append(content, coarse_type, &source, verify, risk, metadata)?;
        if let Err(context_err) = self.context.add(
            &format!("[{}] {}", coarse_type.context_label(), content),
            &source,
        ) {
            // 两个文件无法组成一个真正的原子事务；在 context 保存失败时撤销刚写的流水行，
            // 让调用方看到的 Err 不会留下一条以后会被再次重试的“幽灵记录”。
            return match self.staging.rollback_last() {
                Ok(()) => Err(context_err),
                Err(rollback_err) => {
                    let message = format!(
                        "上下文写入失败（{context_err}），且回滚临时流水失败（{rollback_err}）；临时流水可能保留未进入上下文的记录，必须丢弃句柄并重新打开检查"
                    );
                    Err(self.poison(message))
                }
            };
        }
        Ok(record)
    }

    /// 追加一条动作流水。
    pub fn stage_action(&mut self, content: &str, opts: StageOptions) -> Result<StagingRecord> {
        self.ensure_usable()?;
        self.stage(CoarseType::Action, content, opts)
    }

    /// 追加一条决策流水。
    pub fn stage_decision(&mut self, content: &str, opts: StageOptions) -> Result<StagingRecord> {
        self.ensure_usable()?;
        self.stage(CoarseType::Decision, content, opts)
    }

    /// 追加一条错误流水（默认 `verify_status = fail`、`risk_level = medium`）。
    pub fn stage_error(&mut self, content: &str, opts: StageOptions) -> Result<StagingRecord> {
        self.ensure_usable()?;
        self.stage(CoarseType::Error, content, opts)
    }

    /// 追加一条截图摘要流水。
    pub fn stage_screenshot(&mut self, content: &str, opts: StageOptions) -> Result<StagingRecord> {
        self.ensure_usable()?;
        self.stage(CoarseType::Screenshot, content, opts)
    }

    /// 追加一条推理过程流水。
    pub fn stage_reasoning(&mut self, content: &str, opts: StageOptions) -> Result<StagingRecord> {
        self.ensure_usable()?;
        self.stage(CoarseType::Reasoning, content, opts)
    }

    /// 追加一条状态流水。
    pub fn stage_state(&mut self, content: &str, opts: StageOptions) -> Result<StagingRecord> {
        self.ensure_usable()?;
        self.stage(CoarseType::State, content, opts)
    }

    /// 读取全部临时流水（跳过坏行）。
    pub fn read_all_staging(&self) -> Result<Vec<StagingRecord>> {
        self.staging.read_all()
    }

    /// 扫描全部临时流水，同时拿到坏行信息。
    pub fn scan_staging(&self) -> Result<StagingScan> {
        self.staging.scan()
    }

    /// 只读检索 staging 与 archival 的原始流水正文，不把它们自动提炼为知识。
    ///
    /// 对成功解析的记录使用原始流水语料上的 BM25 词面分，按分数降序、时间戳降序及引用位置稳定打破同分；
    /// 空去重 ID 的记录不会被错误合并，同 ID 副本只留一条并优先引用归档副本。`limit` 必须大于 0，
    /// 只限制返回条数，`match_count` 仍是截断前的命中数。坏行逐条列入 `corrupt` 而不使整个搜索失败；
    /// 文件读取错误原样返回。该方法不写盘、不修补日志、不调用模型。
    ///
    /// 这是宿主私有的工作记忆入口：只在 [`MemoryHub`] 提供，[`MemorySession`]
    /// 与 CLI 能力令牌都无法借它读取 staging / archival。
    pub fn search_raw_history(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<crate::history::RawHistorySearchReport> {
        crate::history::search_raw_history(&self.workspace, query, limit)
    }

    /// 用显式读取字节／非空历史行预算检索原始流水；预算耗尽时报告 `scan_complete=false`。
    ///
    /// 与默认入口一样只在全权 [`MemoryHub`] 提供，`MemorySession` 与能力令牌不能调用。
    /// `match_count` 在扫描不完整时只统计已读前缀，不能当作全归档命中总数。
    pub fn search_raw_history_with_options(
        &self,
        query: &str,
        options: &crate::history::RawHistorySearchOptions,
    ) -> Result<crate::history::RawHistorySearchReport> {
        crate::history::search_raw_history_with_options(&self.workspace, query, options)
    }

    // ------------------------------------------------------------------
    // 第二层：分类归档
    // ------------------------------------------------------------------

    /// 处理临时流水：`category = None` 时按粗分类自动路由，否则全部写入指定分类。
    pub fn process_archival(&mut self, category: Option<ArchiveCategory>) -> Result<ArchivalStats> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.archival.process_staging(&self.staging, category)
    }

    /// 手动把一条流水记录归档到指定分类。
    pub fn archive_to_category(
        &mut self,
        category: ArchiveCategory,
        record: &StagingRecord,
    ) -> Result<bool> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.archival.archive_entry(category, record)
    }

    /// 统计归档条目数（不含 `START_MARKER`）；`None` 统计全部。
    pub fn get_archived_count(&self, category: Option<ArchiveCategory>) -> Result<usize> {
        self.archival.get_archived_count(category)
    }

    /// 列出已有归档文件的分类名。
    pub fn list_archival_categories(&self) -> Result<Vec<String>> {
        self.archival.list_categories()
    }

    // ------------------------------------------------------------------
    // 第三层：快照
    // ------------------------------------------------------------------

    /// 创建全量状态快照。
    ///
    /// - `state = None` 时只记录当前上下文的统计信息；
    /// - `include_context = true` 时把当前上下文窗口原文一并存入快照；
    /// - `state` 必须是 JSON 对象。
    pub fn create_snapshot(
        &mut self,
        name: &str,
        state: Option<Value>,
        include_context: bool,
        metadata: Option<Value>,
    ) -> Result<SnapshotMeta> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        let state = state.unwrap_or_else(|| {
            json!({
                "context_tokens": self.context.current_tokens(),
                "context_entries": self.context.entry_count(),
            })
        });
        let context = if include_context {
            Some(SnapshotContext::State(self.context.state()))
        } else {
            None
        };
        self.snapshots.create(name, &state, context, metadata)
    }

    /// 按 ID / 名称 / ID 前缀恢复快照，返回快照里的 `state`。
    ///
    /// 若快照保存了上下文，会同时精确恢复上下文窗口；找不到返回 `Ok(None)`。
    pub fn restore_snapshot(&mut self, id_or_name: &str) -> Result<Option<Value>> {
        self.ensure_usable()?;
        let Some(snapshot) = self.snapshots.load(id_or_name)? else {
            return Ok(None);
        };
        if let Some(context) = snapshot.context.clone() {
            match context {
                SnapshotContext::State(state) => self.context.restore_state(state)?,
                SnapshotContext::LegacyText(text) => self.context.restore_legacy_text(&text)?,
            }
        }
        Ok(Some(snapshot.state))
    }

    /// 按 ID / 名称读取完整快照（包括 context / metadata）。
    pub fn load_snapshot(&self, id_or_name: &str) -> Result<Option<Snapshot>> {
        self.snapshots.load(id_or_name)
    }

    /// 列出所有快照元信息（从旧到新）。
    pub fn list_snapshots(&self) -> Result<Vec<SnapshotMeta>> {
        self.snapshots.list()
    }

    /// 按精确 snapshot_id 删除快照。
    pub fn delete_snapshot(&mut self, snapshot_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.snapshots.delete(snapshot_id)
    }

    // ------------------------------------------------------------------
    // 全量记忆检查点与时间线分支（0.6）
    // ------------------------------------------------------------------

    /// 保存全部业务记忆层的检查点，而不是只保存上下文或某个业务对象。
    ///
    /// 包含 staging、archival、普通 snapshots、knowledge、episodes、graph、行为 / 决策工作流和
    /// `context_state.json`；不包含检查点本身、`access/` 保护域、元数据、锁和事务目录。
    /// 检查点不可变，名称可重复。
    pub fn create_memory_checkpoint(
        &mut self,
        name: &str,
        message: Option<&str>,
    ) -> Result<MemoryCheckpoint> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.staging.close()?;
        self.checkpoints.create(&self.workspace, name, message)
    }

    /// 列出全部有效检查点（按创建序号升序）。
    pub fn list_memory_checkpoints(&self) -> Vec<MemoryCheckpoint> {
        self.checkpoints.list()
    }

    /// 按精确检查点 ID 或精确名称查找；同名取序号最新的检查点。
    pub fn get_memory_checkpoint(&self, id_or_name: &str) -> Option<MemoryCheckpoint> {
        self.checkpoints.get(id_or_name)
    }

    /// 列出时间线分支及其头指针。
    pub fn list_memory_branches(&self) -> Vec<MemoryBranch> {
        self.checkpoints.branches()
    }

    /// 当前活动的记忆时间线分支名。
    pub fn current_memory_branch(&self) -> &str {
        self.checkpoints.active_branch()
    }

    /// 删除未被分支头或其它检查点父链引用的精确检查点 ID。
    pub fn delete_memory_checkpoint(&mut self, checkpoint_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.checkpoints.delete(checkpoint_id)
    }

    /// 从检查点恢复全部业务记忆层，并重建内存索引。
    ///
    /// 默认先自动保存当前状态（`save_current=true`），再校验检查点每个文件的大小与 SHA-256，
    /// 把旧业务路径移入备份、安装新状态、构建全部新 Store，最后写提交标记。任一步失败都会
    /// 恢复旧文件、旧分支注册表和原内存视图。`branch=None` 回到目标所属分支 / 检查点；
    /// `branch=Some(new_name)` 从目标状态创建并切到新分支，原分支的检查点保持不动。
    pub fn restore_memory_checkpoint(
        &mut self,
        checkpoint_id_or_name: &str,
        options: MemoryRestoreOptions,
    ) -> Result<MemoryRestoreReport> {
        self.ensure_usable()?;
        let target = self.checkpoints.get(checkpoint_id_or_name).ok_or_else(|| {
            MemoryError::NotFound(format!("记忆检查点不存在: {checkpoint_id_or_name}"))
        })?;
        // 先验证目标分支计划，避免无效分支名触发不必要的自动保护检查点。
        self.checkpoints
            .plan_restore(&target, options.branch.as_deref())?;
        let previous_branch = self.checkpoints.active_branch().to_string();
        self.staging.close()?;
        let safety_checkpoint = if options.save_current {
            Some(self.checkpoints.create(
                &self.workspace,
                &format!("before-restore-{}", target.name),
                Some("自动保护：恢复全量记忆检查点之前的当前状态"),
            )?)
        } else {
            None
        };
        let planned = self
            .checkpoints
            .plan_restore(&target, options.branch.as_deref())?;
        let manifest = self
            .checkpoints
            .manifest(&target.checkpoint_id)
            .cloned()
            .ok_or_else(|| {
                MemoryError::Corrupt(format!("检查点 {} 的 manifest 丢失", target.checkpoint_id))
            })?;
        let mut transaction = checkpoint::prepare_restore_transaction(
            &self.workspace,
            &target.checkpoint_id,
            &manifest,
        )?;
        if let Err(err) = transaction.install_restored_state(&self.workspace) {
            if transaction.rollback_failed() {
                self.poisoned = Some(format!(
                    "恢复检查点 {} 失败且回滚未完成：{err}",
                    target.checkpoint_id
                ));
            }
            return Err(err);
        }
        let loaded = match LoadedStores::load(&self.config, &self.workspace) {
            Ok(loaded) => loaded,
            Err(err) => {
                return Err(match transaction.rollback_restored_state(&self.workspace) {
                    Ok(()) => err,
                    Err(rollback_err) => {
                        let message = format!(
                            "恢复后构建 Store 失败（{err}），回滚也失败（{rollback_err}）；下次打开 workspace 会继续恢复事务"
                        );
                        self.poisoned = Some(message.clone());
                        MemoryError::Io(std::io::Error::other(message))
                    }
                });
            }
        };
        if let Err(err) = self.checkpoints.write_planned_registry(&planned) {
            // 新 Store 的 staging 可能持有恢复后文件的打开句柄；Windows 回滚前必须先释放。
            drop(loaded);
            return Err(match transaction.rollback_restored_state(&self.workspace) {
                Ok(()) => err,
                Err(rollback_err) => {
                    let message = format!(
                        "写入恢复后的分支注册表失败（{err}），回滚也失败（{rollback_err}）；下次打开 workspace 会继续恢复事务"
                    );
                    self.poisoned = Some(message.clone());
                    MemoryError::Io(std::io::Error::other(message))
                }
            });
        }
        if let Err(err) = transaction.mark_committed() {
            drop(loaded);
            return Err(match transaction.rollback_restored_state(&self.workspace) {
                Ok(()) => err,
                Err(rollback_err) => {
                    let message = format!(
                        "写恢复事务提交标记失败（{err}），回滚也失败（{rollback_err}）；下次打开 workspace 会继续恢复事务"
                    );
                    self.poisoned = Some(message.clone());
                    MemoryError::Io(std::io::Error::other(message))
                }
            });
        }
        self.checkpoints.replace_registry(planned);
        self.staging = loaded.staging;
        self.archival = loaded.archival;
        self.snapshots = loaded.snapshots;
        self.knowledge = loaded.knowledge;
        self.episodes = loaded.episodes;
        self.graph = loaded.graph;
        self.association_cache.get_mut().entries.clear();
        self.decisions = loaded.decisions;
        self.behaviors = loaded.behaviors;
        self.context = loaded.context;
        transaction.cleanup_after_commit();
        Ok(MemoryRestoreReport {
            checkpoint_id: target.checkpoint_id,
            previous_branch,
            branch: self.checkpoints.active_branch().to_string(),
            safety_checkpoint,
            files_restored: manifest.files.len(),
            bytes_restored: manifest.checkpoint.total_bytes,
        })
    }

    // ------------------------------------------------------------------
    // 知识库 + 检索
    // ------------------------------------------------------------------

    /// 写入一条知识（带冲突闸门，见 [`KnowledgeStore::remember`]）。
    pub fn remember(&mut self, request: RememberRequest) -> Result<RememberResult> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.access.require_namespace(&request.namespace)?;
        self.knowledge.remember(request)
    }

    /// 检索知识。
    pub fn search(&self, query: &str, options: &SearchOptions) -> Result<Vec<SearchHit>> {
        self.knowledge.search(query, options)
    }

    /// 长文档固定字符窗口的词面 passage 检索；参数与返回项见
    /// [`KnowledgeStore::search_passages`]。仅支持 BM25、不使用向量；结果与窗口词频索引在内存中各自有界，
    /// 容量由 `search_cache_entries` 控制。检索本身不写盘；若已有有效的显式持久索引会按需加载。
    pub fn search_passages(
        &self,
        query: &str,
        options: &SearchOptions,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> Result<Vec<PassageHit>> {
        self.knowledge
            .search_passages(query, options, passage_chars, overlap_chars)
    }

    /// 显式预构建并原子持久化当前全部知识的固定窗口词频索引，返回本次新建 / 复用的数量。
    ///
    /// 索引存放在 `knowledge/.agfm-passage-index/`，是可由知识正文重算的派生缓存；后续进程首次 passage 查询
    /// 会在正文 SHA-256、窗口参数、格式版本与索引校验和都匹配时加载，否则忽略并按正文在内存重建。
    /// 每篇文档只保留最近一次预构建的窗口参数。本方法（或 CLI `knowledge build-passage-index`）写全部单篇索引并最后
    /// 写活动参数清单；之后经过准入的知识新增 / 正文改写会按清单参数尽力刷新对应单篇索引，删除清理对应文件。
    /// 普通检索仍不写盘，仅按需读取有效缓存。显式构建受 poisoned / workspace 高水位准入约束；不改变知识、schema、
    /// 结果 LRU 或协议。
    pub fn build_passage_index(
        &mut self,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> Result<PassageIndexReport> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.knowledge
            .build_passage_index(passage_chars, overlap_chars)
    }

    /// 便捷检索（与原型 `rag_search(query, top_k, category, mode)` 对应）。
    pub fn rag_search(
        &self,
        query: &str,
        top_k: Option<usize>,
        category: Option<&str>,
        mode: SearchMode,
    ) -> Result<Vec<SearchHit>> {
        let mut options = SearchOptions::default().mode(mode);
        if let Some(top_k) = top_k {
            options = options.top_k(top_k);
        }
        if let Some(category) = category {
            options = options.category(category);
        }
        self.search(query, &options)
    }

    /// 按 ID 获取一条知识。
    pub fn get_knowledge(&self, doc_id: &str) -> Option<&KnowledgeDoc> {
        self.knowledge.get(doc_id)
    }

    /// 列出知识（可按分类过滤）。
    pub fn list_knowledge(&self, category: Option<&str>) -> Vec<KnowledgeDoc> {
        self.knowledge.list(category)
    }

    /// 确认一条知识（`verified = true`、`provenance = user`、`source = user-confirmed`）。
    pub fn confirm_knowledge(&mut self, doc_id: &str) -> Result<KnowledgeDoc> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.knowledge.confirm(doc_id)
    }

    /// 更新一条已有知识的元数据；正文不变。字段语义见 [`KnowledgeUpdate`]。
    pub fn update_knowledge_metadata(
        &mut self,
        doc_id: &str,
        update: KnowledgeUpdate,
    ) -> Result<KnowledgeDoc> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.knowledge.update_metadata(doc_id, update)
    }

    /// 再次使用 / 接触一条知识：重要度 +1（最高 5）、强化次数 +1、刷新逻辑时钟锚点；
    /// 已软归档的条目重新激活。`now` 不能早于原锚点。见 [`KnowledgeStore::reinforce`]。
    pub fn reinforce_knowledge(&mut self, doc_id: &str, now: i64) -> Result<KnowledgeDoc> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.knowledge.reinforce(doc_id, now)
    }

    /// 按显式逻辑时钟 `now` 与策略预览 / 应用一次生命周期清理：长期未强化而衰减到阈值的
    /// 低重要度知识、以及 TTL 到期的知识被**软归档**（保留全文、默认检索跳过、不删除）。
    /// `apply == false` 只返回报告不改盘；`pinned` 跳过自动归档；不自动删除。
    /// 见 [`KnowledgeStore::sweep_lifecycle`]。
    pub fn sweep_lifecycle(
        &mut self,
        now: i64,
        policy: &LifecyclePolicy,
        apply: bool,
    ) -> Result<LifecycleReport> {
        self.ensure_usable()?;
        if apply {
            self.ensure_workspace_admission()?;
        }
        self.knowledge.sweep_lifecycle(now, policy, apply)
    }

    /// 删除一条知识；返回是否确实删除了。
    pub fn remove_knowledge(&mut self, doc_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.knowledge.remove(doc_id)
    }

    /// 定向硬擦除一条知识及其快照 / 检查点副本、其它知识对它的证据引用。
    ///
    /// 与软归档隔离不同，本方法删除活文件且不写墓碑。包含目标 ID 的快照整份删除；任一检查点
    /// 包含目标时保护性清空全部检查点历史（可能是其它分支的副本）。该方法不覆盖 staging / archival
    /// 日志、访问审计、第三方导出或进程外备份；这些仍需宿主按自己的生命周期清除。重复调用安全。
    pub fn erase_knowledge(&mut self, doc_id: &str) -> Result<crate::erasure::ErasureReport> {
        self.ensure_usable()?;
        if doc_id.trim().is_empty() {
            return Err(MemoryError::InvalidInput("doc_id 必须为非空字符串".into()));
        }
        let snapshots_deleted = {
            let mut ids = Vec::new();
            for meta in self.snapshots.list()? {
                if crate::erasure::file_contains_identifier(&meta.file_path, doc_id)?
                    && self.delete_snapshot(&meta.snapshot_id)?
                {
                    ids.push(meta.snapshot_id);
                }
            }
            ids
        };
        let checkpoints_deleted =
            if crate::erasure::dir_contains_identifier(self.checkpoints.dir(), doc_id)? {
                let ids: Vec<String> = self
                    .checkpoints
                    .list()
                    .into_iter()
                    .map(|checkpoint| checkpoint.checkpoint_id)
                    .collect();
                let dir = self.checkpoints.dir().to_path_buf();
                match fs::remove_dir_all(&dir) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err.into()),
                }
                self.checkpoints.reset_after_clear();
                ids
            } else {
                Vec::new()
            };
        let checkpoint_history_cleared = !checkpoints_deleted.is_empty();
        let episodes_history_cleared =
            if crate::erasure::dir_contains_identifier(&self.workspace.join("episodes"), doc_id)? {
                let dir = self.workspace.join("episodes");
                match fs::remove_dir_all(&dir) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err.into()),
                }
                self.episodes.reset_after_clear();
                fs::create_dir_all(&dir)?;
                true
            } else {
                false
            };
        let graph_history_cleared =
            if crate::erasure::dir_contains_identifier(&self.workspace.join("graph"), doc_id)? {
                let dir = self.workspace.join("graph");
                match fs::remove_dir_all(&dir) {
                    Ok(()) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err.into()),
                }
                self.graph.reset_after_clear();
                true
            } else {
                false
            };
        let doc_removed = self.knowledge.remove(doc_id)?;
        let mut evidence_references_scrubbed = 0usize;
        let mut supersedes_references_cleared = 0usize;
        let mut episode_evidence_references_scrubbed = 0usize;
        for doc in self.knowledge.list(None) {
            let before = doc.evidence.len();
            let evidence: Vec<_> = doc
                .evidence
                .iter()
                .filter(|evidence| {
                    let target_ref = evidence.reference.trim() == doc_id;
                    let orphan_episode = episodes_history_cleared && evidence.kind == "episode";
                    !(target_ref || orphan_episode)
                })
                .cloned()
                .collect();
            let evidence_changed = evidence.len() != before;
            let supersedes_changed = doc.supersedes.as_deref() == Some(doc_id);
            if evidence_changed {
                evidence_references_scrubbed += doc
                    .evidence
                    .iter()
                    .filter(|e| e.reference.trim() == doc_id)
                    .count();
                if episodes_history_cleared {
                    episode_evidence_references_scrubbed +=
                        doc.evidence.iter().filter(|e| e.kind == "episode").count();
                }
            }
            if evidence_changed || supersedes_changed {
                let mut update = crate::knowledge::KnowledgeUpdate::new();
                if evidence_changed {
                    update = update.evidence(evidence);
                }
                if supersedes_changed {
                    supersedes_references_cleared += 1;
                    update = update.clear_supersedes();
                }
                self.knowledge.update_metadata(&doc.doc_id, update)?;
            }
        }
        let review_files_cleared = if crate::erasure::dir_contains_identifier(
            &self.workspace.join("workflow").join("reviews"),
            doc_id,
        )? {
            self.decisions.clear_all()?
        } else {
            0
        };
        let behavior_files_cleared =
            if crate::erasure::dir_contains_identifier(&self.workspace.join("workflow"), doc_id)? {
                self.behaviors.clear_all()?
            } else {
                0
            };
        let staging_files_cleared =
            if crate::erasure::dir_contains_identifier(self.staging.staging_dir(), doc_id)? {
                self.staging.clear_all()?
            } else {
                0
            };
        let archival_files_cleared =
            if crate::erasure::dir_contains_identifier(self.archival.archival_dir(), doc_id)? {
                self.archival.clear_all()?
            } else {
                0
            };
        // 访问审计是自由文本且无内存缓存；含目标时整份删除比逐行保留其余内容更不易遗漏转义形式。
        let access_audit_events_cleared = self.access.clear_audit_if_contains(doc_id)?;
        let context_entries_cleared = if crate::erasure::file_contains_identifier(
            &self.workspace.join("context_state.json"),
            doc_id,
        )
        .unwrap_or(true)
        {
            let entries = self.context.entry_count();
            self.context.clear()?;
            entries
        } else {
            0
        };
        let residual_files = crate::erasure::residual_files(&self.workspace, doc_id)?;
        let verified_clean = self.knowledge.get(doc_id).is_none()
            && self
                .knowledge
                .list(None)
                .iter()
                .all(|doc| doc.evidence.iter().all(|e| e.reference.trim() != doc_id))
            && residual_files.is_empty();
        Ok(crate::erasure::ErasureReport {
            doc_id: doc_id.to_string(),
            doc_removed,
            evidence_references_scrubbed,
            supersedes_references_cleared,
            staging_files_cleared,
            archival_files_cleared,
            access_audit_events_cleared,
            context_entries_cleared,
            episodes_history_cleared,
            episode_evidence_references_scrubbed,
            graph_history_cleared,
            review_files_cleared,
            behavior_files_cleared,
            snapshots_deleted,
            checkpoint_history_cleared,
            checkpoints_deleted,
            residual_files,
            verified_clean,
        })
    }

    /// 读取某命名空间内一个主张槽位的完整版本时间线（含归档和已被取代版本）。
    pub fn claim_timeline(
        &self,
        namespace: &str,
        claim_key: &str,
    ) -> Result<Vec<crate::knowledge::ClaimTimelineEntry>> {
        self.knowledge.claim_timeline(namespace, claim_key)
    }

    /// 当前写侧配额策略（只读）。
    pub fn quota_policy(&self) -> &QuotaPolicy {
        &self.config.quotas
    }

    /// 当前知识 + Episode 的配额使用量快照（计数按命名空间，字节为规范持久化 JSON 字节）。
    pub fn quota_usage(&self) -> Result<QuotaUsage> {
        let knowledge_bytes = self.knowledge.persisted_state_bytes()?;
        let episode_bytes = self.episodes.persisted_state_bytes()?;
        let total_record_bytes = knowledge_bytes
            .checked_add(episode_bytes)
            .ok_or_else(|| MemoryError::QuotaExceeded("知识 / Episode 合计字节数溢出".into()))?;
        Ok(QuotaUsage {
            knowledge_docs_by_namespace: self.knowledge.namespace_stats(),
            episodes_by_namespace: self.episodes.namespace_stats(),
            knowledge_bytes,
            episode_bytes,
            total_record_bytes,
        })
    }

    /// 实际扫描 workspace 常规文件得到的占用快照（全部区域，含检查点与事务残留）。
    ///
    /// 这是只读观测，不是全局磁盘配额；符号链接不跟随、不计入。字节数是文件逻辑长度之和，
    /// 不是文件系统分配块占用。`by_area` 的固定区域与分类见 [`WorkspaceUsage`]。
    pub fn workspace_usage(&self) -> Result<WorkspaceUsage> {
        crate::usage::measure(&self.workspace)
    }

    /// 运行时启用、调整或关闭当前句柄的 workspace 高水位写入门槛。
    ///
    /// `None` 关闭；`Some(0)` 返回 `Config` 错误且当前门槛不变。成功后仅影响后续增长性写入，
    /// 不写盘、不持久化、不改 `QuotaPolicy` 的精确账本；重新打开后仍以 `Config` / CLI 环境变量为准。
    pub fn set_workspace_admission_bytes(&mut self, limit: Option<u64>) -> Result<()> {
        self.ensure_usable()?;
        if limit == Some(0) {
            return Err(MemoryError::Config(
                "workspace_admission_bytes 必须大于 0（None 表示关闭写入门槛）".into(),
            ));
        }
        self.config.workspace_admission_bytes = limit;
        Ok(())
    }

    /// 在运行中替换写侧配额策略；不重写已有记录。
    ///
    /// 新上限低于当前使用量是合法的：已有数据仍可读取 / 删除，后续写入只在结果不超限时接受。
    /// `Some(0)` 等非法策略返回 `Config` 错误且当前策略保持不变。聚合字节账本按当前记录重算。
    /// 若打开时启用了 [`Config::persist_quota_policy`]，本方法先把策略原子写入
    /// `<workspace>/quota_policy.json`；写盘失败则内存中的旧策略 / 限额 / 账本都不变。
    /// 默认关闭时策略只存在于当前句柄，重新打开以 `Config.quotas`（或已启用的持久化文件）为准。
    pub fn set_quota_policy(&mut self, quotas: QuotaPolicy) -> Result<()> {
        self.ensure_usable()?;
        quotas.validate()?;
        let knowledge_bytes = self.knowledge.persisted_state_bytes()?;
        let episode_bytes = self.episodes.persisted_state_bytes()?;
        let total_record_bytes = knowledge_bytes
            .checked_add(episode_bytes)
            .ok_or_else(|| MemoryError::QuotaExceeded("知识 / Episode 合计字节数溢出".into()))?;
        if self.config.persist_quota_policy {
            // 先落盘；失败则内存中的旧策略 / 限额 / 账本全部保持不变。
            crate::quota::persist_policy(&self.workspace, &quotas)?;
        }
        self.knowledge.set_quota_limits(
            quotas.max_knowledge_docs_per_namespace,
            quotas.max_record_bytes,
        );
        self.episodes
            .set_quota_limits(quotas.max_episodes_per_namespace, quotas.max_record_bytes);
        if let Some(limit) = quotas.max_total_record_bytes {
            let budget = RecordBudget::new(limit, total_record_bytes);
            self.knowledge.set_record_budget(Some(budget.clone()));
            self.episodes.set_record_budget(Some(budget));
        } else {
            self.knowledge.set_record_budget(None);
            self.episodes.set_record_budget(None);
        }
        self.config.quotas = quotas;
        Ok(())
    }

    /// 各知识分类的文档数。
    pub fn knowledge_stats(&self) -> BTreeMap<String, usize> {
        self.knowledge.category_stats()
    }

    // ------------------------------------------------------------------
    // 概念关系图（0.5）：概念节点、有类型 / 权重关系、有界多跳联想
    // ------------------------------------------------------------------

    /// 创建或完整替换一个概念（保留 `created_at`）；目标命名空间必须已创建。
    /// 同一 `concept_id` 不能跨命名空间复用 / 移动。
    pub fn upsert_concept(&mut self, request: ConceptRequest) -> Result<Concept> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.access.require_namespace(&request.namespace)?;
        self.graph.upsert_concept(request)
    }

    /// 按 ID 获取概念。
    pub fn get_concept(&self, concept_id: &str) -> Option<&Concept> {
        self.graph.get_concept(concept_id)
    }

    /// 列出概念（可按命名空间过滤），按概念 ID 排序。
    pub fn list_concepts(&self, namespace: Option<&str>) -> Vec<Concept> {
        self.graph.list_concepts(namespace)
    }

    /// 删除概念并级联删除所有引用它的关系；知识文档上的字符串引用保持不变（变为不可达）。
    /// 返回是否确实删除了。
    pub fn remove_concept(&mut self, concept_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.graph.remove_concept(concept_id)
    }

    /// 新增关系，或更新同一 `(from, kind, to)` 三元组的权重 / 备注。两端必须在同一命名空间。
    pub fn relate(&mut self, request: RelationRequest) -> Result<Relation> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.graph.relate(request)
    }

    /// 按精确 relation_id 删除关系。
    pub fn unrelate(&mut self, relation_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.graph.unrelate(relation_id)
    }

    /// 按 ID 获取关系。
    pub fn get_relation(&self, relation_id: &str) -> Option<&Relation> {
        self.graph.get_relation(relation_id)
    }

    /// 列出关系（可按命名空间过滤），按 relation_id 排序。
    pub fn list_relations(&self, namespace: Option<&str>) -> Vec<Relation> {
        self.graph.list_relations(namespace)
    }

    /// 概念节点总数。
    pub fn concept_count(&self) -> usize {
        self.graph.concept_count()
    }

    /// 关系总数。
    pub fn relation_count(&self) -> usize {
        self.graph.relation_count()
    }

    /// 各命名空间的概念数量。
    pub fn concept_stats(&self) -> BTreeMap<String, usize> {
        self.graph.namespace_stats()
    }

    /// 从查询文本（概念名 / ID / 别名 / 描述）或显式种子出发，沿关系做有界多跳联想。
    ///
    /// 只返回 `max_hops` 内有路径的概念（带最佳路径解释）；最终知识按
    /// `AssociationOptions::namespace` 与生命周期状态（默认只要 Active）过滤，
    /// 且只匹配与知识文档**同一命名空间**的概念引用。知识分数 = 命中概念的最高路径分。
    pub fn associate(
        &self,
        query: &str,
        options: &AssociationOptions,
    ) -> Result<AssociationResult> {
        self.associate_scoped(query, options, None)
    }

    /// 带令牌命名空间可见性集合的联想实现（`readable = None` 表示宿主全权）。
    pub(crate) fn associate_scoped(
        &self,
        query: &str,
        options: &AssociationOptions,
        readable: Option<&BTreeSet<String>>,
    ) -> Result<AssociationResult> {
        options.validate()?;
        let cache_key = AssociationCacheKey {
            query: query.to_string(),
            options: options.clone(),
            readable: readable.map(|allowed| allowed.iter().cloned().collect()),
            graph_generation: self.graph.generation(),
            knowledge_generation: self.knowledge.generation(),
        };
        if let Some(result) = self.association_cache.borrow_mut().get(&cache_key) {
            return Ok(result);
        }
        let graph = self.graph.associate_scoped(query, options, readable)?;
        let mut knowledge = Vec::new();
        for doc in self.knowledge.list(None) {
            if !crate::graph::knowledge_visible(&doc, options, readable) {
                continue;
            }
            let mut matched: Vec<(String, f64)> = doc
                .concepts
                .iter()
                .filter_map(|concept_id| {
                    graph
                        .concepts
                        .iter()
                        .find(|hit| {
                            hit.concept.concept_id == *concept_id
                                && hit.concept.namespace == doc.namespace
                        })
                        .map(|hit| (concept_id.clone(), hit.score))
                })
                .collect();
            if matched.is_empty() {
                continue;
            }
            matched.sort_by(|left, right| {
                right
                    .1
                    .total_cmp(&left.1)
                    .then_with(|| left.0.cmp(&right.0))
            });
            let score = matched[0].1;
            knowledge.push(AssociatedKnowledge {
                doc,
                score,
                matched_concepts: matched.into_iter().map(|(id, _)| id).collect(),
            });
        }
        knowledge.sort_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| left.doc.doc_id.cmp(&right.doc.doc_id))
        });
        knowledge.truncate(options.top_k);
        let result = AssociationResult {
            query: graph.query,
            seed_concepts: graph.seed_concepts,
            concepts: graph.concepts,
            knowledge,
        };
        self.association_cache
            .borrow_mut()
            .put(cache_key, result.clone());
        Ok(result)
    }

    // ------------------------------------------------------------------
    // 通用事件记忆 Episode + 显式巩固（0.4）
    // ------------------------------------------------------------------

    /// 记录一条事件（只追加：已有 `episode_id` 不会被覆盖）。目标命名空间必须已创建。
    ///
    /// 时间 `occurred_at` 是宿主定义的逻辑时钟刻度；摘要 / 类型 / 参与者 / 地点 / 标签
    /// 进入词面检索索引；`caused_by` 必须引用同命名空间里已存在的事件。
    pub fn record_episode(&mut self, request: EpisodeRequest) -> Result<Episode> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.access.require_namespace(&request.namespace)?;
        self.episodes.record(request)
    }

    /// 按 ID 取事件（包含已撤回 / 已更正的旧事件）。
    pub fn get_episode(&self, episode_id: &str) -> Option<&Episode> {
        self.episodes.get(episode_id)
    }

    /// 列出事件（可按命名空间过滤；包含已撤回 / 已更正的旧事件），按发生时间升序。
    pub fn list_episodes(&self, namespace: Option<&str>) -> Vec<Episode> {
        self.episodes.list(namespace)
    }

    /// 检索事件：默认只返回 Active；`include_withdrawn(true)` 才纳入已撤回 / 已更正的旧事件。
    pub fn search_episodes(
        &self,
        query: &str,
        options: &EpisodeSearchOptions,
    ) -> Result<Vec<EpisodeHit>> {
        self.episodes.search(query, options)
    }

    /// 撤回一条事件（保留原文与审计字段）；重复撤回同一原因幂等。
    pub fn retract_episode(
        &mut self,
        episode_id: &str,
        reason: &str,
        at: i64,
    ) -> Result<EpisodeCorrection> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.episodes.retract(episode_id, reason, at)
    }

    /// 用一条新事件更正旧事件：旧事件保留原文并标记 `superseded_by`，新事件 `supersedes` 指向旧事件。
    /// 替代事件强制落在旧事件的命名空间；相同参数重试幂等。
    pub fn correct_episode(
        &mut self,
        episode_id: &str,
        replacement: EpisodeRequest,
        reason: &str,
        at: i64,
    ) -> Result<EpisodeCorrection> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.episodes.correct(episode_id, replacement, reason, at)
    }

    /// 删除一条事件（硬删除）；不存在返回 `Ok(false)`。
    pub fn remove_episode(&mut self, episode_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.episodes.remove(episode_id)
    }

    /// 事件总数（含已撤回 / 已更正的旧事件）。
    pub fn episode_count(&self) -> usize {
        self.episodes.len()
    }

    /// 各命名空间的 Episode 数量。
    pub fn episode_stats(&self) -> BTreeMap<String, usize> {
        self.episodes.namespace_stats()
    }

    /// 把一条事件巩固为知识，并保证它的 `Evidence { kind: "episode", reference: episode_id, at: recorded_at }`
    /// 在证据链里。
    ///
    /// 正文与元数据仍完全遵守 [`MemoryHub::remember`] 的冲突 / 确认规则；本方法只保证这
    /// 条证据引用。已撤回 / 已更正的旧事件不能作为巩固来源（`InvalidInput`）。请求必须与
    /// 事件处于同一命名空间。若 `remember` 返回 `unchanged` 且已有同文知识还缺这条证据，
    /// 会通过元数据更新补上（可能使该知识 `revision + 1`）；证据累积、按 `kind + reference` 幂等。
    pub fn remember_from_episode(
        &mut self,
        episode_id: &str,
        mut request: RememberRequest,
    ) -> Result<RememberResult> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        let episode = self
            .episodes
            .get(episode_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("事件 `{episode_id}` 不存在")))?;
        if !episode.is_active() {
            return Err(MemoryError::InvalidInput(format!(
                "Episode `{episode_id}` 已撤回 / 已更正，不能作为巩固来源"
            )));
        }
        if request.namespace != episode.namespace {
            return Err(MemoryError::InvalidInput(format!(
                "Episode `{episode_id}` 属于命名空间 {}，不能巩固到命名空间 {}",
                episode.namespace, request.namespace
            )));
        }
        if !request
            .evidence
            .iter()
            .any(|evidence| evidence.kind == "episode" && evidence.reference == episode_id)
        {
            request.evidence.push(episode.evidence());
        }
        let mut result = self.remember(request)?;
        if result.status == RememberStatus::Unchanged {
            let doc = result.doc.clone().ok_or_else(|| {
                MemoryError::Corrupt("unchanged 结果缺少已有知识文档".to_string())
            })?;
            let already_linked = doc
                .evidence
                .iter()
                .any(|evidence| evidence.kind == "episode" && evidence.reference == episode_id);
            if !already_linked {
                let mut evidence = doc.evidence.clone();
                evidence.push(episode.evidence());
                result.doc = Some(self.update_knowledge_metadata(
                    &doc.doc_id,
                    KnowledgeUpdate::new().evidence(evidence),
                )?);
            }
        }
        Ok(result)
    }

    /// 按显式策略把重要 Episode 巩固为知识：
    ///
    /// - 只处理 Active（可被默认检索）的事件；已撤回 / 已更正的旧事件一律跳过；
    /// - 知识正文就是 Episode 摘要，不生成新事实、不调用 LLM；每条产出落在来源 Episode 的命名空间；
    /// - 走 `remember` 的验证 / 冲突规则：相似冲突只报告 `needs_confirmation`，**不会**自动确认覆盖；
    /// - 成功写入时用 `kind=episode` 证据关联；已有任意 Episode 证据的条目跳过，相同正文复用既有知识并补上证据，
    ///   所以重复调用 / 重启后不会重复创建（证据幂等，不引入额外账本）；
    /// - 单次最多尝试 `policy.max_items` 条未关联的候选；单次可能部分成功，I/O 失败后按证据链跳过已关联条目。
    pub fn consolidate_episodes(
        &mut self,
        policy: &ConsolidationPolicy,
    ) -> Result<ConsolidationReport> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        policy.validate()?;
        let episodes = self.episodes.list(None);
        let allowed_kinds: HashSet<String> = policy
            .episode_kinds
            .iter()
            .map(|kind| text::canonical_text(kind))
            .collect();
        let linked: HashSet<String> = self
            .knowledge
            .list(None)
            .into_iter()
            .flat_map(|doc| {
                doc.evidence
                    .into_iter()
                    .filter(|evidence| evidence.kind == "episode")
                    .map(|evidence| evidence.reference)
            })
            .collect();
        let mut report = ConsolidationReport {
            scanned_episodes: episodes.len(),
            skipped_withdrawn: 0,
            skipped_by_policy: 0,
            already_linked: 0,
            deferred_by_limit: 0,
            created: 0,
            linked_existing: 0,
            updated: 0,
            needs_confirmation: 0,
            items: Vec::new(),
        };
        for episode in episodes {
            if !episode.is_active() {
                report.skipped_withdrawn += 1;
                continue;
            }
            let namespace_matches = policy
                .namespace
                .as_deref()
                .is_none_or(|wanted| episode.namespace == wanted);
            let kind_matches = allowed_kinds.is_empty()
                || allowed_kinds.contains(&text::canonical_text(&episode.kind));
            let in_range = policy
                .from_occurred_at
                .is_none_or(|from| episode.occurred_at >= from)
                && policy
                    .to_occurred_at
                    .is_none_or(|to| episode.occurred_at <= to);
            if episode.importance < policy.min_importance
                || !kind_matches
                || !in_range
                || !namespace_matches
            {
                report.skipped_by_policy += 1;
                continue;
            }
            if linked.contains(&episode.episode_id) {
                report.already_linked += 1;
                continue;
            }
            if report.items.len() >= policy.max_items {
                report.deferred_by_limit += 1;
                continue;
            }
            let mut request = RememberRequest::new(episode.summary.clone(), policy.category.trim())
                .namespace(episode.namespace.clone())
                .importance(episode.importance)
                .source(format!("episode:{}", episode.episode_id));
            for tag in &episode.tags {
                request = request.tag(tag.clone());
            }
            let result = self.remember_from_episode(&episode.episode_id, request)?;
            if result.status != RememberStatus::NeedsConfirmation {
                let linked_now = result.doc.as_ref().is_some_and(|doc| {
                    doc.evidence.iter().any(|evidence| {
                        evidence.kind == "episode" && evidence.reference == episode.episode_id
                    })
                });
                if !linked_now {
                    return Err(MemoryError::Corrupt(format!(
                        "Episode {} 巩固结果缺少 episode 证据引用",
                        episode.episode_id
                    )));
                }
            }
            let item = ConsolidationItem::from_remember(
                episode.episode_id,
                result.status,
                result.doc.map(|doc| doc.doc_id),
                result.similarity,
                result.conflict_reason,
            );
            match item.outcome {
                ConsolidationOutcome::Created => report.created += 1,
                ConsolidationOutcome::LinkedExisting => report.linked_existing += 1,
                ConsolidationOutcome::Updated => report.updated += 1,
                ConsolidationOutcome::NeedsConfirmation => report.needs_confirmation += 1,
            }
            report.items.push(item);
        }
        Ok(report)
    }

    // ------------------------------------------------------------------
    // 资源配额与批量写（0.8）
    // ------------------------------------------------------------------

    /// 在一个事务中顺序执行多条知识 / Episode / 概念关系图的写入与删除。
    ///
    /// 批内每条写入仍走核心的命名空间、冲突闸门、因果校验与配额检查；`RemoveKnowledge` / `RemoveEpisode`
    /// 走核心的单条删除语义，不存在返回成功的 `removed:false`。全部成功后才写入事务
    /// `committed` 清单并返回与输入顺序一致的结果。任何一条返回错误（包括 [`MemoryError::QuotaExceeded`]）
    /// 都会尝试把 `knowledge/`、`episodes/` 与 `graph/` 恢复到批前并重建这三个 Store；回滚与重建成功时调用方
    /// 看不到部分写入。若回滚或重建失败则 `MemoryHub` 进入 poisoned，live 可能保留部分变更或事务残留，必须 drop 后重开恢复。
    /// 批前把这三个目录完整复制到 `.agfm-batch-tx`；中断后下次 `open` 自动回滚未提交事务或清理已提交事务。
    ///
    /// 这是**知识 + Episode + 概念关系图**的批事务，不是所有 Store 的通用事务：不包含上下文、访问审计、
    /// 归档、快照、决策、行为与检查点。`max_batch_operations` 在准备事务前检查；空批不落盘。
    /// 图操作按输入顺序执行，之后的关系可见此前同批新增的概念；失败时 `graph/` 与两个 Store 一起恢复。
    pub fn write_batch(&mut self, writes: Vec<BatchWrite>) -> Result<BatchReport> {
        self.ensure_usable()?;
        if let Some(limit) = self.config.quotas.max_batch_operations {
            if writes.len() > limit {
                return Err(MemoryError::QuotaExceeded(format!(
                    "批量操作数 {} 超过 max_batch_operations={limit}",
                    writes.len()
                )));
            }
        }
        if writes.is_empty() {
            return Ok(BatchReport::default());
        }
        let shrink_only = writes.iter().all(|write| {
            matches!(
                write,
                BatchWrite::RemoveKnowledge { .. }
                    | BatchWrite::RemoveEpisode { .. }
                    | BatchWrite::RemoveConcept { .. }
                    | BatchWrite::Unrelate { .. }
            )
        });
        if !shrink_only {
            self.ensure_workspace_admission()?;
        }
        let mut transaction = BatchTransaction::prepare(&self.workspace)?;
        let previous_admission = self.workspace_admission_deferred.replace(true);
        let result = (|| -> Result<Vec<BatchOutcome>> {
            let mut outcomes = Vec::with_capacity(writes.len());
            for write in writes {
                let outcome = match write {
                    BatchWrite::Remember(request) => BatchOutcome::Remembered {
                        result: self.remember(request)?,
                    },
                    BatchWrite::RecordEpisode(request) => BatchOutcome::EpisodeRecorded {
                        episode: self.record_episode(request)?,
                    },
                    BatchWrite::RemoveKnowledge { doc_id } => BatchOutcome::KnowledgeRemoved {
                        removed: self.remove_knowledge(&doc_id)?,
                        doc_id,
                    },
                    BatchWrite::RemoveEpisode { episode_id } => BatchOutcome::EpisodeRemoved {
                        removed: self.remove_episode(&episode_id)?,
                        episode_id,
                    },
                    BatchWrite::UpsertConcept(request) => BatchOutcome::ConceptUpserted {
                        concept: self.upsert_concept(request)?,
                    },
                    BatchWrite::Relate(request) => BatchOutcome::RelationRelated {
                        relation: self.relate(request)?,
                    },
                    BatchWrite::RemoveConcept { concept_id } => BatchOutcome::ConceptRemoved {
                        removed: self.remove_concept(&concept_id)?,
                        concept_id,
                    },
                    BatchWrite::Unrelate { relation_id } => BatchOutcome::RelationUnrelated {
                        removed: self.unrelate(&relation_id)?,
                        relation_id,
                    },
                };
                outcomes.push(outcome);
            }
            Ok(outcomes)
        })();
        self.workspace_admission_deferred.set(previous_admission);
        let outcomes = match result {
            Ok(outcomes) => outcomes,
            Err(error) => return Err(self.rollback_write_batch(transaction, error)),
        };
        if let Err(error) = transaction.mark_committed() {
            return Err(self.rollback_write_batch(transaction, error));
        }
        transaction.cleanup_after_commit();
        Ok(BatchReport { outcomes })
    }

    fn rollback_write_batch(
        &mut self,
        mut transaction: BatchTransaction,
        original: MemoryError,
    ) -> MemoryError {
        if let Err(rollback_error) = transaction.rollback(&self.workspace) {
            let message = format!(
                "批量写失败（{original}），回滚也失败（{rollback_error}）；下次打开 workspace 会继续恢复事务"
            );
            return self.poison(message);
        }
        if let Err(reload_error) = self.reload_write_batch_stores() {
            let message = format!(
                "批量写失败（{original}），文件已回滚但重建 Store 失败（{reload_error}）；必须重新打开 workspace"
            );
            return self.poison(message);
        }
        original
    }

    fn reload_write_batch_stores(&mut self) -> Result<()> {
        let quotas = &self.config.quotas;
        let mut knowledge = KnowledgeStore::new(
            &self.workspace,
            self.config.rag_top_k,
            self.config.conflict_threshold,
            self.config.hybrid_vector_weight,
            self.config.search_cache_entries,
            quotas.max_knowledge_docs_per_namespace,
            quotas.max_record_bytes,
        )?;
        let mut episodes = EpisodeStore::new(
            &self.workspace,
            self.config.search_cache_entries,
            quotas.max_episodes_per_namespace,
            quotas.max_record_bytes,
        )?;
        attach_record_budget(quotas.max_total_record_bytes, &mut knowledge, &mut episodes)?;
        self.knowledge = knowledge;
        self.episodes = episodes;
        self.graph = GraphStore::new(&self.workspace)?;
        self.association_cache.get_mut().entries.clear();
        Ok(())
    }

    // ------------------------------------------------------------------
    // 访问控制：命名空间、能力令牌、会话（OS 方向的保护域）
    // ------------------------------------------------------------------

    /// 新建一个命名空间。`default` 总是存在，重复创建返回 `InvalidInput`。
    pub fn create_namespace(&mut self, name: &str) -> Result<NamespaceInfo> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.access.create_namespace(name, 0)
    }

    /// 列出全部命名空间及其当前知识条目数（按名称排序）。
    pub fn list_namespaces(&self) -> Vec<NamespaceInfo> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for doc in self.knowledge.list(None) {
            *counts.entry(doc.namespace).or_insert(0) += 1;
        }
        let mut infos = self.access.list_namespaces();
        for info in &mut infos {
            info.docs = counts.get(&info.name).copied().unwrap_or(0);
        }
        infos
    }

    /// 签发一张能力令牌。返回的 `token` 明文只出现这一次；磁盘只保存 secret 的 SHA-256。
    pub fn grant_capability(&mut self, request: GrantRequest) -> Result<GrantedCapability> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.access.grant(request)
    }

    /// 撤销一张能力令牌；不存在返回 `false`，已撤销幂等返回 `true`。
    pub fn revoke_capability(&mut self, token_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.access.revoke(token_id)
    }

    /// 列出全部能力令牌的公开元数据（永远不含 secret）。
    pub fn list_capabilities(&self) -> Vec<CapabilityInfo> {
        self.access.list_capabilities()
    }

    /// 用能力令牌打开一个受限会话；令牌无效 / 已撤销 / 已过期返回 `PermissionDenied`。
    pub fn session(&mut self, token: &str) -> Result<MemorySession<'_>> {
        self.ensure_usable()?;
        let capability = self.access.authenticate(token)?;
        Ok(MemorySession::new(self, capability))
    }

    /// 读取全部访问审计事件（按写入顺序）；会随日志增长占用内存，只需最近事件时用 [`Self::access_audit_tail`]。
    pub fn access_audit(&self) -> Result<Vec<AccessAuditEvent>> {
        self.access.read_audit()
    }

    /// 读取最后 `limit` 条有效访问审计事件（按写入顺序）；最多保留 `limit` 条，坏行照常跳过。
    pub fn access_audit_tail(&self, limit: usize) -> Result<Vec<AccessAuditEvent>> {
        self.access.read_audit_tail(limit)
    }

    // ------------------------------------------------------------------
    // 决策审查 + 行为三态
    // ------------------------------------------------------------------

    /// 评估并落盘一条决策审查记录。
    pub fn review_decision(&mut self, request: DecisionRequest) -> Result<DecisionReview> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.decisions.review(request)
    }

    /// 当前配置下某风险等级是否需要进入正反合审查。
    pub fn should_review(&self, risk_level: RiskLevel) -> bool {
        self.decisions.should_review(risk_level)
    }

    /// 注册 / 更新一个行为模式。
    pub fn register_behavior(
        &mut self,
        behavior_id: &str,
        pattern: &str,
        description: &str,
        status: BehaviorStatus,
    ) -> Result<Behavior> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.behaviors
            .register(behavior_id, pattern, description, status)
    }

    /// 将行为标记为 `in_progress`。
    pub fn activate_behavior(&mut self, behavior_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.behaviors.activate(behavior_id)
    }

    /// 将行为标记为 `done`。
    pub fn complete_behavior(&mut self, behavior_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.behaviors.complete(behavior_id)
    }

    /// 将行为标记为 `retired`。
    pub fn retire_behavior(&mut self, behavior_id: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.behaviors.retire(behavior_id)
    }

    /// 获取一个行为模式。
    pub fn get_behavior(&self, behavior_id: &str) -> Option<&Behavior> {
        self.behaviors.get(behavior_id)
    }

    /// 列出行为模式（可按状态过滤）。
    pub fn list_behaviors(&self, status: Option<BehaviorStatus>) -> Vec<Behavior> {
        self.behaviors.list(status)
    }

    // ------------------------------------------------------------------
    // 上下文窗口
    // ------------------------------------------------------------------

    /// 往上下文窗口追加一条内容；`text` 为空返回 `Ok(false)`。
    pub fn add_to_context(&mut self, text: &str, source: &str) -> Result<bool> {
        self.ensure_usable()?;
        self.ensure_workspace_admission()?;
        self.context.add(text, source)
    }

    /// 上下文窗口摘要信息。
    pub fn context_info(&self) -> ContextInfo {
        self.context.info()
    }

    /// 当前上下文窗口渲染后的文本。
    pub fn context_text(&self) -> String {
        self.context.render()
    }

    /// 清除上下文窗口，返回被清掉的 token 数。
    ///
    /// `create_snapshot = None` 时遵循配置 `snapshot_on_context_clear`。
    pub fn clear_context(&mut self, create_snapshot: Option<bool>) -> Result<usize> {
        self.ensure_usable()?;
        let should_snapshot = create_snapshot.unwrap_or(self.config.snapshot_on_context_clear);
        if should_snapshot {
            self.ensure_workspace_admission()?;
        }
        let created = if should_snapshot {
            let state = json!({
                "context_tokens": self.context.current_tokens(),
                "context_entries": self.context.entry_count(),
            });
            let context = Some(SnapshotContext::State(self.context.state()));
            Some(
                self.snapshots
                    .create("before_context_clear", &state, context, None)?,
            )
        } else {
            None
        };
        match self.context.clear() {
            Ok(cleared) => Ok(cleared),
            Err(err) => {
                // 上下文没有真正清空时，不应留下一个只会让下一次清理重复堆积的自动快照。
                if let Some(meta) = created {
                    if let Err(rollback_err) = self.snapshots.delete(&meta.snapshot_id) {
                        return Err(MemoryError::Io(std::io::Error::other(format!(
                            "上下文清空失败（{err}），且回滚自动快照失败（{rollback_err}）"
                        ))));
                    }
                }
                Err(err)
            }
        }
    }

    // ------------------------------------------------------------------
    // 整理、清理、统计、体检
    // ------------------------------------------------------------------

    fn cleanup_expired_staging(&mut self) -> Result<usize> {
        let active = self.staging.current_file_path().map(Path::to_path_buf);
        let now = SystemTime::now();
        let retention = Duration::from_secs(u64::from(self.config.retention_days) * 86_400);
        let entries = match fs::read_dir(self.staging.staging_dir()) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(err) => return Err(err.into()),
        };
        let mut removed = 0;
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "jsonl") {
                continue;
            }
            if active.as_deref() == Some(path.as_path()) {
                continue; // 正在写的文件不删
            }
            let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
                continue;
            };
            let is_expired = now
                .duration_since(modified)
                .is_ok_and(|age| age > retention);
            if is_expired {
                match fs::remove_file(&path) {
                    Ok(()) => removed += 1,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err.into()),
                }
            }
        }
        Ok(removed)
    }

    /// 完整整理：归档 → 清理过期临时文件 → 返回统计。
    ///
    /// 如果本次归档有失败条目（`failed > 0`，包括无法解析的坏行），跳过过期文件清理，
    /// 避免“归档没成功、源文件先被删掉”。
    pub fn full_cleanup(&mut self) -> Result<CleanupReport> {
        self.ensure_usable()?;
        let archival = self.process_archival(None)?;
        let expired_staging_removed = if archival.failed == 0 {
            self.cleanup_expired_staging()?
        } else {
            0
        };
        let archival_categories = self.list_archival_categories()?;
        let knowledge_category_stats = self.knowledge_stats();
        let context_info = self.context_info();
        let snapshots = self.list_snapshots()?.len();
        let memory_checkpoints = self.checkpoints.len();
        Ok(CleanupReport {
            archival,
            expired_staging_removed,
            archival_categories,
            knowledge_category_stats,
            context_info,
            snapshots,
            memory_checkpoints,
        })
    }

    /// 清空所有业务数据（流水、归档、快照、知识、事件、图、检查点与分支、决策、行为、上下文）。
    ///
    /// 所有数据路径先被原子 rename 到同一个事务备份目录，全部成功后才写入提交标记；
    /// 任一步失败会移回原处，内存状态不变。提交成功后重置各 Store 并清理逻辑上已删除的备份。
    /// 若进程在事务中途退出，下次打开 workspace 会自动回滚未提交事务或完成已提交事务的清理。
    ///
    /// 返回被清除的数据文件总数（包含 `context_state.json`；不含目录本身）；
    /// workspace 目录、文件锁、`meta.json` 与空的数据目录 / 空上下文文件保留。
    pub fn clear_all(&mut self) -> Result<usize> {
        self.ensure_usable()?;
        let tx_root = self.workspace.join(CLEAR_TX_DIR);
        fs::create_dir_all(&tx_root)?;
        let tx_dir = loop {
            let candidate = tx_root.join(util::unique_hex(16));
            if !candidate.try_exists()? {
                break candidate;
            }
        };
        fs::create_dir_all(tx_dir.join("backup"))?;

        let mut entries = Vec::new();
        let mut removed = 0usize;
        for target in CLEAR_TARGETS {
            let path = self.workspace.join(target);
            match fs::symlink_metadata(&path) {
                Ok(_) => {
                    removed += count_files(&path)?;
                    entries.push(target.to_string());
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(err.into()),
            }
        }
        let mut manifest = ClearTxManifest {
            format: CLEAR_TX_FORMAT.to_string(),
            version: CLEAR_TX_VERSION,
            state: ClearTxState::Preparing,
            entries: entries.clone(),
            created_at: util::now_timestamp(),
        };
        let manifest_path = tx_dir.join("manifest.json");
        util::write_json_atomic(&manifest_path, &manifest)?;

        // staging 可能持有当前文件句柄；Windows 上重命名目录前必须先关闭。
        if let Err(err) = self.staging.close() {
            // 此时尚未移动任何业务路径；清掉刚建的事务壳，避免留下无备份的 Preparing 事务。
            let _ = fs::remove_dir_all(&tx_dir);
            let _ = fs::remove_dir(&tx_root);
            return Err(err);
        }
        let backup_dir = tx_dir.join("backup");
        for (index, original) in entries.iter().enumerate() {
            let source = self.workspace.join(original);
            let backup = backup_dir.join(format!("b{index}"));
            if let Err(move_err) = fs::rename(&source, &backup) {
                return match rollback_clear_moves(&self.workspace, &tx_dir, &entries) {
                    Ok(()) => {
                        let _ = fs::remove_dir_all(&tx_dir);
                        let _ = fs::remove_dir(&tx_root);
                        Err(move_err.into())
                    }
                    Err(rollback_err) => {
                        let message = format!(
                            "clear_all 移动 {} 失败（{move_err}），回滚也失败（{rollback_err}）；事务保留在 {}，重新打开 workspace 会再次尝试恢复",
                            source.display(),
                            tx_dir.display()
                        );
                        Err(self.poison(message))
                    }
                };
            }
        }

        manifest.state = ClearTxState::Committed;
        if let Err(commit_err) = util::write_json_atomic(&manifest_path, &manifest) {
            return match rollback_clear_moves(&self.workspace, &tx_dir, &entries) {
                Ok(()) => {
                    let _ = fs::remove_dir_all(&tx_dir);
                    let _ = fs::remove_dir(&tx_root);
                    Err(commit_err)
                }
                Err(rollback_err) => {
                    let message = format!(
                        "clear_all 写提交标记失败（{commit_err}），回滚备份失败（{rollback_err}）；事务保留在 {}，重新打开 workspace 会再次尝试回滚",
                        tx_dir.display()
                    );
                    Err(self.poison(message))
                }
            };
        }

        // 事务已提交：磁盘上的业务路径已全部移走。现在只重置内存并尽力重建空目录。
        self.reset_after_clear_commit();
        let _ = fs::remove_dir_all(&tx_dir);
        let _ = fs::remove_dir(&tx_root);
        Ok(removed)
    }

    fn reset_after_clear_commit(&mut self) {
        // 内存重置本身不可失败；即使随后重建空目录 / 空上下文文件遇到 I/O 错误，
        // 旧数据也已经提交为“已清除”，不能让调用方误以为还能回滚。
        self.staging.reset_after_clear();
        self.archival.reset_after_clear();
        self.knowledge.reset_after_clear();
        self.episodes.reset_after_clear();
        self.knowledge.reset_record_budget();
        self.graph.reset_after_clear();
        self.checkpoints.reset_after_clear();
        self.behaviors.reset_after_clear();
        self.context.reset_after_clear();
        for dir in [
            "staging",
            "archival",
            "snapshots",
            "knowledge",
            "episodes",
            "graph",
            "checkpoints",
            "workflow/behaviors",
            "workflow/reviews",
        ] {
            let _ = fs::create_dir_all(self.workspace.join(dir));
        }
        // 保留一个空 context_state.json；失败时内存仍是空状态，下一次 open 也可从缺文件恢复为空。
        let _ = self.context.clear();
    }

    /// 总体统计。
    pub fn stats(&self) -> Result<HubStats> {
        let staging_records = self.staging.read_all()?.len();
        let mut archived_by_category = BTreeMap::new();
        for name in self.archival.list_categories()? {
            if let Ok(category) = name.parse::<ArchiveCategory>() {
                archived_by_category
                    .insert(name, self.archival.get_archived_count(Some(category))?);
            }
        }
        let snapshots = self.snapshots.list()?.len();
        let memory_checkpoints = self.checkpoints.len();
        let memory_branches = self.checkpoints.branches().len();
        let memory_branch = self.checkpoints.active_branch().to_string();
        let knowledge_by_category = self.knowledge_stats();
        let knowledge_docs = knowledge_by_category.values().sum();
        let episodes_by_namespace = self.episode_stats();
        let episodes = episodes_by_namespace.values().sum();
        let concepts_by_namespace = self.concept_stats();
        let concepts = concepts_by_namespace.values().sum();
        let relations = self.relation_count();
        let behaviors = self.behaviors.list(None).len();
        let active_staging_file = self
            .staging
            .current_file_path()
            .map(|path| path.to_string_lossy().into_owned());
        let (namespaces, active_capabilities) = self.access.counts();
        Ok(HubStats {
            workspace: self.workspace.to_string_lossy().into_owned(),
            staging_records,
            archived_by_category,
            snapshots,
            memory_checkpoints,
            memory_branches,
            memory_branch,
            knowledge_docs,
            knowledge_by_category,
            episodes,
            episodes_by_namespace,
            concepts,
            relations,
            concepts_by_namespace,
            behaviors,
            context: self.context_info(),
            active_staging_file,
            namespaces,
            active_capabilities,
        })
    }

    /// 数据体检：扫描所有 JSON / JSONL 文件并报告无法解析的行或文件。
    pub fn doctor(&self) -> Result<DoctorReport> {
        crate::doctor::check(&self.workspace)
    }

    /// 显式关闭：刷新流水文件句柄。之后可继续使用该实例（会自动重新打开）。
    pub fn close(&mut self) -> Result<()> {
        self.ensure_usable()?;
        self.staging.close()
    }
}

#[cfg(test)]
mod clear_transaction_tests {
    use super::*;

    fn simulate_interrupted_clear(workspace: &Path, state: ClearTxState) {
        let tx_root = workspace.join(CLEAR_TX_DIR);
        let tx_dir = tx_root.join("interrupted");
        let backup = tx_dir.join("backup");
        fs::create_dir_all(&backup).unwrap();
        let mut entries = Vec::new();
        for target in CLEAR_TARGETS {
            let source = workspace.join(target);
            if source.exists() {
                fs::rename(&source, backup.join(format!("b{}", entries.len()))).unwrap();
                entries.push(target.to_string());
            }
        }
        let manifest = ClearTxManifest {
            format: CLEAR_TX_FORMAT.to_string(),
            version: CLEAR_TX_VERSION,
            state,
            entries,
            created_at: "test".to_string(),
        };
        util::write_json_atomic(&tx_dir.join("manifest.json"), &manifest).unwrap();
    }

    fn populated_workspace() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        let doc = hub
            .remember(RememberRequest::new("事务恢复知识", "lore"))
            .unwrap()
            .doc
            .unwrap();
        hub.stage_action("事务恢复动作", StageOptions::default())
            .unwrap();
        hub.add_to_context("事务恢复上下文", "user").unwrap();
        hub.close().unwrap();
        (dir, doc.doc_id)
    }

    #[test]
    fn uncommitted_clear_transaction_is_rolled_back_on_open() {
        let (dir, doc_id) = populated_workspace();
        simulate_interrupted_clear(dir.path(), ClearTxState::Preparing);

        let hub = MemoryHub::open(dir.path()).unwrap();
        assert_eq!(hub.get_knowledge(&doc_id).unwrap().text, "事务恢复知识");
        assert_eq!(hub.read_all_staging().unwrap().len(), 1);
        assert_eq!(hub.context_info().entry_count, 2);
        assert!(!dir.path().join(CLEAR_TX_DIR).exists());
    }

    #[test]
    fn committed_clear_transaction_discards_backups_on_open() {
        let (dir, doc_id) = populated_workspace();
        simulate_interrupted_clear(dir.path(), ClearTxState::Committed);

        let hub = MemoryHub::open(dir.path()).unwrap();
        assert!(hub.get_knowledge(&doc_id).is_none());
        assert!(hub.read_all_staging().unwrap().is_empty());
        assert_eq!(hub.context_info().entry_count, 0);
        assert!(!dir.path().join(CLEAR_TX_DIR).exists());
    }
}

#[cfg(test)]
mod poison_tests {
    use super::*;

    #[test]
    fn poisoned_hub_rejects_mutations_until_reopened() {
        let dir = tempfile::tempdir().unwrap();
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.remember(RememberRequest::new("恢复前已存在", "lore").doc_id("keep"))
            .unwrap();
        hub.poison_for_test("injected rollback failure");
        assert_eq!(hub.poisoned_reason(), Some("injected rollback failure"));
        assert!(matches!(
            hub.remember(RememberRequest::new("不应写入", "lore")),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            hub.create_memory_checkpoint("must-not-create", None),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(
            hub.write_batch(Vec::new()),
            Err(MemoryError::Io(_))
        ));
        assert!(matches!(hub.clear_all(), Err(MemoryError::Io(_))));
        assert!(matches!(
            hub.stage_action("不应写入", StageOptions::default()),
            Err(MemoryError::Io(_))
        ));
        assert_eq!(hub.get_knowledge("keep").unwrap().text, "恢复前已存在");
        assert!(matches!(hub.close(), Err(MemoryError::Io(_))));
        // poisoned 后必须 drop 释放文件锁，不能靠 close() 继续使用。
        drop(hub);

        let reopened = MemoryHub::open(dir.path()).unwrap();
        assert!(reopened.poisoned_reason().is_none());
        assert!(reopened.get_knowledge("keep").is_some());
    }

    #[test]
    fn failed_staging_compensation_poisons_hub() {
        let dir = tempfile::tempdir().unwrap();
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        let context_path = dir.path().join("context_state.json");
        fs::create_dir(&context_path).unwrap();
        hub.staging.fail_next_rollback_for_test();

        let error = hub
            .stage_action("上下文失败后也无法回滚", StageOptions::default())
            .unwrap_err();
        assert!(matches!(&error, MemoryError::Io(_)));
        assert!(error.to_string().contains("回滚临时流水失败"));
        assert!(hub
            .poisoned_reason()
            .is_some_and(|reason| reason.contains("回滚临时流水失败")));
        // 注入的失败保留了已经追加的流水行；在重新打开前必须先停止所有变更。
        assert_eq!(hub.read_all_staging().unwrap().len(), 1);
        assert!(matches!(
            hub.stage_action("不得继续写入", StageOptions::default()),
            Err(MemoryError::Io(_))
        ));
        assert_eq!(hub.read_all_staging().unwrap().len(), 1);
        drop(hub);
        fs::remove_dir(&context_path).unwrap();

        let reopened = MemoryHub::open(dir.path()).unwrap();
        assert!(reopened.poisoned_reason().is_none());
        // 未进入上下文的行不会因重开凭空消失；它仍可被诊断和显式清理，而不是被静默当作成功记录。
        assert_eq!(reopened.read_all_staging().unwrap().len(), 1);
    }
}
