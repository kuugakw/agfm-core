//! `agfm-core-protocol`：面向非 Rust 宿主的版本化 JSON 命令协议。
//!
//! 这是独立的 opt-in crate，单向依赖 `agfm-core`，核心 crate 不依赖或导出本包。
//! 宿主持有 [`EngineMemory`]，通过类型化 [`EngineMemory::execute`] 或 JSON 线协议
//! [`EngineMemory::execute_json`] 驱动同一个 [`MemoryHub`]；没有第二套存储，也不复制业务规则。
//!
//! 线协议只有 JSON envelope，不是 C ABI、不是线程安全消息泵、也不是进程隔离。
//! `protocol_version` 当前为 [`PROTOCOL_VERSION`]；详见仓库 `docs/PROTOCOL.md` 的版本与错误码契约。

#![forbid(unsafe_code)]

use std::fmt;
use std::path::Path;

use agfm_core::{
    ArchivalStats, ArchiveCategory, BatchReport, BatchWrite, ClaimTimelineEntry, CoarseType,
    ConceptRequest, Config, ConsolidationPolicy, ContextInfo, DerivedMemoryAudit,
    DerivedQuarantineReport, Episode, EpisodeHit, EpisodeParticipantRole, EpisodeRequest,
    EpisodeSearchOptions, ErasureReport, Evidence, EvidenceOptions, EvidencePack, EvidenceWeights,
    KnowledgeDoc, LifecyclePolicy, MaintenancePolicy, MaintenanceReport, MemoryBranch,
    MemoryCheckpoint, MemoryError, MemoryHub, MemoryRestoreOptions, MemoryRestoreReport,
    NamespaceInfo, Provenance, QuotaPolicy, QuotaUsage, RelationRequest, RememberRequest,
    RememberResult, RiskLevel, SearchHit, SearchMode, SearchOptions, StageOptions, StagingRecord,
    VerifyStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 当前 JSON 线协议版本（0.11.2 为 v10）。请求必须显式携带同值 `protocol_version`；响应信封也总回报本版本。
///
/// 不兼容的命令 / 字段变化必须提升这个版本，而不是复用当前版本悄悄改语义。
/// v2 相对于 v1 新增 `write_batch` 与 `quota_exceeded`；v3 增加运行中读取 / 替换配额策略与用量观测；
/// v4 增加 `get_workspace_usage`，读取整个 workspace 的只读占用快照；v5 为 `write_batch` 增加删除知识 / Episode 的操作；
/// v6 为 `write_batch` 增加概念图操作（概念 upsert / 删除、关系 relate / unrelate），并为检索增加
/// `required_tags` 与可选 passage 参数 / 响应字段。
/// v7 不新增命令 / 字段，正式纳入确认字段权限收紧、隐藏命名空间错误脱敏与作用域错误映射。
/// v8 新增只读 `recall_evidence`（第 23 个命令），返回带引用、分数分解和预算统计的跨层证据包。
/// v9 新增宿主管理命令 `audit_derived_memory` 与 `quarantine_invalid_derived_memory`（共 25 个）。
/// v10 为知识写入与检索增加主张级时间元数据 / as_of，并新增宿主管理的 `run_maintenance`、
/// `erase_knowledge`、`claim_timeline`（共 28 个命令；0.11.0 新增）。
/// 旧版本请求被明确拒绝，不提供多版本协商。
pub const PROTOCOL_VERSION: u32 = 10;

/// 引擎边界的稳定错误码；适合程序分支。`message` 只供日志 / 人读，不保证跨版本稳定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 底层 I/O 失败。
    Io,
    /// JSON 序列化 / 反序列化失败或底层 JSON 错误。
    Json,
    /// 配置不合法。
    Config,
    /// 调用方传入了不合法的参数。
    InvalidInput,
    /// 0.8 的显式配额拒绝（仅 v2 起单独暴露；v1 中不存在此码）。
    QuotaExceeded,
    /// workspace 已被另一个实例锁定。
    Locked,
    /// 找不到目标对象、检查点或分支。
    NotFound,
    /// 能力令牌无效、过期、撤销或越权（宿主全量句柄通常不会返回此码）。
    PermissionDenied,
    /// 磁盘数据损坏，或恢复检查点校验失败。
    Corrupt,
    /// workspace 使用了当前版本不支持的数据格式。
    UnsupportedFormat,
    /// 请求不是合法 JSON 对象、缺少 / 类型错误的 `protocol_version`、未知命令或缺少 / 类型错误的参数。
    InvalidCommand,
    /// 请求的 `protocol_version` 不是当前协议版本。
    UnsupportedProtocolVersion,
    /// 响应或命令规范编码无法序列化。
    Serialization,
    /// 响应不是合法信封（例如伪造 `ok: true` 但没有 `result`）。
    InvalidResponse,
}

impl ErrorCode {
    /// 线协议中的稳定字符串形式（与 serde 的 snake_case 输出一致）。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Io => "io",
            Self::Json => "json",
            Self::Config => "config",
            Self::InvalidInput => "invalid_input",
            Self::QuotaExceeded => "quota_exceeded",
            Self::Locked => "locked",
            Self::NotFound => "not_found",
            Self::PermissionDenied => "permission_denied",
            Self::Corrupt => "corrupt",
            Self::UnsupportedFormat => "unsupported_format",
            Self::InvalidCommand => "invalid_command",
            Self::UnsupportedProtocolVersion => "unsupported_protocol_version",
            Self::Serialization => "serialization",
            Self::InvalidResponse => "invalid_response",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 协议边界返回的错误；`code` 适合稳定分支，`message` 只供日志 / 人读。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineError {
    /// 稳定的机器可读错误码。
    pub code: ErrorCode,
    /// 人类可读诊断信息，不保证跨版本稳定。
    pub message: String,
}

impl EngineError {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for EngineError {}

impl From<MemoryError> for EngineError {
    fn from(error: MemoryError) -> Self {
        let code = match &error {
            MemoryError::Io(_) => ErrorCode::Io,
            MemoryError::Json(_) => ErrorCode::Json,
            MemoryError::Config(_) => ErrorCode::Config,
            MemoryError::InvalidInput(_) => ErrorCode::InvalidInput,
            MemoryError::Locked(_) => ErrorCode::Locked,
            MemoryError::NotFound(_) => ErrorCode::NotFound,
            MemoryError::PermissionDenied(_) => ErrorCode::PermissionDenied,
            MemoryError::Corrupt(_) => ErrorCode::Corrupt,
            MemoryError::UnsupportedFormat(_) => ErrorCode::UnsupportedFormat,
            MemoryError::QuotaExceeded(_) => ErrorCode::QuotaExceeded,
        };
        Self::new(code, error.to_string())
    }
}

fn default_category() -> String {
    "general".to_string()
}

fn default_episode_kind() -> String {
    "event".to_string()
}

fn default_episode_importance() -> u8 {
    3
}

fn default_true() -> bool {
    true
}

/// `stage` 的参数：追加一条临时流水（同时进入上下文窗口）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageParams {
    /// 粗分类：`action / screenshot / decision / error / reasoning / state / unknown`。
    pub kind: CoarseType,
    /// 流水内容。
    pub content: String,
    /// 来源标识；缺省为空字符串。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// 覆盖该流水类型的默认风险等级。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<RiskLevel>,
    /// 覆盖该流水类型的默认验证状态。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<VerifyStatus>,
    /// 任意附加元数据。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

impl StageParams {
    fn into_parts(self) -> (CoarseType, String, StageOptions) {
        let mut options = StageOptions::default().source(self.source.unwrap_or_default());
        if let Some(value) = self.risk {
            options = options.risk_level(value);
        }
        if let Some(value) = self.verify {
            options = options.verify_status(value);
        }
        if let Some(value) = self.metadata {
            options = options.metadata(value);
        }
        (self.kind, self.content, options)
    }
}

/// `archive` 的参数；缺省 `archive` 命令等同于 `params: {}`。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArchiveParams {
    /// 只写入指定分类；不传则按粗分类自动路由。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<ArchiveCategory>,
}

/// `remember` 的参数。默认仍是“模型自述、未确认”。
///
/// 经 `ScopedEngineMemory` 执行时，设置 `verified=true`、`provenance=user` 或
/// `source=user-confirmed` 需要令牌同时具备目标命名空间的 `write + confirm`；全权宿主不受能力令牌限制。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RememberParams {
    /// 知识正文。
    pub text: String,
    /// 分类；缺省 `general`。
    #[serde(default = "default_category")]
    pub category: String,
    /// 显式 `doc_id`；不传则按正文生成。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<String>,
    /// 目标命名空间；缺省 `default`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// 来源标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// 来源可信层级；缺省 `model`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
    /// 是否声明已确认；默认 `false`。
    #[serde(default)]
    pub verified: bool,
    /// 可选置信度 `[0, 1]`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    /// 标签。
    #[serde(default)]
    pub tags: Vec<String>,
    /// 引用的概念 ID（概念图管理本身属于原生 API）。
    #[serde(default)]
    pub concepts: Vec<String>,
    /// 证据链。
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    /// 可选外部 embedding。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<Vec<f32>>,
    /// 重要度 `1..=5`；缺省使用核心默认值 3。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub importance: Option<u8>,
    /// 固定住、跳过自动生命周期归档；默认 `false`。
    #[serde(default)]
    pub pinned: bool,
    /// 显式 TTL（逻辑时钟单位，必须 > 0）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl: Option<i64>,
    /// 生命周期锚点（逻辑时钟值）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reinforced_at: Option<i64>,
    /// 可选主张键（同命名空间单值槽位）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_key: Option<String>,
    /// 主张生效的逻辑时间下界（含）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<i64>,
    /// 主张失效的逻辑时间上界（不含）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<i64>,
    /// 显式取代的当前链尾主张 doc_id；取代自本条 valid_from 起生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    /// 确认覆盖 / 更新冲突报告里的已有条目；默认 `false`。
    #[serde(default)]
    pub confirm: bool,
}

impl RememberParams {
    fn into_request(self) -> RememberRequest {
        let mut request = RememberRequest::new(self.text, self.category);
        if let Some(value) = self.doc_id {
            request = request.doc_id(value);
        }
        if let Some(value) = self.namespace {
            request = request.namespace(value);
        }
        if let Some(value) = self.source {
            request = request.source(value);
        }
        if let Some(value) = self.provenance {
            request = request.provenance(value);
        }
        request = request.verified(self.verified);
        if let Some(value) = self.confidence {
            request = request.confidence(value);
        }
        for value in self.tags {
            request = request.tag(value);
        }
        for value in self.concepts {
            request = request.concept(value);
        }
        for value in self.evidence {
            request = request.evidence(value);
        }
        if let Some(value) = self.vector {
            request = request.vector(value);
        }
        if let Some(value) = self.importance {
            request = request.importance(value);
        }
        request = request.pinned(self.pinned);
        if let Some(value) = self.ttl {
            request = request.ttl(value);
        }
        if let Some(value) = self.last_reinforced_at {
            request = request.last_reinforced_at(value);
        }
        if let Some(value) = self.claim_key {
            request = request.claim_key(value);
        }
        if let Some(value) = self.valid_from {
            request = request.valid_from(value);
        }
        if let Some(value) = self.valid_until {
            request = request.valid_until(value);
        }
        if let Some(value) = self.supersedes {
            request = request.supersedes(value);
        }
        request.confirm(self.confirm)
    }
}

/// `recall` 的参数：知识检索。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecallParams {
    /// 查询文本。
    pub query: String,
    /// 返回条数；缺省使用核心 `rag_top_k`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_k: Option<usize>,
    /// 只在指定分类内检索。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// 只在指定命名空间内检索。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// `hybrid`（默认）/ `bm25` / `vector`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<SearchMode>,
    /// 外部查询向量。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_vector: Option<Vec<f32>>,
    /// 是否包含已软归档的知识；默认 `false`。
    #[serde(default)]
    pub include_archived: bool,
    /// 必须全部出现的标签（trim 后精确比较；空标签返回 `invalid_input`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_tags: Vec<String>,
    /// 改做长文档固定窗口 passage 检索；默认 `false`。需要 `mode=bm25`。
    #[serde(default)]
    pub passages: bool,
    /// passage 模式每窗 Unicode 字符数；缺省 400，仅 `passages=true` 时生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage_chars: Option<usize>,
    /// passage 模式相邻窗口重叠字符数；缺省 80，仅 `passages=true` 时生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage_overlap: Option<usize>,
    /// 可选逻辑时间点；按主张有效区间和已生效取代过滤知识 / passage 候选。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<i64>,
}

impl RecallParams {
    fn into_parts(self) -> (String, SearchOptions, Option<(usize, usize)>) {
        let mut options = SearchOptions::default();
        if let Some(value) = self.top_k {
            options = options.top_k(value);
        }
        if let Some(value) = self.category {
            options = options.category(value);
        }
        if let Some(value) = self.namespace {
            options = options.namespace(value);
        }
        if let Some(value) = self.mode {
            options = options.mode(value);
        }
        if let Some(value) = self.query_vector {
            options = options.query_vector(value);
        }
        for tag in self.required_tags {
            options = options.require_tag(tag);
        }
        if let Some(at) = self.as_of {
            options = options.as_of(at);
        }
        options = options.include_archived(self.include_archived);
        let passage = self.passages.then(|| {
            (
                self.passage_chars.unwrap_or(400),
                self.passage_overlap.unwrap_or(80),
            )
        });
        (self.query, options, passage)
    }
}

/// `recall_evidence` 的参数：在 token 预算内跨知识、passage、Episode 和图关联组织证据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecallEvidenceParams {
    /// 非空查询文本。
    pub query: String,
    /// 证据正文估算 token 总预算，必须大于 0。
    pub token_budget: usize,
    /// 最多返回条数；缺省 12。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_k: Option<usize>,
    /// 每个来源通道候选上限；缺省 32。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_limit: Option<usize>,
    /// 单命名空间过滤。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// 知识整条检索模式；缺省 hybrid。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<SearchMode>,
    /// 知识整条检索的外部查询向量。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_vector: Option<Vec<f32>>,
    /// 是否纳入软归档知识；缺省 false。
    #[serde(default)]
    pub include_archived: bool,
    /// 所有来源都必须出现的标签；缺省空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_tags: Vec<String>,
    /// 是否加入 passage 通道；缺省 true。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_passages: Option<bool>,
    /// 是否加入 Episode 通道；缺省 true。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_episodes: Option<bool>,
    /// 是否加入图关联通道；缺省 true。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_graph: Option<bool>,
    /// 图关联最大跳数；缺省 2，范围 1..=8。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph_max_hops: Option<usize>,
    /// passage 每窗 Unicode 字符数；缺省 400。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage_chars: Option<usize>,
    /// passage 相邻窗口重叠字符数；缺省 80。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage_overlap: Option<usize>,
    /// 逻辑当前时间。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<i64>,
    /// 可选逻辑时间点；只取该时刻有效且未被已生效取代遮蔽的知识 / passage / 图关联候选。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_of: Option<i64>,
    /// 逻辑时间新鲜度半衰期。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recency_half_life: Option<i64>,
    /// 可替换的评分权重。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weights: Option<EvidenceWeights>,
}

impl RecallEvidenceParams {
    fn into_parts(self) -> (String, EvidenceOptions) {
        let mut options = EvidenceOptions::new(self.token_budget);
        if let Some(value) = self.top_k {
            options = options.top_k(value);
        }
        if let Some(value) = self.candidate_limit {
            options = options.candidate_limit(value);
        }
        if let Some(value) = self.namespace {
            options = options.namespace(value);
        }
        if let Some(value) = self.mode {
            options = options.mode(value);
        }
        if let Some(value) = self.query_vector {
            options = options.query_vector(value);
        }
        options = options.include_archived(self.include_archived);
        options = options.require_tags(self.required_tags);
        options = options
            .include_passages(self.include_passages.unwrap_or(true))
            .include_episodes(self.include_episodes.unwrap_or(true))
            .include_graph(self.include_graph.unwrap_or(true));
        if let Some(value) = self.graph_max_hops {
            options = options.graph_max_hops(value);
        }
        if let Some(value) = self.passage_chars {
            options.passage_chars = value;
        }
        if let Some(value) = self.passage_overlap {
            options.passage_overlap = value;
        }
        if let Some(value) = self.now {
            options = options.now(value);
        }
        if let Some(value) = self.as_of {
            options = options.as_of(value);
        }
        if let Some(value) = self.recency_half_life {
            options = options.recency_half_life(value);
        }
        if let Some(value) = self.weights {
            options = options.weights(value);
        }
        (self.query, options)
    }
}

/// `get_knowledge` 的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetKnowledgeParams {
    /// 精确文档 ID。
    pub doc_id: String,
}

/// `list_knowledge` 的参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListKnowledgeParams {
    /// 可选分类过滤。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// `confirm_knowledge` 的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmKnowledgeParams {
    /// 要确认的精确文档 ID。
    pub doc_id: String,
}

/// `create_namespace` 的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateNamespaceParams {
    /// 命名空间名（小写字母 / 数字开头，可含 `_ - .`）。
    pub name: String,
}

/// `record_episode` 的参数：记录一条通用事件。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordEpisodeParams {
    /// 逻辑时钟刻度；由宿主定义单位。
    pub occurred_at: i64,
    /// 事件摘要（不能为空）。
    pub summary: String,
    /// 可选显式 ID；已存在的 ID 不会被覆盖。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode_id: Option<String>,
    /// 事件类型；缺省 `event`。
    #[serde(default = "default_episode_kind")]
    pub kind: String,
    /// 目标命名空间；缺省 `default`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// 参与者。
    #[serde(default)]
    pub participants: Vec<String>,
    /// 类型化参与者角色；被指派者会自动并入参与者。
    #[serde(default)]
    pub participant_roles: Vec<EpisodeParticipantRole>,
    /// 直接因果前置 Episode ID。
    #[serde(default)]
    pub caused_by: Vec<String>,
    /// 可选地点。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// 重要度 `1..=5`；缺省 3。
    #[serde(default = "default_episode_importance")]
    pub importance: u8,
    /// 标签。
    #[serde(default)]
    pub tags: Vec<String>,
    /// 来源标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// 结构化详情（不参与检索）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl RecordEpisodeParams {
    fn into_request(self) -> EpisodeRequest {
        let mut request = EpisodeRequest::new(self.occurred_at, self.summary)
            .kind(self.kind)
            .importance(self.importance);
        if let Some(value) = self.episode_id {
            request = request.episode_id(value);
        }
        if let Some(value) = self.namespace {
            request = request.namespace(value);
        }
        for value in self.participants {
            request = request.participant(value);
        }
        for role in self.participant_roles {
            request = request.role(role.participant, role.role);
        }
        for value in self.caused_by {
            request = request.caused_by(value);
        }
        if let Some(value) = self.location {
            request = request.location(value);
        }
        for value in self.tags {
            request = request.tag(value);
        }
        if let Some(value) = self.source {
            request = request.source(value);
        }
        if let Some(value) = self.details {
            request = request.details(value);
        }
        request
    }
}

/// `write_batch` 中的一条操作；JSON 使用内部标签 `op`（`remember` / `record_episode` /
/// `remove_knowledge` / `remove_episode` / `upsert_concept` / `relate` / `remove_concept` / `unrelate`）。
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BatchWriteParams {
    /// 一条知识写入，走核心 remember 的冲突 / 配额语义。
    Remember {
        /// 与独立 `remember` 命令相同的参数。
        params: RememberParams,
    },
    /// 一条 Episode 记录，走核心因果 / 配额语义。
    RecordEpisode {
        /// 与独立 `record_episode` 命令相同的参数。
        params: RecordEpisodeParams,
    },
    /// 按 ID 删除一条知识（v5 新增）；`removed:false` 表示不存在，不是错误。
    RemoveKnowledge {
        /// 要删除的知识 ID。
        params: RemoveKnowledgeParams,
    },
    /// 按 ID 硬删除一条 Episode（v5 新增）；`removed:false` 表示不存在，不是错误。
    RemoveEpisode {
        /// 要删除的 Episode ID。
        params: RemoveEpisodeParams,
    },
    /// 创建或替换一个概念（v6 新增）。
    UpsertConcept {
        /// 概念参数。
        params: UpsertConceptParams,
    },
    /// 新增或更新一条概念关系（v6 新增）。
    Relate {
        /// 关系参数。
        params: RelateParams,
    },
    /// 删除一个概念并级联删除其关系（v6 新增）；`removed:false` 表示不存在。
    RemoveConcept {
        /// 要删除的概念 ID。
        params: RemoveConceptParams,
    },
    /// 删除一条关系（v6 新增）；`removed:false` 表示不存在。
    Unrelate {
        /// 要删除的关系 ID。
        params: UnrelateParams,
    },
}

/// `write_batch` 中 `remove_knowledge` 的参数（v5 新增）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveKnowledgeParams {
    /// 精确知识 ID。
    pub doc_id: String,
}

/// `write_batch` 中 `remove_episode` 的参数（v5 新增）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveEpisodeParams {
    /// 精确 Episode ID。
    pub episode_id: String,
}

fn default_graph_namespace() -> String {
    "default".to_string()
}

fn default_relation_weight() -> f64 {
    1.0
}

/// `write_batch` 中 `upsert_concept` 的参数（v6 新增）；程序化构造和 JSON 都省略空别名 / 描述即可。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpsertConceptParams {
    /// 稳定概念 ID。
    pub concept_id: String,
    /// 主名称。
    pub name: String,
    /// 目标命名空间；缺省 `"default"`。
    #[serde(default = "default_graph_namespace")]
    pub namespace: String,
    /// 别名列表；缺省空。
    #[serde(default)]
    pub aliases: Vec<String>,
    /// 可选描述。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl UpsertConceptParams {
    fn into_request(self) -> ConceptRequest {
        ConceptRequest {
            concept_id: self.concept_id,
            name: self.name,
            namespace: self.namespace,
            aliases: self.aliases,
            description: self.description,
        }
    }
}

/// `write_batch` 中 `relate` 的参数（v6 新增）；`from` / `to` 是概念 ID。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelateParams {
    /// 起点概念 ID。
    pub from: String,
    /// 终点概念 ID。
    pub to: String,
    /// 关系类型。
    pub kind: String,
    /// 关联强度 `(0, 1]`；缺省 1.0。
    #[serde(default = "default_relation_weight")]
    pub weight: f64,
    /// 可选备注。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl RelateParams {
    fn into_request(self) -> RelationRequest {
        RelationRequest {
            from: self.from,
            to: self.to,
            kind: self.kind,
            weight: self.weight,
            note: self.note,
        }
    }
}

/// `write_batch` 中 `remove_concept` 的参数（v6 新增）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveConceptParams {
    /// 精确概念 ID。
    pub concept_id: String,
}

/// `write_batch` 中 `unrelate` 的参数（v6 新增）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnrelateParams {
    /// 精确关系 ID。
    pub relation_id: String,
}

/// `write_batch` 的参数（v2 新增，v5 扩展可删除，v6 扩展概念图）；`writes` 必填，可以是空数组（不落盘）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteBatchParams {
    /// 按顺序执行的批量写操作。
    pub writes: Vec<BatchWriteParams>,
}

impl WriteBatchParams {
    fn into_writes(self) -> Vec<BatchWrite> {
        self.writes
            .into_iter()
            .map(|write| match write {
                BatchWriteParams::Remember { params } => {
                    BatchWrite::Remember(params.into_request())
                }
                BatchWriteParams::RecordEpisode { params } => {
                    BatchWrite::RecordEpisode(params.into_request())
                }
                BatchWriteParams::RemoveKnowledge { params } => BatchWrite::RemoveKnowledge {
                    doc_id: params.doc_id,
                },
                BatchWriteParams::RemoveEpisode { params } => BatchWrite::RemoveEpisode {
                    episode_id: params.episode_id,
                },
                BatchWriteParams::UpsertConcept { params } => {
                    BatchWrite::UpsertConcept(params.into_request())
                }
                BatchWriteParams::Relate { params } => BatchWrite::Relate(params.into_request()),
                BatchWriteParams::RemoveConcept { params } => BatchWrite::RemoveConcept {
                    concept_id: params.concept_id,
                },
                BatchWriteParams::Unrelate { params } => BatchWrite::Unrelate {
                    relation_id: params.relation_id,
                },
            })
            .collect()
    }
}

/// `search_episodes` 的参数；所有过滤条件同时生效（AND）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchEpisodesParams {
    /// 查询文本；空字符串为按发生时间倒序的浏览。
    #[serde(default)]
    pub query: String,
    /// 返回条数；缺省 10。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_k: Option<usize>,
    /// 只在指定命名空间内检索。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// 必须全部出席的参与者。
    #[serde(default)]
    pub participants: Vec<String>,
    /// 必须全部匹配的类型化角色指派。
    #[serde(default)]
    pub participant_roles: Vec<EpisodeParticipantRole>,
    /// 限定地点。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// 限定事件类型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// 发生时间下界（含）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_occurred_at: Option<i64>,
    /// 发生时间上界（含）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_occurred_at: Option<i64>,
    /// 最低重要度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_importance: Option<u8>,
    /// 是否包含已撤回 / 已更正的旧事件；默认 `false`。
    #[serde(default)]
    pub include_withdrawn: bool,
    /// 必须全部出现的标签（trim 后精确比较；空标签返回 `invalid_input`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_tags: Vec<String>,
}

impl SearchEpisodesParams {
    fn into_parts(self) -> (String, EpisodeSearchOptions) {
        let options = EpisodeSearchOptions {
            top_k: self.top_k,
            namespace: self.namespace,
            participants: self.participants,
            participant_roles: self.participant_roles,
            location: self.location,
            kind: self.kind,
            from_occurred_at: self.from_occurred_at,
            to_occurred_at: self.to_occurred_at,
            min_importance: self.min_importance,
            include_withdrawn: self.include_withdrawn,
            required_tags: self.required_tags,
        };
        (self.query, options)
    }
}

/// `context_add` 的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextAddParams {
    /// 要追加的上下文文本；空文本返回 `added: false`。
    pub text: String,
    /// 来源标识；缺省为空字符串。
    #[serde(default)]
    pub source: String,
}

/// `context_clear` 的参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextClearParams {
    /// `Some(true/false)` 强制创建 / 不创建清空前快照；不传遵循核心配置（默认创建）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<bool>,
}

/// `checkpoint_create` 的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointCreateParams {
    /// 检查点名称；可重复，查找同名时取最新。
    pub name: String,
    /// 可选备注。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// `checkpoint_restore` 的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointRestoreParams {
    /// 检查点 ID，或精确名称（取最新）。
    pub target: String,
    /// 从目标状态创建并切换到新分支；不指定则回到目标所属分支。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// 是否在恢复前自动保存当前状态；默认 `true`。
    #[serde(default = "default_true")]
    pub save_current: bool,
}

impl CheckpointRestoreParams {
    /// 默认从目标恢复，并在恢复前自动保护当前状态。
    pub fn new(target: impl Into<String>) -> Self {
        Self {
            target: target.into(),
            branch: None,
            save_current: true,
        }
    }

    /// 从目标状态创建并切换到指定新分支。
    pub fn branch(mut self, branch: impl Into<String>) -> Self {
        self.branch = Some(branch.into());
        self
    }

    /// 设置是否自动保存恢复前状态。
    pub fn save_current(mut self, save_current: bool) -> Self {
        self.save_current = save_current;
        self
    }
}

/// `checkpoint_delete` 的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointDeleteParams {
    /// 精确检查点 ID。
    pub checkpoint_id: String,
}

/// `run_maintenance` 的参数：逻辑时钟与可独立关闭的维护步骤（v10）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunMaintenanceParams {
    /// 宿主提供的逻辑时钟；不读取系统时间。
    pub now: i64,
    /// 可选 Episode → 知识显式巩固策略；省略跳过。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consolidation: Option<ConsolidationPolicy>,
    /// 可选生命周期衰减 / TTL 软归档策略；省略跳过。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<LifecyclePolicy>,
    /// 是否先保护性软归档失效 Episode 来源的 Active 派生知识。
    #[serde(default)]
    pub quarantine_invalid_derived: bool,
}

impl RunMaintenanceParams {
    fn into_policy(self) -> MaintenancePolicy {
        let mut policy = MaintenancePolicy::new(self.now);
        if let Some(consolidation) = self.consolidation {
            policy = policy.consolidation(consolidation);
        }
        if let Some(lifecycle) = self.lifecycle {
            policy = policy.lifecycle(lifecycle);
        }
        policy.quarantine_invalid_derived(self.quarantine_invalid_derived)
    }
}

/// `erase_knowledge` 的参数（v10，宿主管理命令）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EraseKnowledgeParams {
    /// 要定向硬擦除的知识文档 ID。
    pub doc_id: String,
}

/// `claim_timeline` 的参数（v10，宿主管理命令）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimTimelineParams {
    /// 主张槽位键（非空）。
    pub claim_key: String,
    /// 命名空间；省略使用 `default`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
}

/// `set_quota_policy` 的参数（v3 新增）；`policy` 里省略的可选字段按 `None` 处理。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetQuotaPolicyParams {
    /// 新的完整写侧配额策略；未给出的字段视为不限制。
    pub policy: QuotaPolicy,
}

/// 一条类型化命令；JSON 使用内部标签 `op`（snake_case），数据放在 `params` 对象中。
///
/// 无参数命令（`status`、`get_quota`、`get_workspace_usage`、`checkpoint_list`、`checkpoint_branches`）没有 `params` 字段。
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EngineCommand {
    /// 只读状态：核心统计、当前分支与 poisoned 状态。
    Status,
    /// 读取当前写侧配额策略与知识 + Episode 使用量（v3 新增，无参数）。
    GetQuota,
    /// 读取整个 workspace 常规文件的实际占用快照（v4 新增，无参数）。
    GetWorkspaceUsage,
    /// 在运行中替换写侧配额策略并返回新策略与当前用量（v3 新增）。
    SetQuotaPolicy {
        /// 新策略参数。
        params: SetQuotaPolicyParams,
    },
    /// 追加一条临时流水（同时进入上下文窗口）。
    Stage {
        /// 流水参数。
        params: StageParams,
    },
    /// 把临时流水归档到分类文件（幂等）。
    Archive {
        /// 归档参数；省略时归档全部。
        #[serde(default)]
        params: ArchiveParams,
    },
    /// 写入一条知识；走核心冲突闸门，默认未确认。
    Remember {
        /// 知识写入参数。
        params: RememberParams,
    },
    /// 检索知识。
    Recall {
        /// 检索参数。
        params: RecallParams,
    },
    /// 在 token 预算内跨知识、passage、Episode 与图关联组织可解释证据（v8 新增）。
    RecallEvidence {
        /// 证据回忆参数。
        params: RecallEvidenceParams,
    },
    /// 只读审计由 Episode 证据支撑的知识是否引用已撤回 / 已更正 / 缺失来源（v9，无参数、宿主命令）。
    AuditDerivedMemory,
    /// 显式软归档隔离仍为 Active 且证据已失效的派生知识（v9，无参数、宿主命令）。
    QuarantineInvalidDerivedMemory,
    /// 显式运行一次确定性的派生隔离 / Episode 巩固 / 生命周期软归档维护（v10，宿主命令）。
    RunMaintenance {
        /// 维护策略与逻辑时钟。
        params: RunMaintenanceParams,
    },
    /// 定向硬擦除知识、证据引用、相关副本与日志，并返回统一残留报告（v10，宿主命令）。
    EraseKnowledge {
        /// 目标知识文档 ID。
        params: EraseKnowledgeParams,
    },
    /// 按取代链旧到新列出一个主张槽位的全部版本（v10，宿主命令）。
    ClaimTimeline {
        /// 命名空间与主张键。
        params: ClaimTimelineParams,
    },
    /// 按 ID 获取一条知识；不存在返回 `null`。
    GetKnowledge {
        /// 文档 ID。
        params: GetKnowledgeParams,
    },
    /// 列出知识（可按分类过滤）。
    ListKnowledge {
        /// 可选的分类过滤。
        #[serde(default)]
        params: ListKnowledgeParams,
    },
    /// 确认一条知识（用户 / 宿主确认）。
    ConfirmKnowledge {
        /// 文档 ID。
        params: ConfirmKnowledgeParams,
    },
    /// 创建一个命名空间（`default` 总是存在）。
    CreateNamespace {
        /// 命名空间参数。
        params: CreateNamespaceParams,
    },
    /// 记录一条通用事件。
    RecordEpisode {
        /// 事件参数。
        params: RecordEpisodeParams,
    },
    /// 检索通用事件。
    SearchEpisodes {
        /// 事件检索参数。
        params: SearchEpisodesParams,
    },
    /// 以单个核心事务顺序执行多条知识写入 / Episode 记录（v2 新增）。
    WriteBatch {
        /// 批量写参数。
        params: WriteBatchParams,
    },
    /// 往上下文窗口追加一条内容。
    ContextAdd {
        /// 上下文追加参数。
        params: ContextAddParams,
    },
    /// 清空上下文窗口（默认按核心配置先快照）。
    ContextClear {
        /// 是否创建清空前快照；省略时遵循核心配置。
        #[serde(default)]
        params: ContextClearParams,
    },
    /// 创建全量记忆检查点。
    CheckpointCreate {
        /// 检查点参数。
        params: CheckpointCreateParams,
    },
    /// 按创建序号列出全量记忆检查点。
    CheckpointList,
    /// 从检查点恢复全部业务记忆层，默认先自动保存当前状态。
    CheckpointRestore {
        /// 恢复参数。
        params: CheckpointRestoreParams,
    },
    /// 列出时间线分支及其头检查点。
    CheckpointBranches,
    /// 删除未被分支头或其它检查点父链引用的精确检查点 ID。
    CheckpointDelete {
        /// 要删除的检查点 ID。
        params: CheckpointDeleteParams,
    },
}

/// 一条命令的成功结果；JSON 使用内部标签 `kind`（snake_case）。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineReply {
    /// 总体状态。
    Status {
        /// 核心统计。
        stats: agfm_core::HubStats,
        /// 若 hub 因未完成的恢复 / 清空事务被隔离，给出原因。
        poisoned_reason: Option<String>,
    },
    /// 当前写侧配额策略与知识 + Episode 使用量（v3）。
    Quota {
        /// 当前配额策略。
        policy: QuotaPolicy,
        /// 当前配额使用量快照。
        usage: QuotaUsage,
    },
    /// 运行中配额策略已替换（v3）。
    QuotaPolicySet {
        /// 替换后的策略。
        policy: QuotaPolicy,
        /// 替换后、按当前记录计算的用量快照。
        usage: QuotaUsage,
    },
    /// 整个 workspace 常规文件的实际占用快照（v4）。
    WorkspaceUsage {
        /// 13 个固定区域的字节数与总和；这是只读观测，不是全局磁盘配额。
        usage: agfm_core::WorkspaceUsage,
    },
    /// 临时流水已写入。
    Staged {
        /// 写入的记录。
        record: StagingRecord,
    },
    /// 归档完成。
    Archived {
        /// 归档统计。
        stats: ArchivalStats,
    },
    /// 知识写入结果（含冲突 / 未变更状态）。
    Remembered {
        /// 核心写入结果。
        result: RememberResult,
    },
    /// 知识检索结果。
    Recalled {
        /// 命中列表（已按 trust 加权并按分数排序）。
        hits: Vec<SearchHit>,
        /// 请求 `passages=true` 时返回的长文档窗口；此时 `hits` 为空数组。
        #[serde(skip_serializing_if = "Option::is_none")]
        passages: Option<Vec<agfm_core::PassageHit>>,
    },
    /// 预算内跨层证据包（v8 新增）。
    EvidenceRecalled {
        /// 带引用、分数分解、理由与预算统计的证据包。
        pack: EvidencePack,
    },
    /// 派生知识证据审计结果（v9）。
    DerivedMemoryAudited {
        /// 只读审计报告。
        audit: DerivedMemoryAudit,
    },
    /// 显式隔离结果（v9）。
    DerivedMemoryQuarantined {
        /// 动作前审计、实际新归档与原本已归档数量。
        report: DerivedQuarantineReport,
    },
    /// 一次确定性维护的完整报告（v10）。
    MaintenanceRun {
        /// 各启用步骤的报告。
        report: MaintenanceReport,
    },
    /// 定向硬擦除报告（v10）。
    KnowledgeErased {
        /// 清除范围、数量与统一残留报告。
        report: ErasureReport,
    },
    /// 一个主张槽位的完整版本链（v10）。
    ClaimTimeline {
        /// 使用的命名空间。
        namespace: String,
        /// 规范化前的请求主张键。
        claim_key: String,
        /// 旧到新的全部版本；不存在为空。
        entries: Vec<ClaimTimelineEntry>,
    },
    /// 按 ID 查询的知识；不存在时 `doc` 为 `null`。
    Knowledge {
        /// 文档；不存在为 `None`。
        doc: Option<KnowledgeDoc>,
    },
    /// 按分类列出的知识。
    KnowledgeList {
        /// 文档列表。
        docs: Vec<KnowledgeDoc>,
    },
    /// 已确认的知识。
    KnowledgeConfirmed {
        /// 更新后的文档。
        doc: KnowledgeDoc,
    },
    /// 命名空间已创建。
    NamespaceCreated {
        /// 命名空间信息。
        namespace: NamespaceInfo,
    },
    /// 通用事件已记录。
    EpisodeRecorded {
        /// 写入的事件。
        episode: Episode,
    },
    /// 事件检索结果。
    EpisodesSearched {
        /// 命中列表。
        hits: Vec<EpisodeHit>,
    },
    /// v2 的批量操作结果；只在整批核心提交成功后返回。v5 起 `report.outcomes` 还可能是
    /// `knowledge_removed { doc_id, removed }` / `episode_removed { episode_id, removed }`；v6 起还可能是
    /// `concept_upserted { concept }` / `relation_related { relation }` /
    /// `concept_removed { concept_id, removed }` / `relation_unrelated { relation_id, removed }`。
    BatchWritten {
        /// 与输入同序的批量写报告。
        report: BatchReport,
    },
    /// 上下文条目已追加。
    ContextAdded {
        /// 是否实际新增（空文本为 `false`）。
        added: bool,
        /// 追加后的上下文信息。
        info: ContextInfo,
    },
    /// 上下文已清空。
    ContextCleared {
        /// 被清掉的估算 token 数。
        tokens_cleared: usize,
        /// 清空后的上下文信息。
        info: ContextInfo,
    },
    /// 全量检查点已创建。
    CheckpointCreated {
        /// 新检查点。
        checkpoint: MemoryCheckpoint,
    },
    /// 全量检查点列表。
    CheckpointsListed {
        /// 按创建序号升序的检查点。
        checkpoints: Vec<MemoryCheckpoint>,
    },
    /// 已从检查点恢复全部业务层。
    CheckpointRestored {
        /// 恢复报告。
        report: MemoryRestoreReport,
    },
    /// 时间线分支列表。
    BranchesListed {
        /// 当前活动分支名。
        active_branch: String,
        /// 所有分支及其头。
        branches: Vec<MemoryBranch>,
    },
    /// 检查点删除结果。
    CheckpointDeleted {
        /// 被删除的精确 ID。
        checkpoint_id: String,
        /// 是否确实删除了（不存在为 `false`）。
        deleted: bool,
    },
}

/// JSON 协议的统一响应信封。成功与失败都可直接反序列化为结构化字段。
#[derive(Debug, Clone, Serialize)]
pub struct EngineEnvelope {
    /// 本响应使用的线协议版本。
    pub protocol_version: u32,
    /// 是否成功。
    pub ok: bool,
    /// 成功结果；失败时缺省。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<EngineReply>,
    /// 失败错误；成功时缺省。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<EngineError>,
}

impl EngineEnvelope {
    fn success(result: EngineReply) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    fn failure(error: EngineError) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            ok: false,
            result: None,
            error: Some(error),
        }
    }
}

/// 一个宿主循环持有的安全句柄；单写者串行调用，互斥 / 线程调度由宿主负责。
///
/// 它拥有 `MemoryHub` 的文件锁；drop 时锁随 hub 释放。`hub()` 只提供只读访问；
/// 高级 / 管理操作继续使用原生 Rust API，协议不覆盖完整 API。
pub struct EngineMemory {
    hub: MemoryHub,
}

impl EngineMemory {
    /// 打开或创建一个使用默认配置的 workspace；同一路径同时只能有一个持有者。
    pub fn open(path: impl AsRef<Path>) -> Result<Self, EngineError> {
        Ok(Self {
            hub: MemoryHub::open(path).map_err(EngineError::from)?,
        })
    }

    /// 使用完整 [`Config`] 打开或创建 workspace。
    pub fn open_with_config(config: Config) -> Result<Self, EngineError> {
        Ok(Self {
            hub: MemoryHub::with_config(config).map_err(EngineError::from)?,
        })
    }

    /// 只读访问底层 [`MemoryHub`]；需要其它层的完整能力时可直接使用原生 Rust API。
    pub fn hub(&self) -> &MemoryHub {
        &self.hub
    }

    /// 执行一条类型化命令；不经过 JSON 编码，也不检查 `protocol_version`。
    pub fn execute(&mut self, command: EngineCommand) -> Result<EngineReply, EngineError> {
        let reply = match command {
            EngineCommand::Status => EngineReply::Status {
                stats: self.hub.stats()?,
                poisoned_reason: self.hub.poisoned_reason().map(str::to_string),
            },
            EngineCommand::GetQuota => EngineReply::Quota {
                policy: self.hub.quota_policy().clone(),
                usage: self.hub.quota_usage()?,
            },
            EngineCommand::GetWorkspaceUsage => EngineReply::WorkspaceUsage {
                usage: self.hub.workspace_usage()?,
            },
            EngineCommand::SetQuotaPolicy { params } => {
                self.hub.set_quota_policy(params.policy)?;
                EngineReply::QuotaPolicySet {
                    policy: self.hub.quota_policy().clone(),
                    usage: self.hub.quota_usage()?,
                }
            }
            EngineCommand::Stage { params } => {
                let (kind, content, options) = params.into_parts();
                let record = self.hub.stage(kind, &content, options)?;
                EngineReply::Staged { record }
            }
            EngineCommand::Archive { params } => EngineReply::Archived {
                stats: self.hub.process_archival(params.category)?,
            },
            EngineCommand::Remember { params } => EngineReply::Remembered {
                result: self.hub.remember(params.into_request())?,
            },
            EngineCommand::Recall { params } => {
                let (query, options, passage) = params.into_parts();
                if let Some((passage_chars, overlap_chars)) = passage {
                    let passages =
                        self.hub
                            .search_passages(&query, &options, passage_chars, overlap_chars)?;
                    EngineReply::Recalled {
                        hits: Vec::new(),
                        passages: Some(passages),
                    }
                } else {
                    let hits = self.hub.search(&query, &options)?;
                    EngineReply::Recalled {
                        hits,
                        passages: None,
                    }
                }
            }
            EngineCommand::RecallEvidence { params } => {
                let (query, options) = params.into_parts();
                EngineReply::EvidenceRecalled {
                    pack: self.hub.recall_evidence(&query, &options)?,
                }
            }
            EngineCommand::AuditDerivedMemory => EngineReply::DerivedMemoryAudited {
                audit: self.hub.audit_derived_memory(),
            },
            EngineCommand::QuarantineInvalidDerivedMemory => {
                EngineReply::DerivedMemoryQuarantined {
                    report: self.hub.quarantine_invalid_derived_memory()?,
                }
            }
            EngineCommand::RunMaintenance { params } => EngineReply::MaintenanceRun {
                report: self.hub.run_maintenance(&params.into_policy())?,
            },
            EngineCommand::EraseKnowledge { params } => EngineReply::KnowledgeErased {
                report: self.hub.erase_knowledge(&params.doc_id)?,
            },
            EngineCommand::ClaimTimeline { params } => {
                let namespace = params.namespace.unwrap_or_else(|| "default".to_string());
                let entries = self.hub.claim_timeline(&namespace, &params.claim_key)?;
                EngineReply::ClaimTimeline {
                    namespace,
                    claim_key: params.claim_key,
                    entries,
                }
            }
            EngineCommand::GetKnowledge { params } => EngineReply::Knowledge {
                doc: self.hub.get_knowledge(&params.doc_id).cloned(),
            },
            EngineCommand::ListKnowledge { params } => EngineReply::KnowledgeList {
                docs: self.hub.list_knowledge(params.category.as_deref()),
            },
            EngineCommand::ConfirmKnowledge { params } => EngineReply::KnowledgeConfirmed {
                doc: self.hub.confirm_knowledge(&params.doc_id)?,
            },
            EngineCommand::CreateNamespace { params } => EngineReply::NamespaceCreated {
                namespace: self.hub.create_namespace(&params.name)?,
            },
            EngineCommand::RecordEpisode { params } => EngineReply::EpisodeRecorded {
                episode: self.hub.record_episode(params.into_request())?,
            },
            EngineCommand::SearchEpisodes { params } => {
                let (query, options) = params.into_parts();
                let hits = self.hub.search_episodes(&query, &options)?;
                EngineReply::EpisodesSearched { hits }
            }
            EngineCommand::WriteBatch { params } => {
                let report = self.hub.write_batch(params.into_writes())?;
                EngineReply::BatchWritten { report }
            }
            EngineCommand::ContextAdd { params } => {
                let added = self.hub.add_to_context(&params.text, &params.source)?;
                EngineReply::ContextAdded {
                    added,
                    info: self.hub.context_info(),
                }
            }
            EngineCommand::ContextClear { params } => {
                let tokens_cleared = self.hub.clear_context(params.snapshot)?;
                EngineReply::ContextCleared {
                    tokens_cleared,
                    info: self.hub.context_info(),
                }
            }
            EngineCommand::CheckpointCreate { params } => {
                let checkpoint = self
                    .hub
                    .create_memory_checkpoint(&params.name, params.message.as_deref())?;
                EngineReply::CheckpointCreated { checkpoint }
            }
            EngineCommand::CheckpointList => EngineReply::CheckpointsListed {
                checkpoints: self.hub.list_memory_checkpoints(),
            },
            EngineCommand::CheckpointRestore { params } => {
                let mut options = MemoryRestoreOptions::new().save_current(params.save_current);
                if let Some(branch) = params.branch {
                    options = options.branch(branch);
                }
                let report = self
                    .hub
                    .restore_memory_checkpoint(&params.target, options)?;
                EngineReply::CheckpointRestored { report }
            }
            EngineCommand::CheckpointBranches => EngineReply::BranchesListed {
                active_branch: self.hub.current_memory_branch().to_string(),
                branches: self.hub.list_memory_branches(),
            },
            EngineCommand::CheckpointDelete { params } => {
                let deleted = self.hub.delete_memory_checkpoint(&params.checkpoint_id)?;
                EngineReply::CheckpointDeleted {
                    checkpoint_id: params.checkpoint_id,
                    deleted,
                }
            }
        };
        Ok(reply)
    }

    /// 把类型化命令编码为当前版本的线格式（在对象顶层加入 `protocol_version`）。
    pub fn encode_command(command: &EngineCommand) -> Result<String, EngineError> {
        let mut value = serde_json::to_value(command)
            .map_err(|error| EngineError::new(ErrorCode::Serialization, error.to_string()))?;
        value
            .as_object_mut()
            .ok_or_else(|| {
                EngineError::new(ErrorCode::Serialization, "command must encode as an object")
            })?
            .insert(
                "protocol_version".to_string(),
                Value::from(PROTOCOL_VERSION),
            );
        serde_json::to_string(&value)
            .map_err(|error| EngineError::new(ErrorCode::Serialization, error.to_string()))
    }

    /// 执行一条 JSON 命令并返回 JSON 响应。
    ///
    /// 缺少 / 非整数 `protocol_version`、不兼容版本、坏 JSON、未知命令或缺参数都转为统一错误信封，
    /// 不 panic、不退出进程。宿主必须先检查顶层 `ok` 并核对 `protocol_version`，再读取 `result` / `error`。
    pub fn execute_json(&mut self, input: &str) -> String {
        let envelope = match decode_command(input) {
            Ok(command) => match self.execute(command) {
                Ok(result) => EngineEnvelope::success(result),
                Err(error) => EngineEnvelope::failure(error),
            },
            Err(error) => EngineEnvelope::failure(error),
        };
        serde_json::to_string(&envelope).unwrap_or_else(|_| {
            format!(
                r#"{{"protocol_version":{PROTOCOL_VERSION},"ok":false,"error":{{"code":"serialization","message":"response serialization failed"}}}}"#
            )
        })
    }

    /// 校验一条 JSON 响应信封并只返回成功 `result`；错误信封返回其 [`EngineError`]。
    ///
    /// 版本不匹配返回 `unsupported_protocol_version`；坏 JSON、伪造的 `{ok:true}` 或缺失 `result` /
    /// 错误对象返回 `invalid_response`。这不替代调用方检查原始文本的版本。
    pub fn parse_envelope(json: &str) -> Result<Value, EngineError> {
        let value: Value = serde_json::from_str(json)
            .map_err(|error| EngineError::new(ErrorCode::InvalidResponse, error.to_string()))?;
        let object = value.as_object().ok_or_else(|| {
            EngineError::new(ErrorCode::InvalidResponse, "response must be an object")
        })?;
        match object.get("protocol_version").and_then(Value::as_u64) {
            Some(version) if version == u64::from(PROTOCOL_VERSION) => {}
            Some(_) => {
                return Err(EngineError::new(
                    ErrorCode::UnsupportedProtocolVersion,
                    format!("response protocol_version must be {PROTOCOL_VERSION}"),
                ));
            }
            None => {
                return Err(EngineError::new(
                    ErrorCode::InvalidResponse,
                    "response lacks numeric protocol_version",
                ));
            }
        }
        let Some(ok) = object.get("ok").and_then(Value::as_bool) else {
            return Err(EngineError::new(
                ErrorCode::InvalidResponse,
                "response lacks boolean ok",
            ));
        };
        if ok {
            if object.get("result").is_none_or(Value::is_null)
                || object.get("error").is_some_and(|error| !error.is_null())
            {
                return Err(EngineError::new(
                    ErrorCode::InvalidResponse,
                    "success envelope must have result and no error",
                ));
            }
            Ok(object["result"].clone())
        } else {
            if object.get("result").is_some_and(|result| !result.is_null()) {
                return Err(EngineError::new(
                    ErrorCode::InvalidResponse,
                    "error envelope must not contain result",
                ));
            }
            let error = object.get("error").ok_or_else(|| {
                EngineError::new(
                    ErrorCode::InvalidResponse,
                    "error envelope lacks error object",
                )
            })?;
            let error: EngineError = serde_json::from_value(error.clone()).map_err(|_| {
                EngineError::new(
                    ErrorCode::InvalidResponse,
                    "error envelope lacks a valid error",
                )
            })?;
            Err(error)
        }
    }
}

/// 带能力令牌作用域的协议句柄（0.8 补齐）。
///
/// 与 [`EngineMemory`] 不同，它不暴露底层 [`MemoryHub`]，只允许令牌权限内的知识与 Episode 单条命令及 `write_batch`（v6 起批次可含概念图操作）：
/// `remember` / `recall` / `get_knowledge` / `list_knowledge` / `confirm_knowledge` /
/// `record_episode` / `search_episodes`，以及逐项预检的 `write_batch`。每次执行都通过核心
/// [`agfm_core::MemorySession`] 重新校验权利与命名空间，保留核心的审计与隐藏计数语义；协议结果只返回允许的
/// 命中，不暴露 `hidden`。范围外错误不包含隐藏命名空间；跨命名空间 ID / 因果 / 关系端点冲突若由隐藏命名空间占用，
/// 返回脱敏 `permission_denied`；向量维度错误不含隐藏文档或维度。批次预检覆盖每项知识、Episode 与概念图写入 / 删除 / 关系操作；整批预检失败时不会进入
/// 核心事务或产生部分写入。v6 的图 batch 经此受限句柄时由核心 `MemorySession::write_batch` 逐项按概念所属命名空间
/// 或关系起点检查写权限，权限内的图批次可提交，越权批次在写盘前整批返回 `permission_denied`。
///
/// 这是**协议命令层的权限边界**，不是操作系统沙箱 / 进程隔离：令牌字符串由宿主持有，句柄仍独占 workspace 锁。
/// 宿主管理命令（`status` / 配额 / workspace 占用 / `stage` / `archive` / 命名空间 / 上下文 / 检查点等）在此句柄下
/// 一律返回 `permission_denied`；需要完整能力时使用 [`EngineMemory`] 或原生 Rust API。
pub struct ScopedEngineMemory {
    engine: EngineMemory,
    token: String,
}

impl ScopedEngineMemory {
    /// 打开或创建 workspace，并验证令牌可用于创建受限会话（实际权利在每条命令执行时再次检查）。
    pub fn open(path: impl AsRef<Path>, token: impl Into<String>) -> Result<Self, EngineError> {
        Self::new(EngineMemory::open(path)?, token.into())
    }

    /// 使用完整 [`Config`] 打开 workspace；令牌作用域规则与 [`Self::open`] 相同。
    pub fn open_with_config(config: Config, token: impl Into<String>) -> Result<Self, EngineError> {
        Self::new(EngineMemory::open_with_config(config)?, token.into())
    }

    fn new(mut engine: EngineMemory, token: String) -> Result<Self, EngineError> {
        // 验证令牌存在、未过期且未撤销；MemorySession 不缓存任何权限判断。
        {
            let _session = engine.hub.session(&token)?;
        }
        Ok(Self { engine, token })
    }

    fn session(&mut self) -> Result<agfm_core::MemorySession<'_>, EngineError> {
        self.engine
            .hub
            .session(&self.token)
            .map_err(EngineError::from)
    }

    /// 执行一条类型化命令；只接受令牌作用域内的知识／Episode 检索与单条命令、`recall_evidence` 和 `write_batch`
    /// （v6 起批次可含概念图操作）。过期／撤销的会话返回权限错误。
    pub fn execute(&mut self, command: EngineCommand) -> Result<EngineReply, EngineError> {
        let reply = match command {
            EngineCommand::Remember { params } => {
                let mut session = self.session()?;
                EngineReply::Remembered {
                    result: session.remember(params.into_request())?,
                }
            }
            EngineCommand::Recall { params } => {
                let (query, options, passage) = params.into_parts();
                let mut session = self.session()?;
                if let Some((passage_chars, overlap_chars)) = passage {
                    let passages =
                        session.search_passages(&query, &options, passage_chars, overlap_chars)?;
                    EngineReply::Recalled {
                        hits: Vec::new(),
                        passages: Some(passages),
                    }
                } else {
                    let outcome = session.search(&query, &options)?;
                    EngineReply::Recalled {
                        hits: outcome.hits,
                        passages: None,
                    }
                }
            }
            EngineCommand::RecallEvidence { params } => {
                let (query, options) = params.into_parts();
                let mut session = self.session()?;
                EngineReply::EvidenceRecalled {
                    pack: session.recall_evidence(&query, &options)?,
                }
            }
            EngineCommand::GetKnowledge { params } => {
                let mut session = self.session()?;
                EngineReply::Knowledge {
                    doc: session.get(&params.doc_id)?,
                }
            }
            EngineCommand::ListKnowledge { params } => {
                let session = self.session()?;
                EngineReply::KnowledgeList {
                    docs: session.try_list(params.category.as_deref())?,
                }
            }
            EngineCommand::ConfirmKnowledge { params } => {
                let mut session = self.session()?;
                EngineReply::KnowledgeConfirmed {
                    doc: session.confirm(&params.doc_id)?,
                }
            }
            EngineCommand::RecordEpisode { params } => {
                let mut session = self.session()?;
                EngineReply::EpisodeRecorded {
                    episode: session.record_episode(params.into_request())?,
                }
            }
            EngineCommand::SearchEpisodes { params } => {
                let (query, options) = params.into_parts();
                let mut session = self.session()?;
                let outcome = session.search_episodes(&query, &options)?;
                EngineReply::EpisodesSearched { hits: outcome.hits }
            }
            EngineCommand::WriteBatch { params } => {
                let mut session = self.session()?;
                let report = session.write_batch(params.into_writes())?;
                EngineReply::BatchWritten { report }
            }
            _ => {
                return Err(EngineError::new(
                    ErrorCode::PermissionDenied,
                    "令牌作用域协议句柄只允许权限内的知识／Episode 检索与单条命令、recall_evidence 及 write_batch（v6 批次可含概念图）；管理命令与其它层不接受能力令牌"
                        .to_string(),
                ));
            }
        };
        Ok(reply)
    }

    /// 把类型化命令编码为当前协议版本的线格式；与 [`EngineMemory::encode_command`] 相同。
    pub fn encode_command(command: &EngineCommand) -> Result<String, EngineError> {
        EngineMemory::encode_command(command)
    }

    /// 执行一条 JSON 命令并返回统一信封；版本 / 解析规则与 [`EngineMemory::execute_json`] 相同。
    pub fn execute_json(&mut self, input: &str) -> String {
        let envelope = match decode_command(input) {
            Ok(command) => match self.execute(command) {
                Ok(result) => EngineEnvelope::success(result),
                Err(error) => EngineEnvelope::failure(error),
            },
            Err(error) => EngineEnvelope::failure(error),
        };
        serde_json::to_string(&envelope).unwrap_or_else(|_| {
            format!(
                r#"{{"protocol_version":{PROTOCOL_VERSION},"ok":false,"error":{{"code":"serialization","message":"response serialization failed"}}}}"#
            )
        })
    }
}

fn decode_command(input: &str) -> Result<EngineCommand, EngineError> {
    let value: Value = serde_json::from_str(input)
        .map_err(|error| EngineError::new(ErrorCode::InvalidCommand, error.to_string()))?;
    let object = value.as_object().ok_or_else(|| {
        EngineError::new(ErrorCode::InvalidCommand, "command must be a JSON object")
    })?;
    let Some(version) = object.get("protocol_version") else {
        return Err(EngineError::new(
            ErrorCode::InvalidCommand,
            "protocol_version is required",
        ));
    };
    let Some(version) = version.as_u64() else {
        return Err(EngineError::new(
            ErrorCode::InvalidCommand,
            "protocol_version must be an unsigned integer",
        ));
    };
    if version != u64::from(PROTOCOL_VERSION) {
        return Err(EngineError::new(
            ErrorCode::UnsupportedProtocolVersion,
            format!("protocol_version must be {PROTOCOL_VERSION}; refusing incompatible request"),
        ));
    }
    serde_json::from_value(value)
        .map_err(|error| EngineError::new(ErrorCode::InvalidCommand, error.to_string()))
}

#[cfg(doctest)]
#[doc = include_str!("../../docs/PROTOCOL.md")]
pub struct ProtocolExamples;
