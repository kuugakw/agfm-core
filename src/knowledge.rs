//! 知识层：一条一条可检索、可审查的知识，以及本地检索引擎。
//!
//! 相比 Python 原型，这一层吸收 dsh-ai-for-memory 插件踩过的坑：
//! - **来源与确认是一等字段**：模型写入默认 `provenance = model`、`verified = false`，检索时降权；
//! - **写入冲突闸门**：用已有 `doc_id` 改写、或与已有条目高度相似但不完全相同，都需要 `confirm = true`
//!   才覆盖；被拦下的写入不会改动磁盘；确认覆盖会记录 `changes` 与 `revision`；
//! - **JSON 是唯一事实来源**：每个 `doc_id` 一个 JSON 文件；BM25 索引在内存中由文档构建/增量维护；
//! - **hybrid 用 RRF 排名融合**，不再把 BM25 与余弦分数做无意义的线性混合；
//! - **已确认知识优先**：最终分数乘以可解释的 trust 权重。

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::access::{validate_namespace_name, DEFAULT_NAMESPACE};
use crate::error::{MemoryError, Result};
use crate::lifecycle::{
    decay_steps, decayed_importance, ttl_expired, validate_importance, validate_ttl,
    LifecycleArchiveReason, LifecycleArchivedItem, LifecyclePolicy, LifecycleReport,
    LifecycleStatus, DEFAULT_MEMORY_IMPORTANCE, MAX_MEMORY_IMPORTANCE,
};
use crate::model::{Provenance, SearchMode};
use crate::quota::{persisted_json_len, RecordBudget};
use crate::text;
use crate::util;

const RRF_K: f64 = 10.0;
const BM25_K1: f64 = 1.5;
const BM25_B: f64 = 0.75;
/// 持久化窗口词频索引所在的隐藏目录（位于 `knowledge/` 下）。
const PASSAGE_INDEX_DIR: &str = ".agfm-passage-index";
const PASSAGE_INDEX_FORMAT: &str = "agfm-passage-doc-index";
const PASSAGE_INDEX_VERSION: u32 = 1;
const PASSAGE_INDEX_MANIFEST_FILE: &str = "manifest.json";
const PASSAGE_INDEX_MANIFEST_FORMAT: &str = "agfm-passage-index-manifest";
/// 检索结果摘要片段的字符上限。
pub const SNIPPET_MAX_CHARS: usize = 160;

/// 一条知识的外部证据引用。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    /// 证据类型，如 `web`、`context`、`dialogue`、`file`。
    pub kind: String,
    /// 引用 / 定位信息。
    #[serde(default)]
    pub reference: String,
    /// 可选时间。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

impl Evidence {
    /// 创建一条证据引用。
    pub fn new(kind: impl Into<String>, reference: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            reference: reference.into(),
            at: None,
        }
    }
}

/// 一条知识的改写 / 确认历史。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeChange {
    /// 发生时间。
    pub at: String,
    /// 原因，如 `overwrite_confirmed`、`similar_text_confirmed`、`verified`。
    pub reason: String,
    /// 改写前的正文（确认 / 覆盖时记录）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_text: Option<String>,
}

/// 一条知识文档（JSON 文件名由 `doc_id` 的脱敏主干 + 哈希构成）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeDoc {
    /// 唯一标识。
    pub doc_id: String,
    /// 所属命名空间；0.1.0 的旧文档缺省归入 [`DEFAULT_NAMESPACE`]。
    #[serde(default = "default_namespace")]
    pub namespace: String,
    /// 正文。
    pub text: String,
    /// 分类（宿主自定义，如 `world_facts`、`dialogue`、`errors_fixes`）。
    pub category: String,
    /// 来源标识；缺失时归为 `unknown`。
    #[serde(default = "default_source")]
    pub source: String,
    /// 来源可信层级，默认 `model`。
    #[serde(default)]
    pub provenance: Provenance,
    /// 是否已由用户 / 宿主确认。
    #[serde(default)]
    pub verified: bool,
    /// 可选置信度 `[0, 1]`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    /// 标签（也参与检索）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// 引用的概念 ID（概念关系图的联想入口；跨命名空间或未知的引用不参与联想）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub concepts: Vec<String>,
    /// 证据链。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
    /// 修订号，从 1 开始；每次覆盖或确认都会 +1。
    #[serde(default)]
    pub revision: u32,
    /// 创建时间（RFC 3339）。
    pub created_at: String,
    /// 最近更新时间（RFC 3339）。
    pub updated_at: String,
    /// 改写 / 确认历史。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<KnowledgeChange>,
    /// 可选外部 embedding；缺省时用本地哈希向量检索。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<Vec<f32>>,
    /// 重要度 `1..=5`，默认 3；只用于生命周期策略 / 可解释报告，不改变既有 BM25 排名。
    #[serde(default = "default_knowledge_importance")]
    pub importance: u8,
    /// 是否禁止**自动**生命周期归档；显式 remove / clear / 手动 archive 不受影响。
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    /// 生命周期状态；归档保留文件和完整正文，默认检索跳过，`include_archived(true)` 可查。
    #[serde(default)]
    pub status: LifecycleStatus,
    /// 显式强化次数。
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub reinforcement_count: u32,
    /// 最近一次强化（或创建时宿主传入）的逻辑时钟锚点；用于衰减与 TTL 起算，不参与全文索引。
    /// `None` 表示没有锚点：不衰减、TTL 不生效（直到一次 `reinforce_knowledge`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reinforced_at: Option<i64>,
    /// 显式 TTL（逻辑时钟单位，必须 > 0）；从 `last_reinforced_at` 起算，每次强化续期。
    /// `None` 表示没有 TTL。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttl: Option<i64>,
    /// 可选主张键（同一命名空间内单值槽位）；普通知识为 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_key: Option<String>,
    /// 主张生效的逻辑时间下界（含）；`None` 表示无下界。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<i64>,
    /// 主张失效的逻辑时间上界（不含）；`None` 表示无上界。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<i64>,
    /// 本主张显式取代的前一主张文档 ID；取代从本主张的 `valid_from` 起生效。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

fn default_source() -> String {
    "unknown".to_string()
}

/// 主张槽位时间线上的一条版本；按取代链从最早到最新排列。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaimTimelineEntry {
    /// 知识文档 ID。
    pub doc_id: String,
    /// 完整正文。
    pub text: String,
    /// 分类。
    pub category: String,
    /// 生效下界（含）；`None` 表示无下界。
    pub valid_from: Option<i64>,
    /// 失效上界（不含）；`None` 表示无上界。
    pub valid_until: Option<i64>,
    /// 显式取代的前一版本 ID。
    pub supersedes: Option<String>,
    /// 取代本版本的下一版本 ID；链尾为 `None`。
    pub superseded_by: Option<String>,
    /// 当前软归档 / 使用状态。
    pub status: LifecycleStatus,
    /// 是否经宿主 / 用户验证。
    pub verified: bool,
}

fn default_namespace() -> String {
    DEFAULT_NAMESPACE.to_string()
}

fn default_knowledge_importance() -> u8 {
    DEFAULT_MEMORY_IMPORTANCE
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

impl KnowledgeDoc {
    /// 当前是否是正常参与默认检索的 Active 知识。
    pub fn is_active(&self) -> bool {
        self.status == LifecycleStatus::Active
    }

    /// 在给定逻辑时间与衰减周期下的有效重要度；原 `importance` 不被修改。
    ///
    /// 没有 `last_reinforced_at` 锚点时不衰减。
    pub fn effective_importance_at(&self, now: i64, stale_after: i64) -> u8 {
        decayed_importance(
            self.importance,
            decay_steps(self.last_reinforced_at, now, stale_after),
        )
    }

    /// 在给定逻辑时间上，显式 `ttl` 是否已到期（从 `last_reinforced_at` 起算）。
    pub fn ttl_expired_at(&self, now: i64) -> bool {
        ttl_expired(self.ttl, self.last_reinforced_at, now)
    }

    /// 检索时使用的可信度权重（1.0 为最高）。
    ///
    /// 已确认 = 1.0；未确认时 `user > authored > model`。
    pub fn trust_weight(&self) -> f64 {
        if self.verified {
            1.0
        } else {
            match self.provenance {
                Provenance::User => 0.95,
                Provenance::Authored => 0.85,
                Provenance::Model => 0.7,
            }
        }
    }
}

/// 写入一条知识的请求。
///
/// [`RememberRequest::new`] 的默认值是“模型自述”：`provenance = model`、`verified = false`。
/// 宿主应用确认过的事实时请显式调用 `.verified(true).provenance(Provenance::User)`，
/// 或之后用 `MemoryHub::confirm_knowledge(doc_id)`。
///
/// 注意：同分类已有规范化后完全相同的正文时，`remember` 返回 `Unchanged`，只保留已有文档，
/// 不会应用本请求里的 `verified / provenance / source / tags / evidence` 等元数据修改。
/// 已有条目的元数据请用 [`KnowledgeStore::update_metadata`] / [`KnowledgeUpdate`] 更新；
/// 只升级确认状态也可以用 `confirm_knowledge`。
#[derive(Debug, Clone)]
pub struct RememberRequest {
    /// 可选的显式 `doc_id`；不传则按正文生成 `k_<hash>`。
    pub doc_id: Option<String>,
    /// 正文（不能为空）。
    pub text: String,
    /// 分类（不能为空）。
    pub category: String,
    /// 目标命名空间；缺省是 [`DEFAULT_NAMESPACE`]。
    pub namespace: String,
    /// 来源标识；空字符串会被归一为 `unknown`。
    pub source: String,
    /// 来源可信层级。
    pub provenance: Provenance,
    /// 是否已确认。
    pub verified: bool,
    /// 可选置信度 `[0, 1]`。
    pub confidence: Option<f64>,
    /// 标签。
    pub tags: Vec<String>,
    /// 引用的概念 ID（不要求此刻已存在，未知 / 跨命名空间的引用不会参与联想）。
    pub concepts: Vec<String>,
    /// 证据链。
    pub evidence: Vec<Evidence>,
    /// 可选外部 embedding；提供后该文档的向量通道只与传入 `query_vector` 的查询比较。
    pub vector: Option<Vec<f32>>,
    /// 重要度 `1..=5`，默认 3；只影响生命周期策略与报告，不改变检索排名。
    pub importance: u8,
    /// 是否固定住、跳过自动生命周期归档；默认 false。
    pub pinned: bool,
    /// 显式 TTL（逻辑时钟单位，必须 > 0）；从 `last_reinforced_at` 起算。默认无 TTL。
    pub ttl: Option<i64>,
    /// 创建时的初始强化锚点（逻辑时钟值）；不设则文档不衰减、TTL 不生效（直到强化）。
    pub last_reinforced_at: Option<i64>,
    /// 是否确认覆盖 / 更新已有条目。
    pub confirm: bool,
    /// 可选主张键；要求非空并 trim。普通写入不设置。
    pub claim_key: Option<String>,
    /// 主张生效的逻辑时间下界（含）；依赖 `claim_key`。
    pub valid_from: Option<i64>,
    /// 主张失效的逻辑时间上界（不含）；依赖 `claim_key`，必须大于 `valid_from`（若二者都有）。
    pub valid_until: Option<i64>,
    /// 显式取代的前一主张文档 ID；要求 `claim_key` 与 `valid_from=Some(_)`，形成单线取代链。
    pub supersedes: Option<String>,
}

impl RememberRequest {
    /// 创建一个默认“模型自述、未确认”的写入请求。
    pub fn new(text: impl Into<String>, category: impl Into<String>) -> Self {
        Self {
            doc_id: None,
            text: text.into(),
            category: category.into(),
            namespace: DEFAULT_NAMESPACE.to_string(),
            source: "unknown".to_string(),
            provenance: Provenance::Model,
            verified: false,
            confidence: None,
            tags: Vec::new(),
            concepts: Vec::new(),
            evidence: Vec::new(),
            vector: None,
            importance: DEFAULT_MEMORY_IMPORTANCE,
            pinned: false,
            ttl: None,
            last_reinforced_at: None,
            confirm: false,
            claim_key: None,
            valid_from: None,
            valid_until: None,
            supersedes: None,
        }
    }

    /// 指定显式 `doc_id`。
    pub fn doc_id(mut self, doc_id: impl Into<String>) -> Self {
        self.doc_id = Some(doc_id.into());
        self
    }

    /// 设置目标命名空间（必须已通过 `MemoryHub::create_namespace` 创建；`default` 总是存在）。
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = namespace.into();
        self
    }

    /// 设置来源标识。
    pub fn source(mut self, source: impl Into<String>) -> Self {
        self.source = source.into();
        self
    }

    /// 设置来源可信层级。
    pub fn provenance(mut self, provenance: Provenance) -> Self {
        self.provenance = provenance;
        self
    }

    /// 设置是否已确认。
    pub fn verified(mut self, verified: bool) -> Self {
        self.verified = verified;
        self
    }

    /// 设置置信度。
    pub fn confidence(mut self, confidence: f64) -> Self {
        self.confidence = Some(confidence);
        self
    }

    /// 追加一个标签。
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    /// 追加一个概念引用。
    pub fn concept(mut self, concept_id: impl Into<String>) -> Self {
        self.concepts.push(concept_id.into());
        self
    }

    /// 追加多个概念引用。
    pub fn concepts<I, S>(mut self, concepts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.concepts.extend(concepts.into_iter().map(Into::into));
        self
    }

    /// 追加一条证据引用。
    pub fn evidence(mut self, evidence: Evidence) -> Self {
        self.evidence.push(evidence);
        self
    }

    /// 传入外部 embedding。
    pub fn vector(mut self, vector: Vec<f32>) -> Self {
        self.vector = Some(vector);
        self
    }

    /// 设置重要度（必须在 `1..=5` 内）。
    pub fn importance(mut self, importance: u8) -> Self {
        self.importance = importance;
        self
    }

    /// 设置是否固定住、跳过自动生命周期归档。
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// 设置显式 TTL（逻辑时钟单位，必须 > 0）。需要锚点才生效：同时传
    /// [`Self::last_reinforced_at`]（或之后调用 `reinforce_knowledge`）。
    pub fn ttl(mut self, ttl: i64) -> Self {
        self.ttl = Some(ttl);
        self
    }

    /// 创建时的初始强化锚点（逻辑时钟值）。
    pub fn last_reinforced_at(mut self, now: i64) -> Self {
        self.last_reinforced_at = Some(now);
        self
    }

    /// 设置是否确认覆盖冲突中报告的已有条目。
    pub fn confirm(mut self, confirm: bool) -> Self {
        self.confirm = confirm;
        self
    }

    /// 声明该知识是某单值主张槽位的一条断言；同命名空间的键按规范化文本比较。
    pub fn claim_key(mut self, claim_key: impl Into<String>) -> Self {
        self.claim_key = Some(claim_key.into());
        self
    }

    /// 设置主张生效的逻辑时间下界（含）。
    pub fn valid_from(mut self, at: i64) -> Self {
        self.valid_from = Some(at);
        self
    }

    /// 设置主张失效的逻辑时间上界（不含）。
    pub fn valid_until(mut self, at: i64) -> Self {
        self.valid_until = Some(at);
        self
    }

    /// 显式声明取代前一条主张；取代从本条的 `valid_from` 起生效，不修改旧文档。
    pub fn supersedes(mut self, doc_id: impl Into<String>) -> Self {
        self.supersedes = Some(doc_id.into());
        self
    }
}

/// 对已有知识条目的元数据更新；字段为 `None` 表示保持原值。
///
/// 这是 [`KnowledgeStore::remember`] 返回 `unchanged` 之后的显式更新通道：
/// 正文、`doc_id`、`created_at` 和原 revision 不变；实际有变化时 `revision + 1`，
/// 追加一条 `metadata_updated` 的 [`KnowledgeChange`]，并重建分类 / 标签 / 向量索引。
///
/// 可选值需要区分“保持不变”和“清空”：
/// - `confidence: None` 保持原值；`Some(None)` 清空；使用 [`Self::clear_confidence`]。
/// - `vector: None` 保持原值；`Some(None)` 清空；使用 [`Self::clear_vector`]。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KnowledgeUpdate {
    /// 新分类；必须非空，且不能把同文条目移入已有同文条目的分类。
    pub category: Option<String>,
    /// 新来源标识；空字符串会归一为 `unknown`。
    pub source: Option<String>,
    /// 新来源可信层级。
    pub provenance: Option<Provenance>,
    /// 新确认状态。
    pub verified: Option<bool>,
    /// 置信度更新；`Some(None)` 清空已有置信度。
    pub confidence: Option<Option<f64>>,
    /// 完整替换标签列表；`Some(vec![])` 清空。
    pub tags: Option<Vec<String>>,
    /// 完整替换概念引用；`Some(vec![])` 清空（见 [`Self::clear_concepts`]）。
    pub concepts: Option<Vec<String>>,
    /// 完整替换证据链；`Some(vec![])` 清空。
    pub evidence: Option<Vec<Evidence>>,
    /// 外部向量更新；`Some(None)` 清空已有向量。
    pub vector: Option<Option<Vec<f32>>>,
    /// 新重要度 `1..=5`。
    pub importance: Option<u8>,
    /// 是否固定住（跳过自动生命周期归档）。
    pub pinned: Option<bool>,
    /// 生命周期状态；手动软归档 / 重新激活走这里（见 [`Self::archive`] / [`Self::activate`]）。
    pub status: Option<LifecycleStatus>,
    /// TTL 更新；`Some(None)` 清空已有 TTL（见 [`Self::clear_ttl`]）。
    pub ttl: Option<Option<i64>>,
    /// 清空指向已擦除旧版本 / 人工断链的 `supersedes` 引用；不会改写正文或有效期。
    pub clear_supersedes: bool,
}

impl KnowledgeUpdate {
    /// 创建一个所有字段保持不变的更新。
    pub fn new() -> Self {
        Self::default()
    }

    /// 更新分类。
    pub fn category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }

    /// 更新来源标识。
    pub fn source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// 更新来源可信层级。
    pub fn provenance(mut self, provenance: Provenance) -> Self {
        self.provenance = Some(provenance);
        self
    }

    /// 更新确认状态。
    pub fn verified(mut self, verified: bool) -> Self {
        self.verified = Some(verified);
        self
    }

    /// 设置置信度（必须在 `[0, 1]` 内且有限）。
    pub fn confidence(mut self, confidence: f64) -> Self {
        self.confidence = Some(Some(confidence));
        self
    }

    /// 清空已有置信度。
    pub fn clear_confidence(mut self) -> Self {
        self.confidence = Some(None);
        self
    }

    /// 完整替换标签；空集合会清空。
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags = Some(tags.into_iter().map(Into::into).collect());
        self
    }

    /// 完整替换概念引用；空集合会清空。
    pub fn concepts<I, S>(mut self, concepts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.concepts = Some(concepts.into_iter().map(Into::into).collect());
        self
    }

    /// 清空概念引用。
    pub fn clear_concepts(mut self) -> Self {
        self.concepts = Some(Vec::new());
        self
    }

    /// 完整替换证据链；空集合会清空。
    pub fn evidence(mut self, evidence: Vec<Evidence>) -> Self {
        self.evidence = Some(evidence);
        self
    }

    /// 设置外部向量（必须非空、有限，且与知识库现有外部向量同维）。
    pub fn vector(mut self, vector: Vec<f32>) -> Self {
        self.vector = Some(Some(vector));
        self
    }

    /// 清空已有外部向量，恢复本地哈希向量检索。
    pub fn clear_vector(mut self) -> Self {
        self.vector = Some(None);
        self
    }

    /// 更新重要度（必须在 `1..=5` 内）。
    pub fn importance(mut self, importance: u8) -> Self {
        self.importance = Some(importance);
        self
    }

    /// 更新固定状态（`true` 跳过自动生命周期归档）。
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = Some(pinned);
        self
    }

    /// 手动软归档（不删除，默认检索跳过）。显式操作，对 `pinned` 条目同样生效。
    pub fn archive(mut self) -> Self {
        self.status = Some(LifecycleStatus::Archived);
        self
    }

    /// 手动重新激活已软归档的知识（`reinforce` 也会激活并强化）。
    pub fn activate(mut self) -> Self {
        self.status = Some(LifecycleStatus::Active);
        self
    }

    /// 设置 TTL（逻辑时钟单位，必须 > 0）；从最近强化锚点起算。
    pub fn ttl(mut self, ttl: i64) -> Self {
        self.ttl = Some(Some(ttl));
        self
    }

    /// 清除已有 TTL。
    pub fn clear_ttl(mut self) -> Self {
        self.ttl = Some(None);
        self
    }

    /// 清空 `supersedes` 反向引用（例如该旧文档已被硬擦除）；其它字段按本次更新保持不变。
    pub fn clear_supersedes(mut self) -> Self {
        self.clear_supersedes = true;
        self
    }
}

/// [`RememberResult`] 的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RememberStatus {
    /// 新建了一条知识。
    Created,
    /// 已确认覆盖 / 更新了已有知识。
    Updated,
    /// 与已有条目完全相同，未做改动。
    Unchanged,
    /// 检测到冲突，需要调用方 `confirm = true` 后再试；本次没有写入。
    NeedsConfirmation,
}

impl RememberStatus {
    /// 序列化 / CLI 使用的规范字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Updated => "updated",
            Self::Unchanged => "unchanged",
            Self::NeedsConfirmation => "needs_confirmation",
        }
    }
}

impl std::fmt::Display for RememberStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 需要确认的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictReason {
    /// 显式指定的 `doc_id` 已存在且内容不同。
    ExistingDocId,
    /// 同一分类里存在高度相似但文本不同的条目。
    SimilarText,
}

/// 结构化冲突中发生变化的取值类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StructuredConflictKind {
    /// ASCII 数字 / 小数点 / 百分号组成的数值（可带前导负号）。
    Number,
    /// `http://`、`https://` 或 `www.` 开头的 URL 文本。
    Url,
    /// 显式 `key=value` / `key:value` 的布尔开关；值可为
    /// `true/false`、`on/off`、`yes/no`、`enabled/disabled`、`1/0` 或对应中文。
    Switch,
    /// 显式 `key=value` / `key:value` 的非布尔命名属性；规范化为 `key=value`（按规范化文本小写）。
    /// 布尔赋值归入 [`Self::Switch`]，纯数字键（如时间）不当作属性。
    Attribute,
}

/// 相似 / 覆盖冲突中检测到的一类结构化取值变化。
///
/// 这是附加的差异提示，不改变 `conflict_reason` 或确认闸门：仅当本次 `RememberResult`
/// 已报告 `ExistingDocId` 或 `SimilarText` 冲突时，`structured_conflicts` 才可能非空。
/// `before` / `after` 都是排序去重后的规范值；数字忽略正号、保留负号 / 小数点 / 尾随百分号，
/// URL 保留规范化后的完整 token（去掉外围标点），开关统一为 `key=true` / `key=false`，
/// 非布尔属性统一为 `key=value`（保留值内部的点 / 连字符 / 下划线 / 百分号 / 斜杠，去掉外围标点）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StructuredConflict {
    /// 变化类别。
    pub kind: StructuredConflictKind,
    /// 已有文档中的值（排序去重）。
    pub before: Vec<String>,
    /// 本次请求中的值（排序去重）。
    pub after: Vec<String>,
}

/// [`KnowledgeStore::remember`] 的返回值。
#[derive(Debug, Clone, Serialize)]
pub struct RememberResult {
    /// 结果状态。
    pub status: RememberStatus,
    /// 写入后的新文档，或冲突 / 未变更时磁盘上已有的文档。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc: Option<KnowledgeDoc>,
    /// 相似度（`0.0..=1.0`），仅在需要确认或检测冲突时有意义。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub similarity: Option<f64>,
    /// 需要确认的原因。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict_reason: Option<ConflictReason>,
    /// 冲突双方的数值 / URL / 开关 / 命名属性差异；没有上述冲突或没有检测到差异时为空。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub structured_conflicts: Vec<StructuredConflict>,
}

impl RememberResult {
    /// 是否完成了写入（新建 / 更新）。
    pub fn is_written(&self) -> bool {
        matches!(
            self.status,
            RememberStatus::Created | RememberStatus::Updated
        )
    }
}

fn consume_number(chars: &[char], start: usize, digit_start: usize) -> (String, usize) {
    let mut end = digit_start;
    loop {
        while end < chars.len() && chars[end].is_ascii_digit() {
            end += 1;
        }
        if end + 1 < chars.len() && chars[end] == '.' && chars[end + 1].is_ascii_digit() {
            end += 1;
        } else {
            break;
        }
    }
    if end < chars.len() && chars[end] == '%' {
        end += 1;
    }
    (chars[start..end].iter().collect(), end)
}

fn extract_numbers(normalized: &str) -> BTreeSet<String> {
    let chars: Vec<char> = normalized.chars().collect();
    let mut values = BTreeSet::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].is_ascii_digit() {
            let (value, end) = consume_number(&chars, index, index);
            values.insert(value);
            index = end;
        } else if chars[index] == '-'
            && index + 1 < chars.len()
            && chars[index + 1].is_ascii_digit()
            && (index == 0 || !chars[index - 1].is_alphanumeric())
        {
            let (value, end) = consume_number(&chars, index, index + 1);
            values.insert(value);
            index = end;
        } else {
            index += 1;
        }
    }
    values
}

fn url_boundary_before(normalized: &str, start: usize) -> bool {
    normalized[..start]
        .chars()
        .next_back()
        .is_none_or(|ch| !ch.is_ascii_alphanumeric() && !matches!(ch, '_' | '-'))
}

fn extract_urls(normalized: &str) -> BTreeSet<String> {
    let mut values = BTreeSet::new();
    for (start, _) in normalized.char_indices() {
        let rest = &normalized[start..];
        let scheme = ["https://", "http://", "www."]
            .into_iter()
            .find(|marker| rest.starts_with(marker));
        let Some(scheme) = scheme else {
            continue;
        };
        if !url_boundary_before(normalized, start)
            || (scheme == "www." && normalized[..start].ends_with("//"))
        {
            continue;
        }
        let tail = &rest[scheme.len()..];
        let end = scheme.len()
            + tail
                .char_indices()
                .find_map(|(offset, ch)| {
                    (ch.is_whitespace()
                        || matches!(
                            ch,
                            '"' | '\''
                                | '<'
                                | '>'
                                | '('
                                | ')'
                                | '['
                                | ']'
                                | '{'
                                | '}'
                                | '，'
                                | '。'
                                | '；'
                                | '、'
                                | '！'
                                | '？'
                        ))
                    .then_some(offset)
                })
                .unwrap_or(tail.len());
        let url = rest[..end].trim_end_matches(|ch: char| {
            matches!(ch, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}')
        });
        if url.len() > scheme.len() {
            values.insert(url.to_string());
        }
    }
    values
}

fn switch_value(value: &str) -> Option<bool> {
    match value {
        "true" | "on" | "yes" | "enabled" | "enable" | "1" | "开启" | "启用" | "打开" | "是" => {
            Some(true)
        }
        "false" | "off" | "no" | "disabled" | "disable" | "0" | "关闭" | "禁用" | "停用" | "否" => {
            Some(false)
        }
        _ => None,
    }
}

/// 从空白 / 逗号 / 分号分隔的 `key=value` 或 `key:value` 赋值中取出键和未经末端清理的原值。
fn extract_assignments(normalized: &str) -> Vec<(String, String)> {
    let compact = normalized
        .replace(" =", "=")
        .replace("= ", "=")
        .replace(" :", ":")
        .replace(": ", ":")
        .replace('：', ":");
    let mut assignments = Vec::new();
    for part in
        compact.split(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';' | '，' | '；' | '。'))
    {
        if part.is_empty() || part.contains("://") || part.starts_with("www.") {
            continue;
        }
        let Some((key, value)) = part.split_once('=').or_else(|| part.split_once(':')) else {
            continue;
        };
        let key = key.trim_matches(|ch: char| !ch.is_alphanumeric() && !matches!(ch, '_' | '-'));
        if key.is_empty() {
            continue;
        }
        assignments.push((key.to_string(), value.to_string()));
    }
    assignments
}

fn extract_switches(normalized: &str) -> BTreeSet<String> {
    let mut values = BTreeSet::new();
    for (key, raw_value) in extract_assignments(normalized) {
        let raw_value = raw_value.as_str();
        let value = raw_value.trim_matches(|ch: char| !ch.is_alphanumeric());
        if let Some(flag) = switch_value(value) {
            values.insert(format!("{key}={flag}"));
        }
    }
    values
}

fn extract_attributes(normalized: &str) -> BTreeSet<String> {
    let mut values = BTreeSet::new();
    for (key, raw_value) in extract_assignments(normalized) {
        if key.chars().all(|ch| ch.is_ascii_digit()) {
            // `12:30` 更像时间而不是命名槽位；纯数字键不当作属性。
            continue;
        }
        let value = raw_value
            .trim_matches(|ch: char| {
                !ch.is_alphanumeric() && !matches!(ch, '.' | '-' | '_' | '%' | '/')
            })
            .trim_end_matches('.');
        if value.is_empty() || !value.chars().any(char::is_alphanumeric) {
            continue;
        }
        // 布尔值只报告为 Switch；允许开关值外围带连字符 / 标点时与 Switch 采用同一判定。
        if switch_value(value.trim_matches(|ch: char| !ch.is_alphanumeric())).is_some() {
            continue;
        }
        values.insert(format!("{key}={value}"));
    }
    values
}

fn detect_structured_conflicts(before: &str, after: &str) -> Vec<StructuredConflict> {
    let before = text::normalize_text(before);
    let after = text::normalize_text(after);
    let mut conflicts = Vec::new();
    for (kind, before_values, after_values) in [
        (
            StructuredConflictKind::Number,
            extract_numbers(&before),
            extract_numbers(&after),
        ),
        (
            StructuredConflictKind::Url,
            extract_urls(&before),
            extract_urls(&after),
        ),
        (
            StructuredConflictKind::Switch,
            extract_switches(&before),
            extract_switches(&after),
        ),
        (
            StructuredConflictKind::Attribute,
            extract_attributes(&before),
            extract_attributes(&after),
        ),
    ] {
        if before_values != after_values {
            conflicts.push(StructuredConflict {
                kind,
                before: before_values.into_iter().collect(),
                after: after_values.into_iter().collect(),
            });
        }
    }
    conflicts
}

/// 知识检索选项。
#[derive(Debug, Clone)]
pub struct SearchOptions {
    /// 返回条数；`None` 使用配置的 `rag_top_k`。
    pub top_k: Option<usize>,
    /// 只在某个分类内检索。
    pub category: Option<String>,
    /// 只在某个命名空间内检索；`None` 表示全部可读命名空间。
    pub namespace: Option<String>,
    /// 检索模式，默认 `hybrid`。
    pub mode: SearchMode,
    /// 外部查询向量；只有带外部向量的文档会参与向量通道。
    pub query_vector: Option<Vec<f32>>,
    /// 是否把已软归档（`status = Archived`）的文档也纳入检索；默认 `false` 只检索 Active。
    pub include_archived: bool,
    /// 必须全部出现的标签（去除首尾空白后精确比较；空标签报 `InvalidInput`）。
    pub required_tags: Vec<String>,
    /// 可选逻辑时间点；仅返回该时刻有效（含有效区间且未被已生效取代遮蔽）的知识。
    /// `None` 仍隐藏明确被取代的旧主张，但不按有效区间过滤。
    pub as_of: Option<i64>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            top_k: None,
            category: None,
            namespace: None,
            mode: SearchMode::Hybrid,
            query_vector: None,
            include_archived: false,
            required_tags: Vec::new(),
            as_of: None,
        }
    }
}

impl SearchOptions {
    /// 设置返回条数。
    pub fn top_k(mut self, top_k: usize) -> Self {
        self.top_k = Some(top_k);
        self
    }

    /// 设置分类过滤。
    pub fn category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }

    /// 设置命名空间过滤。
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = Some(namespace.into());
        self
    }

    /// 设置检索模式。
    pub fn mode(mut self, mode: SearchMode) -> Self {
        self.mode = mode;
        self
    }

    /// 设置外部查询向量。
    pub fn query_vector(mut self, vector: Vec<f32>) -> Self {
        self.query_vector = Some(vector);
        self
    }

    /// 是否在检索中包含已软归档的知识（默认不包含）。
    pub fn include_archived(mut self, include: bool) -> Self {
        self.include_archived = include;
        self
    }

    /// 追加一个必须出现的标签；多个标签之间是 AND。
    pub fn require_tag(mut self, tag: impl Into<String>) -> Self {
        self.required_tags.push(tag.into());
        self
    }

    /// 按主张有效期解析到指定逻辑时间点（仅影响知识 / passage / 图关联知识）。
    pub fn as_of(mut self, at: i64) -> Self {
        self.as_of = Some(at);
        self
    }

    /// 追加多个必须出现的标签；重复标签会被规范化去重。
    pub fn require_tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.required_tags.extend(tags.into_iter().map(Into::into));
        self
    }
}

/// 长文档中的一个词面命中窗口。
///
/// 这是 [`KnowledgeStore::search_passages`] 的返回项：`byte_start..byte_end` 是原文的 UTF-8 字节半开区间，
/// `passage` 即该区间原文；`score` 与 `bm25_score` 的关系和普通 [`SearchHit`] 一致（最终分乘 trust 权重）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PassageHit {
    /// 文档 ID。
    pub doc_id: String,
    /// 所属命名空间。
    pub namespace: String,
    /// 分类。
    pub category: String,
    /// BM25 原始得分（窗口内词频，文档语料级 IDF）。
    pub bm25_score: f64,
    /// 最终得分（已乘文档 trust 权重）。
    pub score: f64,
    /// 命中窗口原文。
    pub passage: String,
    /// 窗口在完整正文中的起始 UTF-8 字节偏移。
    pub byte_start: usize,
    /// 窗口在完整正文中的结束 UTF-8 字节偏移（不含）。
    pub byte_end: usize,
}

/// 显式预构建持久化 passage 索引的结果。
///
/// `documents` 总是等于当前可用知识数；每篇文档要么复用有效的磁盘索引（`reused`），要么按正文重新分词并写入
/// （`built`），所以 `built + reused == documents`。索引只是派生缓存，不改文档、结果缓存或检索排序。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PassageIndexReport {
    /// 本次预构建使用的每窗 Unicode 字符数。
    pub passage_chars: usize,
    /// 本次预构建使用的相邻窗口重叠字符数。
    pub overlap_chars: usize,
    /// 参与预构建的知识文档数（含软归档）。
    pub documents: usize,
    /// 从正文重新分词并原子写盘的文档索引数。
    pub built: usize,
    /// 磁盘上已有有效索引、直接复用的文档索引数。
    pub reused: usize,
}

/// 一条检索命中。
#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    /// 文档 ID。
    pub doc_id: String,
    /// 所属命名空间。
    pub namespace: String,
    /// 最终得分（已乘 trust 权重；同一查询内可比，跨查询不可比）。
    pub score: f64,
    /// BM25 原始得分。
    pub bm25_score: f64,
    /// 余弦相似度原始得分。
    pub vector_score: f64,
    /// BM25 通道内排名（1 起）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bm25_rank: Option<usize>,
    /// 向量通道内排名（1 起）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vector_rank: Option<usize>,
    /// 分类。
    pub category: String,
    /// 围绕命中词的摘要片段。
    pub snippet: String,
    /// 完整正文。
    pub text: String,
    /// 是否已确认。
    pub verified: bool,
    /// 来源可信层级。
    pub provenance: Provenance,
    /// 应用到最终得分上的 trust 权重。
    pub trust_weight: f64,
    /// 当前重要度 `1..=5`。
    pub importance: u8,
    /// 是否固定住（跳过自动生命周期归档）。
    pub pinned: bool,
    /// 当前生命周期状态（默认检索只有 `include_archived(true)` 才会出现 Archived）。
    pub status: LifecycleStatus,
}

/// 受限检索的结果：命中 + 被权限排除的命中数量。
///
/// `hidden` 是按同一检索模式本应命中的文档里，因令牌无权读取其命名空间而被排除的数量。
/// 它只给出数量、不泄露正文；对宿主全权检索恒为 `0`。
#[derive(Debug, Clone, Serialize)]
pub struct SearchOutcome {
    /// 可读范围内的命中（按分数排序，已截断到 `top_k`）。
    pub hits: Vec<SearchHit>,
    /// 因权限被排除的命中数量（截断前统计）。
    pub hidden: usize,
}

struct DocIndex {
    tf: HashMap<String, u32>,
    len: usize,
    vector: Vec<f32>,
    /// 向量平方范数，按原始维度顺序以 f64 累加；供精确余弦打分复用。
    vector_norm_sq: f64,
    has_external_vector: bool,
    /// 仅正文的 token 集合（不含 tags / category），供冲突相似度检测复用，避免每次写入重新分词。
    body_tokens: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CanonicalKey {
    namespace: String,
    category: String,
    canonical: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SearchCacheKey {
    query: String,
    top_k: usize,
    category: Option<String>,
    namespace: Option<String>,
    required_tags: Vec<String>,
    mode: SearchMode,
    query_vector: Option<Vec<u32>>,
    include_archived: bool,
    readable: Option<Vec<String>>,
    as_of: Option<i64>,
}

struct SearchCache {
    capacity: usize,
    entries: VecDeque<(SearchCacheKey, SearchOutcome)>,
}

impl SearchCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &SearchCacheKey) -> Option<SearchOutcome> {
        let position = self
            .entries
            .iter()
            .position(|(cached_key, _)| cached_key == key)?;
        let (cached_key, outcome) = self
            .entries
            .remove(position)
            .expect("position came from the same queue");
        let cloned = outcome.clone();
        self.entries.push_back((cached_key, outcome));
        Some(cloned)
    }

    fn put(&mut self, key: SearchCacheKey, outcome: SearchOutcome) {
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
        self.entries.push_back((key, outcome));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct PassageSearchCacheKey {
    query: String,
    top_k: usize,
    category: Option<String>,
    namespace: Option<String>,
    required_tags: Vec<String>,
    include_archived: bool,
    readable: Option<Vec<String>>,
    as_of: Option<i64>,
    passage_chars: usize,
    overlap_chars: usize,
}

struct PassageSearchCache {
    capacity: usize,
    entries: VecDeque<(PassageSearchCacheKey, Vec<PassageHit>)>,
}

impl PassageSearchCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &PassageSearchCacheKey) -> Option<Vec<PassageHit>> {
        let position = self
            .entries
            .iter()
            .position(|(cached_key, _)| cached_key == key)?;
        let (cached_key, hits) = self
            .entries
            .remove(position)
            .expect("position came from the same queue");
        let cloned = hits.clone();
        self.entries.push_back((cached_key, hits));
        Some(cloned)
    }

    fn put(&mut self, key: PassageSearchCacheKey, hits: Vec<PassageHit>) {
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
        self.entries.push_back((key, hits));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct IndexedPassageWindow {
    byte_start: usize,
    byte_end: usize,
    tf: BTreeMap<String, u32>,
    len: usize,
}

/// 一篇文档在固定窗口参数下的分词结果；是可由正文重算的派生缓存，不是知识事实来源。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PassageDocIndex {
    passage_chars: usize,
    overlap_chars: usize,
    windows: Vec<IndexedPassageWindow>,
    total_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PersistedPassageDocIndex {
    format: String,
    version: u32,
    doc_id: String,
    text_sha256: String,
    index_sha256: String,
    index: PassageDocIndex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PersistedPassageIndexManifest {
    format: String,
    version: u32,
    passage_chars: usize,
    overlap_chars: usize,
}

impl PassageDocIndex {
    fn build(doc: &KnowledgeDoc, passage_chars: usize, overlap_chars: usize) -> Self {
        let mut windows = Vec::new();
        let mut total_len = 0usize;
        for (byte_start, byte_end) in passage_ranges(&doc.text, passage_chars, overlap_chars) {
            let tokens = text::tokenize(&doc.text[byte_start..byte_end]);
            let len = tokens.len();
            total_len += len;
            windows.push(IndexedPassageWindow {
                byte_start,
                byte_end,
                tf: text::token_frequencies(&tokens).into_iter().collect(),
                len,
            });
        }
        Self {
            passage_chars,
            overlap_chars,
            windows,
            total_len,
        }
    }

    fn matches(&self, passage_chars: usize, overlap_chars: usize) -> bool {
        self.passage_chars == passage_chars && self.overlap_chars == overlap_chars
    }

    /// 不做分词，只用正文的窗口边界与词频求和校验反序列化得到的索引，避免损坏缓存参与评分。
    fn is_consistent_with(
        &self,
        doc: &KnowledgeDoc,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> bool {
        if !self.matches(passage_chars, overlap_chars) {
            return false;
        }
        let ranges = passage_ranges(&doc.text, passage_chars, overlap_chars);
        if self.windows.len() != ranges.len() {
            return false;
        }
        let mut total_len = 0usize;
        for (window, (expected_start, expected_end)) in self.windows.iter().zip(ranges) {
            if window.byte_start != expected_start || window.byte_end != expected_end {
                return false;
            }
            let mut window_len = 0usize;
            for (token, frequency) in &window.tf {
                if token.is_empty() || *frequency == 0 {
                    return false;
                }
                let Some(next_len) = window_len.checked_add(*frequency as usize) else {
                    return false;
                };
                window_len = next_len;
            }
            if window_len != window.len {
                return false;
            }
            let Some(next_total) = total_len.checked_add(window_len) else {
                return false;
            };
            total_len = next_total;
        }
        self.total_len == total_len
    }
}

/// 知识存储 + 检索引擎。
pub struct KnowledgeStore {
    dir: PathBuf,
    top_k: usize,
    conflict_threshold: f64,
    hybrid_vector_weight: f64,
    max_docs_per_namespace: Option<usize>,
    max_record_bytes: Option<usize>,
    record_budget: Option<Arc<RecordBudget>>,
    docs: BTreeMap<String, KnowledgeDoc>,
    index: HashMap<String, DocIndex>,
    /// 全语料文档频率（每个 token 出现在多少文档的索引里），随索引增量维护。
    document_frequency: HashMap<String, usize>,
    /// 全语料索引长度之和，随索引增量维护，用于 O(1) 读取 avgdl。
    total_index_len: usize,
    /// 倒排候选表：token → 含该 token 的 doc_id 集合，随索引增量维护。
    /// 只用于缩小 BM25 / 哈希向量检索的候选；评分仍读取每篇文档的 `DocIndex`。
    postings: HashMap<String, BTreeSet<String>>,
    /// 外部向量按维度倒排：dimension → [(slot, value)]，只保存非零值并由 `DocIndex` 增量维护。
    /// slot 指向 `external_vector_doc_ids`，避免为每个非零维度重复分配 doc_id 字符串。
    external_vector_postings: HashMap<usize, Vec<(u32, f32)>>,
    external_vector_slots: HashMap<String, u32>,
    external_vector_doc_ids: Vec<Option<String>>,
    external_vector_free_slots: Vec<u32>,
    /// `(namespace, category, 规范化正文)` → doc_id 集合，随 docs / index 同步维护。
    /// 让 remember / 分类迁移的“同文条目”检查从全量扫描变为按 key 查询；集合保留重复项以容忍旧数据。
    canonical_docs: HashMap<CanonicalKey, BTreeSet<String>>,
    /// 已存在但不能当作正常文档加载的文件（JSON 损坏、doc_id / 文件名不匹配、重复 ID）。
    /// 规范化后的路径身份集合；写入时命中这些路径必须拒绝覆盖，保护现场供取证。
    protected_paths: HashSet<String>,
    /// 有界 LRU 检索结果缓存；任何文档 / 索引变更都会清空，所有键含完整检索语义。
    search_cache: RefCell<SearchCache>,
    /// 与整篇检索独立的 passage 结果 LRU；同样随文档 / 索引变更清空，不持久化。
    passage_cache: RefCell<PassageSearchCache>,
    /// 按 doc_id 懒构建的窗口分词缓存；只有结果 LRU 容量 > 0 时填充，知识变更整体清空。
    passage_index: RefCell<HashMap<String, PassageDocIndex>>,
    /// 当前 Store 实例内的变更代次；供上层跨 Store 的关联结果缓存失效，不持久化。
    generation: u64,
}

impl KnowledgeStore {
    /// 返回在某逻辑时间点被已生效取代主张遮蔽的旧主张 ID。
    ///
    /// `as_of=None` 无目标时间：任何明确被后续主张取代的旧条目不进入默认当前视图；
    /// 指定时间时，只有 `valid_from <= as_of` 的取代声明生效。取代事实一旦发生，
    /// 即使新主张自己的 `valid_until` 已过，旧主张也不会重新出现。
    fn shadowed_claim_ids(&self, as_of: Option<i64>) -> HashSet<String> {
        let mut shadowed = HashSet::new();
        for doc in self.docs.values() {
            let (Some(superseded_id), Some(claim_key), Some(effective_from)) = (
                doc.supersedes.as_deref(),
                doc.claim_key.as_deref(),
                doc.valid_from,
            ) else {
                continue;
            };
            if as_of.is_some_and(|at| effective_from > at) {
                continue;
            }
            let Some(old) = self.docs.get(superseded_id) else {
                continue;
            };
            if old.namespace == doc.namespace
                && old.claim_key.as_deref().is_some_and(|old_key| {
                    text::canonical_text(old_key) == text::canonical_text(claim_key)
                })
            {
                shadowed.insert(old.doc_id.clone());
            }
        }
        shadowed
    }

    fn claim_visible_with_shadow(
        &self,
        doc: &KnowledgeDoc,
        as_of: Option<i64>,
        shadowed: &HashSet<String>,
    ) -> bool {
        if shadowed.contains(&doc.doc_id) {
            return false;
        }
        if let Some(at) = as_of {
            if doc.valid_from.is_some_and(|from| at < from) {
                return false;
            }
            if doc.valid_until.is_some_and(|until| at >= until) {
                return false;
            }
        }
        true
    }

    /// 判断一条知识在当前（`None`）或过去 / 将来某个逻辑时间是否可见。
    /// 仅供同 crate 的图关联 / 证据回忆复用，权限过滤仍由调用方负责。
    pub(crate) fn claim_visible_at(&self, doc_id: &str, as_of: Option<i64>) -> bool {
        let Some(doc) = self.docs.get(doc_id) else {
            return false;
        };
        let shadowed = self.shadowed_claim_ids(as_of);
        self.claim_visible_with_shadow(doc, as_of, &shadowed)
    }

    /// 返回一个命名空间 / 主张槽位的全部版本（含已软归档和已取代版本），按取代链从旧到新。
    /// 不按逻辑时钟过滤，也不改变任何文档；槽位不存在返回空列表。
    pub fn claim_timeline(
        &self,
        namespace: &str,
        claim_key: &str,
    ) -> Result<Vec<ClaimTimelineEntry>> {
        validate_namespace_name(namespace)?;
        let key = claim_key.trim();
        if key.is_empty() {
            return Err(MemoryError::InvalidInput(
                "claim_key 必须为非空字符串".into(),
            ));
        }
        let canonical = text::canonical_text(key);
        let docs: Vec<&KnowledgeDoc> = self
            .docs
            .values()
            .filter(|doc| {
                doc.namespace == namespace
                    && doc
                        .claim_key
                        .as_deref()
                        .is_some_and(|stored| text::canonical_text(stored) == canonical)
            })
            .collect();
        let Some(first) = docs.first() else {
            return Ok(Vec::new());
        };
        let _ = first;
        let by_id: HashMap<&str, &KnowledgeDoc> =
            docs.iter().map(|doc| (doc.doc_id.as_str(), *doc)).collect();
        let mut successor: HashMap<&str, &str> = HashMap::new();
        for doc in &docs {
            if let Some(previous) = doc.supersedes.as_deref() {
                if by_id.contains_key(previous) {
                    successor.insert(previous, doc.doc_id.as_str());
                }
            }
        }
        let mut ordered: Vec<&KnowledgeDoc> = Vec::with_capacity(docs.len());
        let mut visited: HashSet<&str> = HashSet::new();
        let mut tips: Vec<&KnowledgeDoc> = docs
            .iter()
            .copied()
            .filter(|doc| !successor.contains_key(doc.doc_id.as_str()))
            .collect();
        let timeline_sort = |left: &&KnowledgeDoc, right: &&KnowledgeDoc| {
            left.valid_from
                .unwrap_or(i64::MIN)
                .cmp(&right.valid_from.unwrap_or(i64::MIN))
                .then_with(|| left.doc_id.cmp(&right.doc_id))
        };
        tips.sort_by(timeline_sort);
        for tip in tips {
            let mut reverse_chain = Vec::new();
            let mut current = Some(tip);
            while let Some(doc) = current {
                if !visited.insert(doc.doc_id.as_str()) {
                    break;
                }
                reverse_chain.push(doc);
                current = doc
                    .supersedes
                    .as_deref()
                    .and_then(|previous| by_id.get(previous).copied());
            }
            ordered.extend(reverse_chain.into_iter().rev());
        }
        let mut leftovers: Vec<&KnowledgeDoc> = docs
            .iter()
            .copied()
            .filter(|doc| !visited.contains(doc.doc_id.as_str()))
            .collect();
        leftovers.sort_by(timeline_sort);
        ordered.extend(leftovers);
        Ok(ordered
            .into_iter()
            .map(|doc| ClaimTimelineEntry {
                doc_id: doc.doc_id.clone(),
                text: doc.text.clone(),
                category: doc.category.clone(),
                valid_from: doc.valid_from,
                valid_until: doc.valid_until,
                supersedes: doc.supersedes.clone(),
                superseded_by: successor
                    .get(doc.doc_id.as_str())
                    .map(|id| (*id).to_string()),
                status: doc.status,
                verified: doc.verified,
            })
            .collect())
    }

    /// 打开（或创建）`<workspace>/knowledge/` 并加载全部文档、重建内存索引。
    pub(crate) fn new(
        workspace: &Path,
        top_k: usize,
        conflict_threshold: f64,
        hybrid_vector_weight: f64,
        search_cache_entries: usize,
        max_docs_per_namespace: Option<usize>,
        max_record_bytes: Option<usize>,
    ) -> Result<Self> {
        if top_k == 0 {
            return Err(MemoryError::Config("rag_top_k 必须大于 0".into()));
        }
        if !(conflict_threshold.is_finite() && (0.0..=1.0).contains(&conflict_threshold)) {
            return Err(MemoryError::Config(
                "conflict_threshold 必须在 [0.0, 1.0] 范围内".into(),
            ));
        }
        if !(hybrid_vector_weight.is_finite() && (0.0..=1.0).contains(&hybrid_vector_weight)) {
            return Err(MemoryError::Config(
                "hybrid_vector_weight 必须在 [0.0, 1.0] 范围内".into(),
            ));
        }
        let dir = workspace.join("knowledge");
        fs::create_dir_all(&dir)?;
        let mut store = Self {
            dir,
            top_k,
            conflict_threshold,
            hybrid_vector_weight,
            max_docs_per_namespace,
            max_record_bytes,
            record_budget: None,
            docs: BTreeMap::new(),
            index: HashMap::new(),
            document_frequency: HashMap::new(),
            total_index_len: 0,
            postings: HashMap::new(),
            external_vector_postings: HashMap::new(),
            external_vector_slots: HashMap::new(),
            external_vector_doc_ids: Vec::new(),
            external_vector_free_slots: Vec::new(),
            canonical_docs: HashMap::new(),
            protected_paths: HashSet::new(),
            search_cache: RefCell::new(SearchCache::new(search_cache_entries)),
            passage_cache: RefCell::new(PassageSearchCache::new(search_cache_entries)),
            passage_index: RefCell::new(HashMap::new()),
            generation: 0,
        };
        store.load()?;
        Ok(store)
    }

    /// 知识目录。
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn doc_path(&self, doc_id: &str) -> PathBuf {
        self.dir
            .join(format!("{}.json", util::hashed_stem(doc_id, "doc")))
    }

    fn passage_index_dir(&self) -> PathBuf {
        self.dir.join(PASSAGE_INDEX_DIR)
    }

    fn passage_index_path(&self, doc_id: &str) -> PathBuf {
        self.passage_index_dir().join(format!(
            "{}.json",
            util::hashed_stem(doc_id, "passage-index")
        ))
    }

    fn passage_index_manifest_path(&self) -> PathBuf {
        self.passage_index_dir().join(PASSAGE_INDEX_MANIFEST_FILE)
    }

    /// 只有完整且参数合法的清单才激活“知识写入时自动维护单篇索引”；损坏清单只关闭自动维护。
    fn load_persisted_passage_params(&self) -> Option<(usize, usize)> {
        let path = self.passage_index_manifest_path();
        if !fs::symlink_metadata(&path).ok()?.file_type().is_file() {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let manifest = serde_json::from_slice::<PersistedPassageIndexManifest>(&bytes).ok()?;
        if manifest.format != PASSAGE_INDEX_MANIFEST_FORMAT
            || manifest.version != PASSAGE_INDEX_VERSION
            || validate_passage_window(manifest.passage_chars, manifest.overlap_chars).is_err()
        {
            return None;
        }
        Some((manifest.passage_chars, manifest.overlap_chars))
    }

    fn persist_passage_index_manifest(
        &self,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> Result<()> {
        let manifest = PersistedPassageIndexManifest {
            format: PASSAGE_INDEX_MANIFEST_FORMAT.to_string(),
            version: PASSAGE_INDEX_VERSION,
            passage_chars,
            overlap_chars,
        };
        util::write_json_atomic(&self.passage_index_manifest_path(), &manifest)
    }

    /// 读取一篇文档的磁盘窗口词频；任何格式、版本、正文指纹、参数、校验和或结构不符都当作未命中。
    fn load_persisted_passage_index(
        &self,
        doc: &KnowledgeDoc,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> Option<PassageDocIndex> {
        let path = self.passage_index_path(&doc.doc_id);
        if !fs::symlink_metadata(&path).ok()?.file_type().is_file() {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let persisted = serde_json::from_slice::<PersistedPassageDocIndex>(&bytes).ok()?;
        if persisted.format != PASSAGE_INDEX_FORMAT
            || persisted.version != PASSAGE_INDEX_VERSION
            || persisted.doc_id != doc.doc_id
            || persisted.text_sha256 != util::sha256_hex(doc.text.as_bytes())
            || !persisted
                .index
                .is_consistent_with(doc, passage_chars, overlap_chars)
        {
            return None;
        }
        let index_bytes = serde_json::to_vec(&persisted.index).ok()?;
        if util::sha256_hex(&index_bytes) != persisted.index_sha256 {
            return None;
        }
        Some(persisted.index)
    }

    /// 原子写一篇文档的窗口词频；格式版本或分词算法变化时必须提升 `PASSAGE_INDEX_VERSION`。
    fn persist_passage_index(&self, doc: &KnowledgeDoc, index: &PassageDocIndex) -> Result<()> {
        let index_bytes = serde_json::to_vec(index)?;
        let persisted = PersistedPassageDocIndex {
            format: PASSAGE_INDEX_FORMAT.to_string(),
            version: PASSAGE_INDEX_VERSION,
            doc_id: doc.doc_id.clone(),
            text_sha256: util::sha256_hex(doc.text.as_bytes()),
            index_sha256: util::sha256_hex(&index_bytes),
            index: index.clone(),
        };
        util::write_json_atomic(&self.passage_index_path(&doc.doc_id), &persisted)
    }

    fn remove_persisted_passage_index(&self, doc_id: &str) {
        // 派生缓存清理失败不影响知识文件这个唯一事实来源；陈旧文件会因正文指纹不符被忽略。
        let _ = fs::remove_file(self.passage_index_path(doc_id));
    }

    /// 已激活的持久索引随知识写入尽力更新单篇窗口词频；失败不回滚也不阻止知识事实写入。
    fn refresh_persisted_passage_index(&self, doc: &KnowledgeDoc) {
        let Some((passage_chars, overlap_chars)) = self.load_persisted_passage_params() else {
            return;
        };
        let index = PassageDocIndex::build(doc, passage_chars, overlap_chars);
        let _ = self.persist_passage_index(doc, &index);
    }

    fn load(&mut self) -> Result<()> {
        let old_bytes = match &self.record_budget {
            Some(_) => Some(self.persisted_state_bytes()?),
            None => None,
        };
        let result = self.load_inner();
        if let (Some(budget), Some(old_bytes)) = (&self.record_budget, old_bytes) {
            let new_bytes = self.persisted_state_bytes()?;
            budget.commit_replace(old_bytes, new_bytes);
        }
        result
    }

    fn load_inner(&mut self) -> Result<()> {
        self.docs.clear();
        self.clear_index();
        self.protected_paths.clear();
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| util::has_json_extension(path))
            .collect();
        paths.sort();
        for path in paths {
            let bytes = fs::read(&path)?;
            // 单篇损坏不影响其它知识；doctor() 会报告具体的坏文件
            let Ok(doc) = serde_json::from_slice::<KnowledgeDoc>(&bytes) else {
                self.protected_paths.insert(util::path_identity(&path));
                continue;
            };
            if doc.doc_id.is_empty()
                || self.doc_path(&doc.doc_id) != path
                || self.docs.contains_key(&doc.doc_id)
            {
                // 文件名与内嵌 doc_id 不匹配或重复时，不能把它当作可安全覆盖的正常文档。
                self.protected_paths.insert(util::path_identity(&path));
                continue;
            }
            let index = build_index(&doc);
            let doc_id = doc.doc_id.clone();
            let canonical_key = canonical_key_for(&doc);
            self.add_index_stats(&doc_id, &index);
            self.index.insert(doc_id.clone(), index);
            self.docs.insert(doc_id.clone(), doc);
            self.canonical_docs
                .entry(canonical_key)
                .or_default()
                .insert(doc_id);
        }
        Ok(())
    }

    /// 当前已加载知识按实际持久化 JSON 格式序列化后的字节总数。
    pub(crate) fn persisted_state_bytes(&self) -> Result<u64> {
        let mut total = 0u64;
        for doc in self.docs.values() {
            total = total.checked_add(persisted_json_len(doc)?).ok_or_else(|| {
                MemoryError::QuotaExceeded("知识 / Episode 合计字节数溢出".into())
            })?;
        }
        Ok(total)
    }

    pub(crate) fn set_record_budget(&mut self, budget: Option<Arc<RecordBudget>>) {
        self.record_budget = budget;
    }

    pub(crate) fn set_quota_limits(
        &mut self,
        max_docs_per_namespace: Option<usize>,
        max_record_bytes: Option<usize>,
    ) {
        self.max_docs_per_namespace = max_docs_per_namespace;
        self.max_record_bytes = max_record_bytes;
    }

    pub(crate) fn reset_record_budget(&self) {
        if let Some(budget) = &self.record_budget {
            budget.reset();
        }
    }

    fn upsert_doc(&mut self, doc: KnowledgeDoc) -> Result<()> {
        let new_bytes = if self.max_record_bytes.is_some() || self.record_budget.is_some() {
            Some(persisted_json_len(&doc)?)
        } else {
            None
        };
        if let (Some(limit), Some(bytes)) = (self.max_record_bytes, new_bytes) {
            if bytes > limit as u64 {
                return Err(MemoryError::QuotaExceeded(format!(
                    "知识文档 `{}` 的持久化 JSON 为 {bytes} 字节，超过 max_record_bytes={limit}",
                    doc.doc_id
                )));
            }
        }
        let budget_change = if let Some(budget) = self.record_budget.clone() {
            let new_bytes = new_bytes.expect("有聚合预算时一定计算了新字节数");
            let old_bytes = self
                .docs
                .get(&doc.doc_id)
                .map(persisted_json_len)
                .transpose()?
                .unwrap_or(0);
            budget.check_replace(old_bytes, new_bytes)?;
            Some((budget, old_bytes, new_bytes))
        } else {
            None
        };
        if !self.docs.contains_key(&doc.doc_id) {
            if let Some(limit) = self.max_docs_per_namespace {
                let count = self
                    .docs
                    .values()
                    .filter(|existing| existing.namespace == doc.namespace)
                    .count();
                if count >= limit {
                    return Err(MemoryError::QuotaExceeded(format!(
                        "命名空间 `{}` 的知识文档数已达 max_knowledge_docs_per_namespace={limit}，拒绝新建 `{}`",
                        doc.namespace, doc.doc_id
                    )));
                }
            }
        }
        let path = self.doc_path(&doc.doc_id);
        let identity = util::path_identity(&path);
        let occupied_by_other = self
            .docs
            .keys()
            .any(|id| id != &doc.doc_id && util::path_identity(&self.doc_path(id)) == identity);
        let occupied_on_disk =
            !self.docs.contains_key(&doc.doc_id) && util::path_entry_exists(&path)?;
        if self.protected_paths.contains(&identity) || occupied_by_other || occupied_on_disk {
            return Err(MemoryError::Corrupt(format!(
                "知识文件 {} 已被其它文档占用或无法作为正常文档加载（JSON 损坏、doc_id / 文件名不匹配或重复、文件名哈希碰撞）；拒绝覆盖，请先体检并备份后手动修复或清理",
                path.display()
            )));
        }
        let old_canonical = self.docs.get(&doc.doc_id).map(canonical_key_for);
        let persisted_index_replaced = self
            .docs
            .get(&doc.doc_id)
            .is_none_or(|old| old.text != doc.text);
        util::write_json_atomic(&path, &doc)?;
        if persisted_index_replaced {
            self.remove_persisted_passage_index(&doc.doc_id);
            self.refresh_persisted_passage_index(&doc);
        }
        let index = build_index(&doc);
        if let Some(old) = self.index.remove(&doc.doc_id) {
            self.remove_index_stats(&doc.doc_id, &old);
        }
        self.add_index_stats(&doc.doc_id, &index);
        self.index.insert(doc.doc_id.clone(), index);
        let doc_id = doc.doc_id.clone();
        let new_canonical = canonical_key_for(&doc);
        self.docs.insert(doc.doc_id.clone(), doc);
        if let Some(key) = old_canonical {
            self.remove_canonical_key(&key, &doc_id);
        }
        self.canonical_docs
            .entry(new_canonical)
            .or_default()
            .insert(doc_id);
        if let Some((budget, old_bytes, new_bytes)) = budget_change {
            budget.commit_replace(old_bytes, new_bytes);
        }
        self.invalidate_search_cache();
        Ok(())
    }

    fn validate_request(&self, req: &RememberRequest) -> Result<()> {
        if req.text.trim().is_empty() {
            return Err(MemoryError::InvalidInput("text 不能为空".into()));
        }
        if req.category.trim().is_empty() {
            return Err(MemoryError::InvalidInput(
                "category 必须为非空字符串".into(),
            ));
        }
        validate_namespace_name(&req.namespace)?;
        validate_importance(req.importance)?;
        if let Some(ttl) = req.ttl {
            validate_ttl(ttl)?;
        }
        if let Some(id) = &req.doc_id {
            if id.trim().is_empty() {
                return Err(MemoryError::InvalidInput("doc_id 必须为非空字符串".into()));
            }
        }
        if let Some(confidence) = req.confidence {
            if !(confidence.is_finite() && (0.0..=1.0).contains(&confidence)) {
                return Err(MemoryError::InvalidInput(
                    "confidence 必须在 [0.0, 1.0] 范围内".into(),
                ));
            }
        }
        if let Some(vector) = &req.vector {
            validate_vector(vector, "vector")?;
        }
        self.validate_claim_request(req)?;
        Ok(())
    }

    fn validate_claim_request(&self, req: &RememberRequest) -> Result<()> {
        let has_metadata =
            req.valid_from.is_some() || req.valid_until.is_some() || req.supersedes.is_some();
        let Some(raw_key) = req.claim_key.as_deref() else {
            if has_metadata {
                return Err(MemoryError::InvalidInput(
                    "valid_from / valid_until / supersedes 需要 claim_key".into(),
                ));
            }
            return Ok(());
        };
        let key = raw_key.trim();
        if key.is_empty() {
            return Err(MemoryError::InvalidInput(
                "claim_key 必须为非空字符串".into(),
            ));
        }
        if let (Some(from), Some(until)) = (req.valid_from, req.valid_until) {
            if from >= until {
                return Err(MemoryError::InvalidInput(
                    "valid_from 必须小于 valid_until（区间为左闭右开）".into(),
                ));
            }
        }
        let existing_doc_id = req
            .doc_id
            .as_deref()
            .filter(|id| self.docs.contains_key(*id));
        let Some(target_raw) = req.supersedes.as_deref() else {
            if existing_doc_id.is_none()
                && self.docs.values().any(|doc| {
                    doc.namespace == req.namespace
                        && doc.claim_key.as_deref().is_some_and(|existing_key| {
                            text::canonical_text(existing_key) == text::canonical_text(key)
                        })
                })
            {
                return Err(MemoryError::InvalidInput(format!(
                    "主张槽位 `{key}` 已有断言；新断言必须用 supersedes 明确指向当前链尾"
                )));
            }
            return Ok(());
        };
        if existing_doc_id.is_some() {
            return Err(MemoryError::InvalidInput(
                "supersedes 只能用于新建独立主张文档，不能同时覆盖已有 doc_id".into(),
            ));
        }
        let Some(effective_from) = req.valid_from else {
            return Err(MemoryError::InvalidInput(
                "supersedes 断言必须提供 valid_from 作为取代生效的逻辑时间".into(),
            ));
        };
        let target_id = target_raw.trim();
        if target_id.is_empty() {
            return Err(MemoryError::InvalidInput(
                "supersedes 必须为非空 doc_id".into(),
            ));
        }
        let target = self.docs.get(target_id).ok_or_else(|| {
            MemoryError::InvalidInput(format!("supersedes 目标 `{target_id}` 不存在"))
        })?;
        if target.namespace != req.namespace {
            return Err(MemoryError::InvalidInput(
                "supersedes 目标必须与本断言位于同一命名空间".into(),
            ));
        }
        if target
            .claim_key
            .as_deref()
            .is_none_or(|old_key| text::canonical_text(old_key) != text::canonical_text(key))
        {
            return Err(MemoryError::InvalidInput(
                "supersedes 目标必须拥有相同 claim_key".into(),
            ));
        }
        if target
            .valid_from
            .is_some_and(|old_from| effective_from < old_from)
        {
            return Err(MemoryError::InvalidInput(
                "取代生效时间不能早于被取代主张的 valid_from".into(),
            ));
        }
        if self
            .docs
            .values()
            .any(|doc| doc.supersedes.as_deref().map(str::trim) == Some(target_id))
        {
            return Err(MemoryError::InvalidInput(format!(
                "主张 `{target_id}` 已被取代，必须指向当前链尾"
            )));
        }
        Ok(())
    }

    /// 写入一条知识（带冲突闸门）。
    ///
    /// 规则：
    /// 1. 显式 `doc_id` 指向已有条目且文本不同：未 `confirm` 返回 `needs_confirmation`
    ///    （`existing_doc_id`）；`confirm = true` 覆盖该条目，`revision + 1` 并记录旧正文；
    /// 2. `doc_id` 是新的、但同分类存在 Jaccard 相似度 ≥ `conflict_threshold` 的条目：
    ///    - 文本规范化后完全相同 → `unchanged`；
    ///    - 未 `confirm` → 返回 `needs_confirmation`（`similar_text`）；
    ///    - `confirm = true`：没有显式新 `doc_id` 时，把高度相似的已有条目视为更新目标覆盖之；
    ///      若显式指定了一个新的 `doc_id`，则按调用方意图新建一条独立文档；
    /// 3. 无冲突 → 新建。
    pub fn remember(&mut self, req: RememberRequest) -> Result<RememberResult> {
        self.validate_request(&req)?;
        let now = util::now_timestamp();
        let text = req.text.trim().to_string();
        let category = req.category.trim().to_string();
        let source = normalize_source(&req.source);
        let canonical = text::canonical_text(&text);

        // 1) 显式 doc_id 已存在
        if let Some(id) = req.doc_id.as_deref() {
            if let Some(existing) = self.docs.get(id).cloned() {
                if existing.namespace != req.namespace {
                    // doc_id 在整个 workspace 内唯一；不向调用方泄露另一命名空间的条目内容。
                    return Err(MemoryError::InvalidInput(format!(
                        "doc_id {id} 已被其它命名空间占用，不能跨命名空间复用"
                    )));
                }
                if text::canonical_text(&existing.text) == canonical {
                    return Ok(RememberResult {
                        status: RememberStatus::Unchanged,
                        doc: Some(existing),
                        similarity: Some(1.0),
                        conflict_reason: None,
                        structured_conflicts: Vec::new(),
                    });
                }
                let similarity =
                    text::jaccard(&text::token_set(&existing.text), &text::token_set(&text));
                let structured_conflicts = detect_structured_conflicts(&existing.text, &text);
                if !req.confirm {
                    return Ok(RememberResult {
                        status: RememberStatus::NeedsConfirmation,
                        doc: Some(existing),
                        similarity: Some(round4(similarity)),
                        conflict_reason: Some(ConflictReason::ExistingDocId),
                        structured_conflicts,
                    });
                }
                let updated = updated_doc(
                    &existing,
                    &req,
                    &text,
                    &category,
                    &source,
                    &now,
                    "overwrite_confirmed",
                );
                if let Some(vector) = req.vector.as_deref() {
                    self.validate_vector_dimension_except(vector, Some(&existing.doc_id))?;
                }
                self.upsert_doc(updated.clone())?;
                return Ok(RememberResult {
                    status: RememberStatus::Updated,
                    doc: Some(updated),
                    similarity: Some(round4(similarity)),
                    conflict_reason: Some(ConflictReason::ExistingDocId),
                    structured_conflicts,
                });
            }
        }

        // 同分类的规范化完全相同条目与阈值无关：即使 conflict_threshold=0
        // 关闭了“相似文本”拦截，重复写入同一句事实仍应幂等。
        if let Some(existing) =
            self.find_canonical_duplicate(&req.namespace, &category, &canonical, None)
        {
            return Ok(RememberResult {
                status: RememberStatus::Unchanged,
                doc: Some(existing.clone()),
                similarity: Some(1.0),
                conflict_reason: None,
                structured_conflicts: Vec::new(),
            });
        }

        // 2) 同分类相似文本检测
        // 显式 supersedes 本身就是对“这条新主张取代链尾”的确认，不再要求宿主
        // 对同槽位的旧正文额外 --confirm；其它独立知识仍走原相似冲突闸门。
        if self.conflict_threshold > 0.0 && req.supersedes.is_none() {
            let new_set = text::token_set(&text);
            if let Some((existing, similarity)) =
                self.best_similar_doc(&req.namespace, &category, &new_set, None)
            {
                let existing = existing.clone();
                let structured_conflicts = detect_structured_conflicts(&existing.text, &text);
                if !req.confirm {
                    return Ok(RememberResult {
                        status: RememberStatus::NeedsConfirmation,
                        doc: Some(existing),
                        similarity: Some(round4(similarity)),
                        conflict_reason: Some(ConflictReason::SimilarText),
                        structured_conflicts,
                    });
                }
                // 显式给了新的 doc_id：按调用方意图新建独立条目
                if req.doc_id.is_none() {
                    let updated = updated_doc(
                        &existing,
                        &req,
                        &text,
                        &category,
                        &source,
                        &now,
                        "similar_text_confirmed",
                    );
                    if let Some(vector) = req.vector.as_deref() {
                        self.validate_vector_dimension_except(vector, Some(&existing.doc_id))?;
                    }
                    self.upsert_doc(updated.clone())?;
                    return Ok(RememberResult {
                        status: RememberStatus::Updated,
                        doc: Some(updated),
                        similarity: Some(round4(similarity)),
                        conflict_reason: Some(ConflictReason::SimilarText),
                        structured_conflicts,
                    });
                }
            }
        }

        // 3) 新建
        if let Some(vector) = req.vector.as_deref() {
            self.validate_vector_dimension(vector)?;
        }
        let doc_id = match &req.doc_id {
            Some(id) => id.clone(),
            None => self.generate_doc_id(&req.namespace, &category, &text),
        };
        let doc = KnowledgeDoc {
            doc_id,
            namespace: req.namespace.clone(),
            text,
            category,
            source,
            provenance: req.provenance,
            verified: req.verified,
            confidence: req.confidence,
            tags: clean_tags(req.tags.clone()),
            concepts: clean_tags(req.concepts.clone()),
            evidence: req.evidence.clone(),
            revision: 1,
            created_at: now.clone(),
            updated_at: now,
            changes: Vec::new(),
            vector: req.vector.clone(),
            importance: req.importance,
            pinned: req.pinned,
            status: LifecycleStatus::Active,
            reinforcement_count: 0,
            last_reinforced_at: req.last_reinforced_at,
            ttl: req.ttl,
            claim_key: req.claim_key.as_deref().map(str::trim).map(str::to_string),
            valid_from: req.valid_from,
            valid_until: req.valid_until,
            supersedes: req.supersedes.as_deref().map(str::trim).map(str::to_string),
        };
        self.upsert_doc(doc.clone())?;
        Ok(RememberResult {
            status: RememberStatus::Created,
            doc: Some(doc),
            similarity: None,
            conflict_reason: None,
            structured_conflicts: Vec::new(),
        })
    }

    fn generate_doc_id(&self, namespace: &str, category: &str, text: &str) -> String {
        // 默认命名空间沿用 0.1.0 的派生方式，旧条目的自动 ID 不变；
        // 其它命名空间把命名空间混入种子，避免同一句话在不同地址空间里撞 ID。
        let canonical = text::canonical_text(text);
        let seed = if namespace == DEFAULT_NAMESPACE {
            format!("{category}\n{canonical}")
        } else {
            format!("{namespace}\n{category}\n{canonical}")
        };
        let digest = util::sha256_hex(seed);
        let base = format!("k_{}", &digest[..12]);
        let mut candidate = base.clone();
        let mut counter = 1u32;
        while self.docs.contains_key(&candidate) {
            counter += 1;
            candidate = format!("{base}_{counter}");
        }
        candidate
    }

    /// 一个知识库只使用一个外部向量空间：新写入向量的维度必须与已有外部向量一致。
    fn validate_vector_dimension(&self, vector: &[f32]) -> Result<()> {
        self.validate_vector_dimension_except(vector, None)
    }

    fn validate_vector_dimension_except(
        &self,
        vector: &[f32],
        except_doc_id: Option<&str>,
    ) -> Result<()> {
        for doc in self.docs.values() {
            if except_doc_id == Some(doc.doc_id.as_str()) {
                continue;
            }
            if let Some(existing) = &doc.vector {
                if existing.len() != vector.len() {
                    return Err(MemoryError::InvalidInput(format!(
                        "vector 维度 {} 与 workspace 已有外部向量不一致；同一 workspace 只能使用一个向量空间",
                        vector.len()
                    )));
                }
            }
        }
        Ok(())
    }

    /// 确认一条知识：`verified = true`、`provenance = user`、`source = user-confirmed`。
    pub fn confirm(&mut self, doc_id: &str) -> Result<KnowledgeDoc> {
        let existing = self
            .docs
            .get(doc_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("知识条目不存在: {doc_id}")))?;
        if existing.verified && existing.provenance == Provenance::User {
            return Ok(existing);
        }
        let now = util::now_timestamp();
        let mut doc = existing;
        doc.verified = true;
        doc.provenance = Provenance::User;
        doc.source = "user-confirmed".to_string();
        doc.revision = doc.revision.saturating_add(1);
        doc.updated_at = now.clone();
        doc.changes.push(KnowledgeChange {
            at: now,
            reason: "verified".to_string(),
            previous_text: None,
        });
        self.upsert_doc(doc.clone())?;
        Ok(doc)
    }

    /// 更新一条已有知识的元数据，不改正文、`doc_id` 与创建时间。
    ///
    /// 这是 `remember` 返回 `unchanged` 时的显式更新入口。字段语义见 [`KnowledgeUpdate`]。
    /// 没有实际变化时原样返回且不增加 revision；有变化时原子落盘、追加
    /// `metadata_updated` 审计记录并重建索引。无效输入或磁盘写失败时内存状态不变。
    pub fn update_metadata(
        &mut self,
        doc_id: &str,
        update: KnowledgeUpdate,
    ) -> Result<KnowledgeDoc> {
        let existing = self
            .docs
            .get(doc_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("知识条目不存在: {doc_id}")))?;
        let mut doc = existing.clone();
        let mut changed = false;

        if let Some(category) = update.category {
            let category = category.trim();
            if category.is_empty() {
                return Err(MemoryError::InvalidInput(
                    "category 必须为非空字符串".into(),
                ));
            }
            if category != existing.category {
                let canonical = text::canonical_text(&existing.text);
                if let Some(other) = self.find_canonical_duplicate(
                    &existing.namespace,
                    category,
                    &canonical,
                    Some(&existing.doc_id),
                ) {
                    return Err(MemoryError::InvalidInput(format!(
                        "分类 {category} 已有同文条目 {}，不能把 {} 移入该分类",
                        other.doc_id, existing.doc_id
                    )));
                }
                if self.conflict_threshold > 0.0 {
                    // 只改分类也可能绕过相似冲突闸门：移入目标分类前在该命名空间内再做一次
                    // 同文相似度检查（完全同文已被上面的检查拒绝）。
                    let tokens = text::token_set(&existing.text);
                    let similar = self.best_similar_doc(
                        &existing.namespace,
                        category,
                        &tokens,
                        Some(&existing.doc_id),
                    );
                    if let Some((other, similarity)) = similar {
                        return Err(MemoryError::InvalidInput(format!(
                            "目标分类 {category} 已有相似知识 {other_id}（Jaccard {similarity:.3} ≥ 阈值 {threshold:.3}）；元数据移动不能绕过相似冲突确认，请先显式合并或删除另一条",
                            other_id = other.doc_id.as_str(),
                            threshold = self.conflict_threshold
                        )));
                    }
                }
                doc.category = category.to_string();
                changed = true;
            }
        }
        if let Some(source) = update.source {
            let source = normalize_source(&source);
            if source != doc.source {
                doc.source = source;
                changed = true;
            }
        }
        if let Some(provenance) = update.provenance {
            if provenance != doc.provenance {
                doc.provenance = provenance;
                changed = true;
            }
        }
        if let Some(verified) = update.verified {
            if verified != doc.verified {
                doc.verified = verified;
                changed = true;
            }
        }
        if let Some(confidence) = update.confidence {
            if let Some(value) = confidence {
                if !(value.is_finite() && (0.0..=1.0).contains(&value)) {
                    return Err(MemoryError::InvalidInput(
                        "confidence 必须在 [0.0, 1.0] 范围内".into(),
                    ));
                }
            }
            if confidence != doc.confidence {
                doc.confidence = confidence;
                changed = true;
            }
        }
        if let Some(tags) = update.tags {
            let tags = clean_tags(tags);
            if tags != doc.tags {
                doc.tags = tags;
                changed = true;
            }
        }
        if let Some(concepts) = update.concepts {
            let concepts = clean_tags(concepts);
            if concepts != doc.concepts {
                doc.concepts = concepts;
                changed = true;
            }
        }
        if let Some(evidence) = update.evidence {
            if evidence != doc.evidence {
                doc.evidence = evidence;
                changed = true;
            }
        }
        if let Some(vector) = update.vector {
            if let Some(vector) = &vector {
                validate_vector(vector, "vector")?;
                self.validate_vector_dimension_except(vector, Some(doc_id))?;
            }
            if vector != doc.vector {
                doc.vector = vector;
                changed = true;
            }
        }
        if let Some(importance) = update.importance {
            validate_importance(importance)?;
            if importance != doc.importance {
                doc.importance = importance;
                changed = true;
            }
        }
        if let Some(pinned) = update.pinned {
            if pinned != doc.pinned {
                doc.pinned = pinned;
                changed = true;
            }
        }
        if let Some(status) = update.status {
            if status != doc.status {
                doc.status = status;
                changed = true;
            }
        }
        if let Some(ttl) = update.ttl {
            if let Some(value) = ttl {
                validate_ttl(value)?;
            }
            if ttl != doc.ttl {
                doc.ttl = ttl;
                changed = true;
            }
        }
        if update.clear_supersedes && doc.supersedes.take().is_some() {
            changed = true;
        }

        if !changed {
            return Ok(existing);
        }
        let now = util::now_timestamp();
        doc.revision = existing.revision.saturating_add(1);
        doc.updated_at = now.clone();
        doc.changes.push(KnowledgeChange {
            at: now,
            reason: "metadata_updated".to_string(),
            previous_text: None,
        });
        self.upsert_doc(doc.clone())?;
        Ok(doc)
    }

    /// 把仍有失效 Episode 证据的 Active 知识软归档为派生记忆隔离状态。
    ///
    /// 只改生命周期状态并追加审计变更，不删除正文、证据、验证或置信度字段。
    pub(crate) fn quarantine_invalid_derived(&mut self, doc_id: &str) -> Result<KnowledgeDoc> {
        let existing = self
            .docs
            .get(doc_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("知识条目不存在: {doc_id}")))?;
        if existing.status != LifecycleStatus::Active {
            return Ok(existing);
        }
        let wall_now = util::now_timestamp();
        let mut doc = existing;
        doc.status = LifecycleStatus::Archived;
        doc.revision = doc.revision.saturating_add(1);
        doc.updated_at = wall_now.clone();
        doc.changes.push(KnowledgeChange {
            at: wall_now,
            reason: "derived_evidence_invalidated".to_string(),
            previous_text: None,
        });
        self.upsert_doc(doc.clone())?;
        Ok(doc)
    }

    /// 再次使用 / 接触一条知识：重要度 +1（最高 5）、强化次数 +1、刷新逻辑时钟锚点；
    /// 已软归档的条目会重新激活。`now` 不能早于原有锚点（逻辑时钟不能倒退）。
    ///
    /// 每次强化都刷新 `last_reinforced_at`，因此也重置衰减周期与显式 TTL 的起算点（续期）。
    pub fn reinforce(&mut self, doc_id: &str, now: i64) -> Result<KnowledgeDoc> {
        let existing = self
            .docs
            .get(doc_id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("知识条目不存在: {doc_id}")))?;
        if let Some(anchor) = existing.last_reinforced_at {
            if now < anchor {
                return Err(MemoryError::InvalidInput(format!(
                    "强化时间 {now} 不能早于知识 {doc_id} 的锚点 {anchor}"
                )));
            }
        }
        let wall_now = util::now_timestamp();
        let mut doc = existing;
        doc.importance = doc.importance.saturating_add(1).min(MAX_MEMORY_IMPORTANCE);
        doc.reinforcement_count = doc.reinforcement_count.saturating_add(1);
        doc.last_reinforced_at = Some(now);
        doc.status = LifecycleStatus::Active;
        doc.revision = doc.revision.saturating_add(1);
        doc.updated_at = wall_now.clone();
        doc.changes.push(KnowledgeChange {
            at: wall_now,
            reason: "reinforced".to_string(),
            previous_text: None,
        });
        self.upsert_doc(doc.clone())?;
        Ok(doc)
    }

    /// 按显式逻辑时钟与策略预览 / 应用一次生命周期清理。
    ///
    /// `apply == false` 只计算报告、不改任何状态；`apply == true` 对每个候选单独原子写盘：
    /// 只改 `status = Archived`、`revision + 1`、`updated_at` 与 `changes`（原因
    /// `lifecycle_decayed` / `lifecycle_expired`），正文、向量与原始 `importance` 都保留，
    /// 不删除文件。`pinned` 的 Active 条目跳过；已经是 Archived 的不重复处理。
    ///
    /// 候选按 `doc_id` 升序（BTreeMap 迭代顺序），结果可复现。写盘失败会立刻返回错误：
    /// 此前已归档的条目保持已归档，重试时只处理剩余候选，因此重试是幂等的。
    pub fn sweep_lifecycle(
        &mut self,
        now: i64,
        policy: &LifecyclePolicy,
        apply: bool,
    ) -> Result<LifecycleReport> {
        policy.validate()?;
        let mut targets: Vec<(KnowledgeDoc, LifecycleArchivedItem)> = Vec::new();
        let mut skipped_pinned = 0usize;
        let mut active_before = 0usize;
        let mut archived_before = 0usize;
        for doc in self.docs.values() {
            match doc.status {
                LifecycleStatus::Archived => {
                    archived_before += 1;
                    continue;
                }
                LifecycleStatus::Active => active_before += 1,
            }
            if doc.pinned {
                skipped_pinned += 1;
                continue;
            }
            let steps = decay_steps(doc.last_reinforced_at, now, policy.stale_after);
            let effective = decayed_importance(doc.importance, steps);
            let reason =
                if policy.archive_expired && ttl_expired(doc.ttl, doc.last_reinforced_at, now) {
                    LifecycleArchiveReason::TtlExpired
                } else if policy.archive_at_or_below > 0
                    && steps > 0
                    && effective <= policy.archive_at_or_below
                {
                    LifecycleArchiveReason::Decayed
                } else {
                    continue;
                };
            targets.push((
                doc.clone(),
                LifecycleArchivedItem {
                    doc_id: doc.doc_id.clone(),
                    namespace: doc.namespace.clone(),
                    reason,
                    effective_importance: effective,
                    decay_steps: steps,
                },
            ));
        }
        let candidate_count = targets.len();
        if !apply {
            return Ok(LifecycleReport {
                now,
                applied: false,
                archived: targets.into_iter().map(|(_, item)| item).collect(),
                skipped_pinned,
                active: active_before.saturating_sub(candidate_count),
                archived_total: archived_before + candidate_count,
            });
        }
        let wall_now = util::now_timestamp();
        let mut archived = Vec::with_capacity(candidate_count);
        for (mut doc, item) in targets {
            doc.status = LifecycleStatus::Archived;
            doc.revision = doc.revision.saturating_add(1);
            doc.updated_at = wall_now.clone();
            doc.changes.push(KnowledgeChange {
                at: wall_now.clone(),
                reason: match item.reason {
                    LifecycleArchiveReason::TtlExpired => "lifecycle_expired",
                    LifecycleArchiveReason::Decayed => "lifecycle_decayed",
                }
                .to_string(),
                previous_text: None,
            });
            self.upsert_doc(doc)?;
            archived.push(item);
        }
        let active = self
            .docs
            .values()
            .filter(|doc| doc.status == LifecycleStatus::Active)
            .count();
        let archived_total = self.docs.len().saturating_sub(active);
        Ok(LifecycleReport {
            now,
            applied: true,
            archived,
            skipped_pinned,
            active,
            archived_total,
        })
    }

    /// 删除一条知识；返回是否确实删除了。
    pub fn remove(&mut self, doc_id: &str) -> Result<bool> {
        if !self.docs.contains_key(doc_id) {
            return Ok(false);
        }
        let old_bytes = if self.record_budget.is_some() {
            self.docs
                .get(doc_id)
                .map(persisted_json_len)
                .transpose()?
                .unwrap_or(0)
        } else {
            0
        };
        let path = self.doc_path(doc_id);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        self.remove_persisted_passage_index(doc_id);
        let old_canonical = self.docs.get(doc_id).map(canonical_key_for);
        self.docs.remove(doc_id);
        if let Some(key) = old_canonical {
            self.remove_canonical_key(&key, doc_id);
        }
        if let Some(index) = self.index.remove(doc_id) {
            self.remove_index_stats(doc_id, &index);
        }
        if let Some(budget) = &self.record_budget {
            budget.release(old_bytes);
        }
        self.invalidate_search_cache();
        Ok(true)
    }

    /// 按 ID 获取一条知识。
    pub fn get(&self, doc_id: &str) -> Option<&KnowledgeDoc> {
        self.docs.get(doc_id)
    }

    /// 列出全部知识（可按分类过滤），按 `doc_id` 排序。
    pub fn list(&self, category: Option<&str>) -> Vec<KnowledgeDoc> {
        self.docs
            .values()
            .filter(|doc| category.is_none_or(|wanted| doc.category == wanted))
            .cloned()
            .collect()
    }

    /// 各分类的文档数量。
    pub fn category_stats(&self) -> BTreeMap<String, usize> {
        let mut stats = BTreeMap::new();
        for doc in self.docs.values() {
            *stats.entry(doc.category.clone()).or_insert(0) += 1;
        }
        stats
    }

    /// 各命名空间的文档数量（含软归档文档）。
    pub(crate) fn namespace_stats(&self) -> BTreeMap<String, usize> {
        let mut stats = BTreeMap::new();
        for doc in self.docs.values() {
            *stats.entry(doc.namespace.clone()).or_insert(0) += 1;
        }
        stats
    }

    /// 删除全部知识文件；返回删除的条目数。
    pub fn clear_all(&mut self) -> Result<usize> {
        let previous_bytes = match &self.record_budget {
            Some(_) => Some(self.persisted_state_bytes()?),
            None => None,
        };
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.docs.clear();
                self.clear_index();
                if let (Some(budget), Some(bytes)) = (&self.record_budget, previous_bytes) {
                    budget.release(bytes);
                }
                return Ok(0);
            }
            Err(err) => return Err(err.into()),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                paths.push(path);
            }
        }
        let mut removed = 0;
        for path in paths {
            match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    // 已删除一部分时从磁盘重建内存视图，避免“内存全空、磁盘还有文件”。
                    let _ = self.load();
                    return Err(err.into());
                }
            }
        }
        let _ = fs::remove_dir_all(self.passage_index_dir());
        self.docs.clear();
        self.clear_index();
        self.protected_paths.clear();
        if let (Some(budget), Some(bytes)) = (&self.record_budget, previous_bytes) {
            budget.release(bytes);
        }
        Ok(removed)
    }

    /// 仅在磁盘数据已由外部事务移走后重置内存；不触碰文件。
    pub(crate) fn reset_after_clear(&mut self) {
        self.docs.clear();
        self.clear_index();
        self.protected_paths.clear();
    }

    fn clear_index(&mut self) {
        self.index.clear();
        self.document_frequency.clear();
        self.total_index_len = 0;
        self.postings.clear();
        self.external_vector_postings.clear();
        self.external_vector_slots.clear();
        self.external_vector_doc_ids.clear();
        self.external_vector_free_slots.clear();
        self.canonical_docs.clear();
        self.invalidate_search_cache();
    }

    fn invalidate_search_cache(&mut self) {
        self.search_cache.get_mut().entries.clear();
        self.passage_cache.get_mut().entries.clear();
        self.passage_index.get_mut().clear();
        self.generation = self.generation.wrapping_add(1);
    }

    /// 当前实例的变更代次；重载 / 清空 / 批回滚重建实例会从新实例的 0 开始。
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    fn remove_canonical_key(&mut self, key: &CanonicalKey, doc_id: &str) {
        let empty = self.canonical_docs.get_mut(key).is_some_and(|ids| {
            ids.remove(doc_id);
            ids.is_empty()
        });
        if empty {
            self.canonical_docs.remove(key);
        }
    }

    fn find_canonical_duplicate(
        &self,
        namespace: &str,
        category: &str,
        canonical: &str,
        exclude_doc_id: Option<&str>,
    ) -> Option<&KnowledgeDoc> {
        let key = CanonicalKey {
            namespace: namespace.to_string(),
            category: category.to_string(),
            canonical: canonical.to_string(),
        };
        self.canonical_docs.get(&key)?.iter().find_map(|doc_id| {
            if Some(doc_id.as_str()) == exclude_doc_id {
                None
            } else {
                self.docs.get(doc_id)
            }
        })
    }

    /// 在阈值 > 0 时用 Jaccard 前缀过滤取候选（只是超集，仍按正文 `body_tokens` 计算 Jaccard），
    /// 再按 doc_id 顺序选出第一个达到阈值的最高相似文档；与逐篇扫描的候选结果和同分规则一致。
    ///
    /// 证明：设新集合 `A` 的大小为 `a`，`required = ceil(threshold * a)`。若候选 `B` 满足
    /// Jaccard(A, B) ≥ threshold，则 `|B| ≥ threshold * a`，交集至少为
    /// `threshold / (1 + threshold) * (a + |B|) ≥ threshold * a`，因此至少共享 `required` 个 token。
    /// 两边都按同一个全序排序后，若 `A` 最前面的 `a - required + 1` 个 token 一个也没出现在 `B` 中，
    /// 则交集至多 `required - 1`，矛盾。所以只并集 `A` 的“最稀有前缀”的 postings 仍是完整候选超集；
    /// 按 postings 大小、再按 token 文本排序，只是选一个确定的全局顺序。
    fn best_similar_doc(
        &self,
        namespace: &str,
        category: &str,
        tokens: &HashSet<String>,
        exclude_doc_id: Option<&str>,
    ) -> Option<(&KnowledgeDoc, f64)> {
        let mut ordered: Vec<&String> = tokens.iter().collect();
        ordered.sort_unstable_by(|left, right| {
            let left_frequency = self.postings.get(*left).map_or(0, BTreeSet::len);
            let right_frequency = self.postings.get(*right).map_or(0, BTreeSet::len);
            left_frequency
                .cmp(&right_frequency)
                .then_with(|| left.cmp(right))
        });
        let token_count = tokens.len();
        let required_overlap = (self.conflict_threshold * token_count as f64).ceil() as usize;
        let prefix_len = token_count
            .saturating_sub(required_overlap)
            .saturating_add(1);
        let mut candidates: BTreeSet<&str> = BTreeSet::new();
        for token in ordered.into_iter().take(prefix_len) {
            if let Some(postings) = self.postings.get(token) {
                candidates.extend(postings.iter().map(String::as_str));
            }
        }
        let mut best: Option<(&KnowledgeDoc, f64)> = None;
        for doc_id in candidates {
            if Some(doc_id) == exclude_doc_id {
                continue;
            }
            let Some(doc) = self.docs.get(doc_id) else {
                continue;
            };
            if doc.namespace != namespace || doc.category != category {
                continue;
            }
            let Some(index) = self.index.get(doc_id) else {
                continue;
            };
            let similarity = text::jaccard(tokens, &index.body_tokens);
            if similarity >= self.conflict_threshold
                && best.is_none_or(|(_, best_sim)| similarity > best_sim)
            {
                best = Some((doc, similarity));
            }
        }
        best
    }

    fn add_index_stats(&mut self, doc_id: &str, index: &DocIndex) {
        self.total_index_len = self.total_index_len.saturating_add(index.len);
        for token in index.tf.keys() {
            *self.document_frequency.entry(token.clone()).or_insert(0) += 1;
            self.postings
                .entry(token.clone())
                .or_default()
                .insert(doc_id.to_string());
        }
        if index.has_external_vector {
            let slot = if let Some(slot) = self.external_vector_free_slots.pop() {
                self.external_vector_doc_ids[slot as usize] = Some(doc_id.to_string());
                slot
            } else {
                let slot = u32::try_from(self.external_vector_doc_ids.len())
                    .expect("外部向量文档数必须适合 u32 slot");
                self.external_vector_doc_ids.push(Some(doc_id.to_string()));
                slot
            };
            self.external_vector_slots.insert(doc_id.to_string(), slot);
            for (dimension, value) in index.vector.iter().enumerate() {
                if *value != 0.0 {
                    self.external_vector_postings
                        .entry(dimension)
                        .or_default()
                        .push((slot, *value));
                }
            }
        }
    }

    fn remove_index_stats(&mut self, doc_id: &str, index: &DocIndex) {
        self.total_index_len = self.total_index_len.saturating_sub(index.len);
        for token in index.tf.keys() {
            if let Some(count) = self.document_frequency.get_mut(token) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.document_frequency.remove(token);
                }
            }
            if let Some(postings) = self.postings.get_mut(token) {
                postings.remove(doc_id);
                if postings.is_empty() {
                    self.postings.remove(token);
                }
            }
        }
        if index.has_external_vector {
            if let Some(slot) = self.external_vector_slots.remove(doc_id) {
                for (dimension, value) in index.vector.iter().enumerate() {
                    if *value == 0.0 {
                        continue;
                    }
                    let empty =
                        if let Some(entries) = self.external_vector_postings.get_mut(&dimension) {
                            if let Some(position) = entries
                                .iter()
                                .position(|(entry_slot, _)| *entry_slot == slot)
                            {
                                entries.swap_remove(position);
                            }
                            entries.is_empty()
                        } else {
                            false
                        };
                    if empty {
                        self.external_vector_postings.remove(&dimension);
                    }
                }
                self.external_vector_doc_ids[slot as usize] = None;
                self.external_vector_free_slots.push(slot);
            }
        }
    }

    /// 检索知识（宿主全权视角）。
    pub fn search(&self, query: &str, options: &SearchOptions) -> Result<Vec<SearchHit>> {
        Ok(self.search_scoped(query, options, None)?.hits)
    }

    /// 检索知识，可带一个可读命名空间集合。
    ///
    /// `readable = None` 表示宿主全权：不隐藏任何命名空间，`hidden` 恒为 0。
    /// `Some(set)` 时只对集合内的命名空间排序并返回命中；集合外本应命中的文档只计入
    /// [`SearchOutcome::hidden`]，不泄露正文。通道内排名只在可见候选中计算。
    pub fn search_scoped(
        &self,
        query: &str,
        options: &SearchOptions,
        readable: Option<&BTreeSet<String>>,
    ) -> Result<SearchOutcome> {
        let empty = |hidden: usize| SearchOutcome {
            hits: Vec::new(),
            hidden,
        };
        if let Some(namespace) = &options.namespace {
            validate_namespace_name(namespace)?;
        }
        let top_k = options.top_k.unwrap_or(self.top_k);
        if top_k == 0 {
            return Err(MemoryError::InvalidInput("top_k 必须大于 0".into()));
        }
        if let Some(vector) = options.query_vector.as_deref() {
            validate_vector(vector, "query_vector")?;
            self.validate_vector_dimension(vector)?;
        }
        let required_tags = normalize_required_tags(&options.required_tags)?;
        if query.trim().is_empty() {
            return Ok(empty(0));
        }
        let query_tokens = text::tokenize(query);
        if query_tokens.is_empty() {
            return Ok(empty(0));
        }
        let cache_key = SearchCacheKey {
            query: query.to_string(),
            top_k,
            category: options.category.clone(),
            namespace: options.namespace.clone(),
            required_tags: required_tags.clone(),
            mode: options.mode,
            query_vector: options
                .query_vector
                .as_ref()
                .map(|vector| vector.iter().map(|value| value.to_bits()).collect()),
            include_archived: options.include_archived,
            readable: readable.map(|allowed| allowed.iter().cloned().collect()),
            as_of: options.as_of,
        };
        if let Some(outcome) = self.search_cache.borrow_mut().get(&cache_key) {
            return Ok(outcome);
        }
        let outcome =
            self.search_scoped_uncached(options, &required_tags, readable, top_k, query_tokens)?;
        self.search_cache
            .borrow_mut()
            .put(cache_key, outcome.clone());
        Ok(outcome)
    }

    /// 显式把当前全部知识的窗口词频写入 `knowledge/.agfm-passage-index/`，并写清单激活后续自动维护。
    ///
    /// 每篇文档只保留最近一次预构建的 `(passage_chars, overlap_chars)` 集合；有效旧索引直接复用，缺失、损坏、
    /// 参数不符或正文指纹不符的索引按当前正文重新分词并原子覆盖。写完全部单篇索引后最后原子写活动参数清单；
    /// 之后正文写入 / 新增按清单参数尽力更新单篇索引，删除清理文件。它不改知识文档、整篇索引、结果 LRU 或查询结果。
    /// 内存窗口索引仍只在 `search_cache_entries > 0` 时保留；`search_cache_entries == 0` 只写磁盘。
    pub(crate) fn build_passage_index(
        &mut self,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> Result<PassageIndexReport> {
        validate_passage_window(passage_chars, overlap_chars)?;
        let memory_enabled = self.passage_cache.get_mut().capacity > 0;
        let mut built = 0usize;
        let mut reused = 0usize;
        let mut refreshed = HashMap::new();
        for doc in self.docs.values() {
            let index = if let Some(index) =
                self.load_persisted_passage_index(doc, passage_chars, overlap_chars)
            {
                reused += 1;
                index
            } else {
                let index = PassageDocIndex::build(doc, passage_chars, overlap_chars);
                self.persist_passage_index(doc, &index)?;
                built += 1;
                index
            };
            if memory_enabled {
                refreshed.insert(doc.doc_id.clone(), index);
            }
        }
        self.persist_passage_index_manifest(passage_chars, overlap_chars)?;
        if memory_enabled {
            *self.passage_index.get_mut() = refreshed;
        }
        Ok(PassageIndexReport {
            passage_chars,
            overlap_chars,
            documents: self.docs.len(),
            built,
            reused,
        })
    }

    /// 长文档固定字符窗口的词面 passage 检索（仅 BM25，不读取或比较向量）。
    ///
    /// 文本按 `passage_chars` 个 Unicode 字符切窗，相邻窗口重叠 `overlap_chars` 个字符；
    /// 每个窗口独立按 BM25 打分，IDF 仍使用文档语料统计，长度归一化使用匹配过滤后文档的窗口平均长度。
    /// `options.top_k` 限制的是**窗口**条数（不是文档数）；同一文档可返回多个窗口。结果按 score 降序、
    /// doc_id、byte_start 升序。窗口只覆盖正文 `text`，不索引 tags / category，不截断或改写原文。
    /// 要求 `options.mode == SearchMode::Bm25` 且 `query_vector` 为 `None`。同一进程的重复查询使用有界结果 LRU；
    /// 若磁盘上存在由 [`MemoryHub::build_passage_index`](crate::MemoryHub::build_passage_index) 预构建且与当前正文、
    /// 参数、校验和一致的窗口索引，会在首次需要时加载；检索本身不写盘，无效缓存直接忽略并按正文在内存重建。
    pub fn search_passages(
        &self,
        query: &str,
        options: &SearchOptions,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> Result<Vec<PassageHit>> {
        self.search_passages_scoped(query, options, None, passage_chars, overlap_chars)
    }

    /// 可带可读命名空间集合的 passage 检索；不可读命名空间的文档静默排除（不返回 hidden 计数）。
    pub(crate) fn search_passages_scoped(
        &self,
        query: &str,
        options: &SearchOptions,
        readable: Option<&BTreeSet<String>>,
        passage_chars: usize,
        overlap_chars: usize,
    ) -> Result<Vec<PassageHit>> {
        validate_passage_window(passage_chars, overlap_chars)?;
        if options.mode != SearchMode::Bm25 || options.query_vector.is_some() {
            return Err(MemoryError::InvalidInput(
                "search_passages 只支持 mode=Bm25 且不带 query_vector".into(),
            ));
        }
        let top_k = options.top_k.unwrap_or(self.top_k);
        if top_k == 0 {
            return Err(MemoryError::InvalidInput("top_k 必须大于 0".into()));
        }
        if let Some(namespace) = &options.namespace {
            validate_namespace_name(namespace)?;
        }
        let required_tags = normalize_required_tags(&options.required_tags)?;
        let query_tokens = text::tokenize(query);
        if query_tokens.is_empty() {
            return Ok(Vec::new());
        }
        let cache_key = PassageSearchCacheKey {
            query: query.to_string(),
            top_k,
            category: options.category.clone(),
            namespace: options.namespace.clone(),
            required_tags: required_tags.clone(),
            include_archived: options.include_archived,
            readable: readable.map(|allowed| allowed.iter().cloned().collect()),
            passage_chars,
            overlap_chars,
            as_of: options.as_of,
        };
        if let Some(hits) = self.passage_cache.borrow_mut().get(&cache_key) {
            return Ok(hits);
        }
        let shadowed = self.shadowed_claim_ids(options.as_of);
        let matches_filters = |doc: &KnowledgeDoc| {
            matches_search_filters(doc, options, &required_tags)
                && readable.is_none_or(|allowed| allowed.contains(&doc.namespace))
                && self.claim_visible_with_shadow(doc, options.as_of, &shadowed)
        };

        // 结果 LRU 开启时，按文档懒构建并复用窗口词频；0 条容量保持无缓存语义，不保留索引。
        // 磁盘索引只由显式预构建写出；这里只读，任何缺失 / 无效文件都退回按正文在内存构建。
        let index_cache_enabled = self.passage_cache.borrow().capacity > 0;
        let persisted_index_available = index_cache_enabled
            && fs::symlink_metadata(self.passage_index_dir())
                .is_ok_and(|metadata| metadata.file_type().is_dir());
        let mut passage_index = self.passage_index.borrow_mut();
        if index_cache_enabled {
            for doc in self.docs.values().filter(|doc| matches_filters(doc)) {
                let refresh = passage_index
                    .get(doc.doc_id.as_str())
                    .is_none_or(|indexed| !indexed.matches(passage_chars, overlap_chars));
                if refresh {
                    let indexed = if persisted_index_available {
                        self.load_persisted_passage_index(doc, passage_chars, overlap_chars)
                            .unwrap_or_else(|| {
                                PassageDocIndex::build(doc, passage_chars, overlap_chars)
                            })
                    } else {
                        PassageDocIndex::build(doc, passage_chars, overlap_chars)
                    };
                    passage_index.insert(doc.doc_id.clone(), indexed);
                }
            }
        }
        // 先计算过滤后全部窗口的平均长度；不在候选窗口内再额外扫描文档索引。
        let mut total_passages = 0usize;
        let mut total_len = 0usize;
        for doc in self.docs.values().filter(|doc| matches_filters(doc)) {
            let (passage_count, document_len) = if index_cache_enabled {
                let indexed = passage_index
                    .get(doc.doc_id.as_str())
                    .expect("命中过滤的文档应已建立 passage 分词缓存");
                (indexed.windows.len(), indexed.total_len)
            } else {
                let indexed = PassageDocIndex::build(doc, passage_chars, overlap_chars);
                (indexed.windows.len(), indexed.total_len)
            };
            total_passages += passage_count;
            total_len += document_len;
        }
        if total_passages == 0 {
            return Ok(Vec::new());
        }
        let average_len = total_len as f64 / total_passages as f64;
        if average_len <= 0.0 {
            return Ok(Vec::new());
        }
        let total_docs = self.docs.len() as f64;
        let mut hits = Vec::new();
        let mut score_document = |doc: &KnowledgeDoc, indexed: &PassageDocIndex| {
            for window in &indexed.windows {
                if window.len == 0 {
                    continue;
                }
                let length_factor = window.len as f64 / average_len;
                let mut bm25 = 0.0f64;
                for token in &query_tokens {
                    let Some(&frequency) = window.tf.get(token.as_str()) else {
                        continue;
                    };
                    let df = self
                        .document_frequency
                        .get(token.as_str())
                        .copied()
                        .unwrap_or(0) as f64;
                    let idf = (total_docs / (df + 1.0)).max(1.0).ln() + 1.0;
                    let tf_factor = (frequency as f64 * (BM25_K1 + 1.0))
                        / (frequency as f64 + BM25_K1 * (1.0 - BM25_B + BM25_B * length_factor));
                    bm25 += idf * tf_factor;
                }
                if bm25 <= 0.0 {
                    continue;
                }
                hits.push(PassageHit {
                    doc_id: doc.doc_id.clone(),
                    namespace: doc.namespace.clone(),
                    category: doc.category.clone(),
                    bm25_score: bm25,
                    score: bm25 * doc.trust_weight(),
                    passage: doc.text[window.byte_start..window.byte_end].to_string(),
                    byte_start: window.byte_start,
                    byte_end: window.byte_end,
                });
            }
        };
        for doc in self.docs.values().filter(|doc| matches_filters(doc)) {
            if index_cache_enabled {
                let indexed = passage_index
                    .get(doc.doc_id.as_str())
                    .expect("命中过滤的文档应已建立 passage 分词缓存");
                score_document(doc, indexed);
            } else {
                let indexed = PassageDocIndex::build(doc, passage_chars, overlap_chars);
                score_document(doc, &indexed);
            }
        }
        hits.sort_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| left.doc_id.cmp(&right.doc_id))
                .then_with(|| left.byte_start.cmp(&right.byte_start))
        });
        hits.truncate(top_k);
        self.passage_cache.borrow_mut().put(cache_key, hits.clone());
        Ok(hits)
    }

    fn search_scoped_uncached(
        &self,
        options: &SearchOptions,
        required_tags: &[String],
        readable: Option<&BTreeSet<String>>,
        top_k: usize,
        query_tokens: Vec<String>,
    ) -> Result<SearchOutcome> {
        let empty = |hidden: usize| SearchOutcome {
            hits: Vec::new(),
            hidden,
        };
        if options.mode == SearchMode::Bm25 && self.docs.is_empty() {
            return Ok(empty(0));
        }
        let shadowed = self.shadowed_claim_ids(options.as_of);
        let matches_filters = |doc: &KnowledgeDoc| {
            matches_search_filters(doc, options, required_tags)
                && self.claim_visible_with_shadow(doc, options.as_of, &shadowed)
        };
        // BM25 与哈希向量只给“至少共享一个查询 token”的文档正分。外部 query_vector 改为按维度倒排：
        // 查询非零维度 × 文档同维非零值，按维度升序累加出与原余弦完全相同的点积；零贡献文档不进入候选。
        let query_external = options.query_vector.as_deref();
        let external_query_active = options.mode != SearchMode::Bm25 && query_external.is_some();
        let mut external_scores: HashMap<&str, f64> = HashMap::new();
        if external_query_active {
            let qv = query_external.expect("external_query_active 保证 query_vector 存在");
            let mut query_norm_sq = 0.0f64;
            for value in qv {
                let value = *value as f64;
                query_norm_sq += value * value;
            }
            if query_norm_sq > 0.0 {
                let query_norm = query_norm_sq.sqrt();
                let mut dots: HashMap<u32, f64> = HashMap::new();
                for (dimension, query_value) in qv.iter().enumerate() {
                    if *query_value == 0.0 {
                        continue;
                    }
                    let Some(postings) = self.external_vector_postings.get(&dimension) else {
                        continue;
                    };
                    let query_value = *query_value as f64;
                    for (slot, value) in postings {
                        *dots.entry(*slot).or_insert(0.0) += query_value * (*value as f64);
                    }
                }
                for (slot, dot) in dots {
                    if dot <= 0.0 {
                        continue;
                    }
                    let Some(doc_id) = self
                        .external_vector_doc_ids
                        .get(slot as usize)
                        .and_then(Option::as_deref)
                    else {
                        continue;
                    };
                    let Some(index) = self.index.get(doc_id) else {
                        continue;
                    };
                    if index.has_external_vector && index.vector_norm_sq > 0.0 {
                        external_scores
                            .insert(doc_id, dot / (query_norm * index.vector_norm_sq.sqrt()));
                    }
                }
            }
        }

        let mut candidate_ids: BTreeSet<&str> = BTreeSet::new();
        // 外部向量的纯 Vector 模式只需要正点积候选；Hybrid 还要并上 BM25 的 token 候选用以融合。
        if !(options.mode == SearchMode::Vector && query_external.is_some()) {
            for token in &query_tokens {
                if let Some(postings) = self.postings.get(token) {
                    candidate_ids.extend(postings.iter().map(String::as_str));
                }
            }
        }
        candidate_ids.extend(external_scores.keys().copied());
        let candidates: Vec<&String> = candidate_ids
            .into_iter()
            .filter_map(|id| {
                let (doc_id, doc) = self.docs.get_key_value(id)?;
                matches_filters(doc).then_some(doc_id)
            })
            .collect();
        if candidates.is_empty() {
            return Ok(empty(0));
        }

        // 语料级统计；分类过滤只限制候选，不改变 IDF（稳定排序）
        let total_docs = self.docs.len() as f64;
        let total_len = self.total_index_len;
        let avg_len = if self.index.is_empty() {
            1.0
        } else {
            total_len as f64 / self.index.len() as f64
        };
        let mut query_df: HashMap<&str, usize> = HashMap::new();
        for token in &query_tokens {
            let df = self
                .document_frequency
                .get(token.as_str())
                .copied()
                .unwrap_or(0);
            query_df.entry(token.as_str()).or_insert(df);
        }

        let query_token_set: HashSet<&str> = query_tokens.iter().map(String::as_str).collect();
        let hashed_query = if query_external.is_none() && options.mode != SearchMode::Bm25 {
            Some(text::hashed_vector(&query_tokens, text::VECTOR_DIM))
        } else {
            None
        };

        struct Row<'a> {
            doc: &'a KnowledgeDoc,
            bm25: f64,
            vector: f64,
        }
        let mut rows: Vec<Row<'_>> = Vec::with_capacity(candidates.len());
        for id in &candidates {
            let Some(index) = self.index.get(*id) else {
                continue;
            };
            let doc = &self.docs[*id];

            // BM25
            let mut bm25 = 0.0f64;
            if index.len > 0 {
                let length_factor = index.len as f64 / avg_len;
                for token in &query_tokens {
                    let Some(&tf) = index.tf.get(token) else {
                        continue;
                    };
                    let df = *query_df.get(token.as_str()).unwrap_or(&0) as f64;
                    let idf = (total_docs / (df + 1.0)).max(1.0).ln() + 1.0;
                    let tf_factor = (tf as f64 * (BM25_K1 + 1.0))
                        / (tf as f64 + BM25_K1 * (1.0 - BM25_B + BM25_B * length_factor));
                    bm25 += idf * tf_factor;
                }
            }

            // 向量通道
            let mut vector = 0.0f64;
            if options.mode != SearchMode::Bm25 {
                if query_external.is_some() {
                    if index.has_external_vector {
                        vector = external_scores
                            .get(doc.doc_id.as_str())
                            .copied()
                            .unwrap_or(0.0);
                    }
                } else if let Some(hq) = &hashed_query {
                    if !index.has_external_vector
                        && index
                            .tf
                            .keys()
                            .any(|token| query_token_set.contains(token.as_str()))
                    {
                        vector = text::cosine(hq, &index.vector);
                    }
                }
            }
            rows.push(Row { doc, bm25, vector });
        }

        let visible =
            |row: &Row<'_>| readable.is_none_or(|allowed| allowed.contains(&row.doc.namespace));
        // 隐藏计数：按本次检索模式实际启用的通道，统计位于不可读命名空间、本应命中的文档。
        let hidden = match readable {
            None => 0,
            Some(_) => rows
                .iter()
                .filter(|row| {
                    !visible(row)
                        && row_would_match(
                            row.bm25,
                            row.vector,
                            options.mode,
                            self.hybrid_vector_weight,
                        )
                })
                .count(),
        };

        match options.mode {
            SearchMode::Bm25 => {
                let mut ranked: Vec<&Row<'_>> = rows
                    .iter()
                    .filter(|row| visible(row) && row.bm25 > 0.0)
                    .collect();
                ranked.sort_by(|a, b| {
                    b.bm25
                        .total_cmp(&a.bm25)
                        .then_with(|| a.doc.doc_id.cmp(&b.doc.doc_id))
                });
                let mut finalists: Vec<(usize, &Row<'_>)> = ranked
                    .into_iter()
                    .enumerate()
                    .map(|(index, row)| (index + 1, row))
                    .collect();
                finalists.sort_by(|a, b| {
                    let a_score = a.1.bm25 * a.1.doc.trust_weight();
                    let b_score = b.1.bm25 * b.1.doc.trust_weight();
                    b_score
                        .total_cmp(&a_score)
                        .then_with(|| a.1.doc.doc_id.cmp(&b.1.doc.doc_id))
                });
                finalists.truncate(top_k);
                // snippet / 正文克隆只给最终 top_k 构造，避免为所有候选分配后立刻丢弃。
                let hits = finalists
                    .into_iter()
                    .map(|(rank, row)| {
                        self.build_hit(
                            row.doc,
                            row.bm25 * row.doc.trust_weight(),
                            row.bm25,
                            row.vector,
                            Some(rank),
                            None,
                            &query_tokens,
                        )
                    })
                    .collect();
                Ok(SearchOutcome { hits, hidden })
            }
            SearchMode::Vector => {
                let mut ranked: Vec<&Row<'_>> = rows
                    .iter()
                    .filter(|row| visible(row) && row.vector > 0.0)
                    .collect();
                ranked.sort_by(|a, b| {
                    b.vector
                        .total_cmp(&a.vector)
                        .then_with(|| a.doc.doc_id.cmp(&b.doc.doc_id))
                });
                let mut finalists: Vec<(usize, &Row<'_>)> = ranked
                    .into_iter()
                    .enumerate()
                    .map(|(index, row)| (index + 1, row))
                    .collect();
                finalists.sort_by(|a, b| {
                    let a_score = a.1.vector * a.1.doc.trust_weight();
                    let b_score = b.1.vector * b.1.doc.trust_weight();
                    b_score
                        .total_cmp(&a_score)
                        .then_with(|| a.1.doc.doc_id.cmp(&b.1.doc.doc_id))
                });
                finalists.truncate(top_k);
                let hits = finalists
                    .into_iter()
                    .map(|(rank, row)| {
                        self.build_hit(
                            row.doc,
                            row.vector * row.doc.trust_weight(),
                            row.bm25,
                            row.vector,
                            None,
                            Some(rank),
                            &query_tokens,
                        )
                    })
                    .collect();
                Ok(SearchOutcome { hits, hidden })
            }
            SearchMode::Hybrid => {
                let mut bm25_ranked: Vec<&Row<'_>> = rows
                    .iter()
                    .filter(|row| visible(row) && row.bm25 > 0.0)
                    .collect();
                bm25_ranked.sort_by(|a, b| {
                    b.bm25
                        .total_cmp(&a.bm25)
                        .then_with(|| a.doc.doc_id.cmp(&b.doc.doc_id))
                });
                // 权重为 0 表示 hybrid 不启用向量通道；否则纯向量命中会以 score=0 泄漏出来。
                let mut vector_ranked: Vec<&Row<'_>> = if self.hybrid_vector_weight > 0.0 {
                    rows.iter()
                        .filter(|row| visible(row) && row.vector > 0.0)
                        .collect()
                } else {
                    Vec::new()
                };
                vector_ranked.sort_by(|a, b| {
                    b.vector
                        .total_cmp(&a.vector)
                        .then_with(|| a.doc.doc_id.cmp(&b.doc.doc_id))
                });
                let mut bm25_ranks: HashMap<&str, usize> = HashMap::new();
                for (index, row) in bm25_ranked.iter().enumerate() {
                    bm25_ranks.insert(row.doc.doc_id.as_str(), index + 1);
                }
                let mut vector_ranks: HashMap<&str, usize> = HashMap::new();
                for (index, row) in vector_ranked.iter().enumerate() {
                    vector_ranks.insert(row.doc.doc_id.as_str(), index + 1);
                }
                let mut ranked: Vec<(f64, Option<usize>, Option<usize>, &Row<'_>)> = Vec::new();
                for row in rows.iter().filter(|row| visible(row)) {
                    let bm25_rank = bm25_ranks.get(row.doc.doc_id.as_str()).copied();
                    let vector_rank = vector_ranks.get(row.doc.doc_id.as_str()).copied();
                    if bm25_rank.is_none() && vector_rank.is_none() {
                        continue;
                    }
                    let mut fused = 0.0;
                    if let Some(rank) = bm25_rank {
                        fused += 1.0 / (RRF_K + rank as f64);
                    }
                    if let Some(rank) = vector_rank {
                        fused += self.hybrid_vector_weight / (RRF_K + rank as f64);
                    }
                    ranked.push((fused, bm25_rank, vector_rank, row));
                }
                ranked.sort_by(|a, b| {
                    let a_score = a.0 * a.3.doc.trust_weight();
                    let b_score = b.0 * b.3.doc.trust_weight();
                    b_score
                        .total_cmp(&a_score)
                        .then_with(|| a.3.doc.doc_id.cmp(&b.3.doc.doc_id))
                });
                ranked.truncate(top_k);
                let hits = ranked
                    .into_iter()
                    .map(|(fused, bm25_rank, vector_rank, row)| {
                        self.build_hit(
                            row.doc,
                            fused * row.doc.trust_weight(),
                            row.bm25,
                            row.vector,
                            bm25_rank,
                            vector_rank,
                            &query_tokens,
                        )
                    })
                    .collect();
                Ok(SearchOutcome { hits, hidden })
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_hit(
        &self,
        doc: &KnowledgeDoc,
        score: f64,
        bm25_score: f64,
        vector_score: f64,
        bm25_rank: Option<usize>,
        vector_rank: Option<usize>,
        query_tokens: &[String],
    ) -> SearchHit {
        SearchHit {
            doc_id: doc.doc_id.clone(),
            namespace: doc.namespace.clone(),
            score,
            bm25_score,
            vector_score,
            bm25_rank,
            vector_rank,
            category: doc.category.clone(),
            snippet: text::snippet(&doc.text, query_tokens, SNIPPET_MAX_CHARS),
            text: doc.text.clone(),
            verified: doc.verified,
            provenance: doc.provenance,
            trust_weight: doc.trust_weight(),
            importance: doc.importance,
            pinned: doc.pinned,
            status: doc.status,
        }
    }
}

fn normalize_source(source: &str) -> String {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        "unknown".to_string()
    } else {
        trimmed.to_string()
    }
}

/// 按本次检索模式启用的通道，判断一条已打分的候选是否“本应命中”。
fn row_would_match(bm25: f64, vector: f64, mode: SearchMode, hybrid_vector_weight: f64) -> bool {
    match mode {
        SearchMode::Bm25 => bm25 > 0.0,
        SearchMode::Vector => vector > 0.0,
        SearchMode::Hybrid => bm25 > 0.0 || (hybrid_vector_weight > 0.0 && vector > 0.0),
    }
}

fn validate_vector(vector: &[f32], field: &str) -> Result<()> {
    if vector.is_empty() || vector.iter().any(|value| !value.is_finite()) {
        return Err(MemoryError::InvalidInput(format!(
            "{field} 必须是非空的有限数字列表"
        )));
    }
    Ok(())
}

fn normalize_required_tags(tags: &[String]) -> Result<Vec<String>> {
    if tags.iter().any(|tag| tag.trim().is_empty()) {
        return Err(MemoryError::InvalidInput(
            "required_tags 不能包含空白标签".into(),
        ));
    }
    let mut normalized: Vec<String> = tags.iter().map(|tag| tag.trim().to_string()).collect();
    normalized.sort();
    normalized.dedup();
    Ok(normalized)
}

fn matches_search_filters(
    doc: &KnowledgeDoc,
    options: &SearchOptions,
    required_tags: &[String],
) -> bool {
    options
        .category
        .as_deref()
        .is_none_or(|wanted| doc.category == wanted)
        && options
            .namespace
            .as_deref()
            .is_none_or(|wanted| doc.namespace == wanted)
        && required_tags
            .iter()
            .all(|wanted| doc.tags.iter().any(|tag| tag == wanted))
        && (options.include_archived || doc.status == LifecycleStatus::Active)
}

/// 按 Unicode 字符切分固定长度窗口并返回 UTF-8 字节区间；相邻窗口按 `overlap_chars` 重叠。
fn passage_ranges(text: &str, passage_chars: usize, overlap_chars: usize) -> Vec<(usize, usize)> {
    let boundaries: Vec<usize> = text
        .char_indices()
        .map(|(offset, _)| offset)
        .chain(std::iter::once(text.len()))
        .collect();
    let char_count = boundaries.len().saturating_sub(1);
    if char_count == 0 || passage_chars == 0 || overlap_chars >= passage_chars {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut start = 0usize;
    loop {
        let end = start.saturating_add(passage_chars).min(char_count);
        ranges.push((boundaries[start], boundaries[end]));
        if end == char_count {
            break;
        }
        start = end - overlap_chars;
    }
    ranges
}

fn validate_passage_window(passage_chars: usize, overlap_chars: usize) -> Result<()> {
    if passage_chars == 0 {
        return Err(MemoryError::InvalidInput("passage_chars 必须大于 0".into()));
    }
    if overlap_chars >= passage_chars {
        return Err(MemoryError::InvalidInput(
            "overlap_chars 必须小于 passage_chars".into(),
        ));
    }
    Ok(())
}

fn clean_tags(tags: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tag in tags {
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

#[allow(clippy::too_many_arguments)]
fn updated_doc(
    existing: &KnowledgeDoc,
    req: &RememberRequest,
    text: &str,
    category: &str,
    source: &str,
    now: &str,
    reason: &str,
) -> KnowledgeDoc {
    let mut doc = existing.clone();
    doc.namespace = req.namespace.clone();
    doc.text = text.to_string();
    doc.category = category.to_string();
    doc.source = source.to_string();
    doc.provenance = req.provenance;
    doc.verified = req.verified;
    doc.confidence = req.confidence;
    doc.tags = clean_tags(req.tags.clone());
    doc.concepts = clean_tags(req.concepts.clone());
    // 确认改写正文不应抹掉历史证据：保留已有证据并与本次证据去重合并。
    // 需要显式清空时用 `update_metadata(..., KnowledgeUpdate::new().evidence(vec![]))`。
    doc.evidence = existing.evidence.clone();
    for item in &req.evidence {
        if !doc.evidence.contains(item) {
            doc.evidence.push(item.clone());
        }
    }
    doc.vector = req.vector.clone();
    // remember 是完整写入请求：确认覆盖按本次请求的生命周期元数据写回，
    // 并像一次新的写入那样重置强化计数与衰减 / TTL 锚点。
    doc.importance = req.importance;
    doc.pinned = req.pinned;
    doc.status = LifecycleStatus::Active;
    doc.reinforcement_count = 0;
    doc.last_reinforced_at = req.last_reinforced_at;
    doc.ttl = req.ttl;
    if req.claim_key.is_some()
        || req.valid_from.is_some()
        || req.valid_until.is_some()
        || req.supersedes.is_some()
    {
        doc.claim_key = req.claim_key.as_deref().map(str::trim).map(str::to_string);
        doc.valid_from = req.valid_from;
        doc.valid_until = req.valid_until;
        doc.supersedes = req.supersedes.as_deref().map(str::trim).map(str::to_string);
    }
    doc.revision = existing.revision.saturating_add(1);
    doc.updated_at = now.to_string();
    doc.changes.push(KnowledgeChange {
        at: now.to_string(),
        reason: reason.to_string(),
        previous_text: Some(existing.text.clone()),
    });
    doc
}

fn canonical_key_for(doc: &KnowledgeDoc) -> CanonicalKey {
    CanonicalKey {
        namespace: doc.namespace.clone(),
        category: doc.category.clone(),
        canonical: text::canonical_text(&doc.text),
    }
}

fn build_index(doc: &KnowledgeDoc) -> DocIndex {
    let mut tokens = text::tokenize(&doc.text);
    let body_tokens: HashSet<String> = tokens.iter().cloned().collect();
    for tag in &doc.tags {
        tokens.extend(text::tokenize(tag));
    }
    tokens.extend(text::tokenize(&doc.category));
    let tf = text::token_frequencies(&tokens);
    let len = tokens.len();
    let (vector, has_external_vector) = match &doc.vector {
        Some(vector) if !vector.is_empty() => (vector.clone(), true),
        _ => (text::hashed_vector(&tokens, text::VECTOR_DIM), false),
    };
    let vector_norm_sq = vector_norm_sq(&vector);
    DocIndex {
        tf,
        len,
        vector,
        vector_norm_sq,
        has_external_vector,
        body_tokens,
    }
}

fn vector_norm_sq(vector: &[f32]) -> f64 {
    let mut norm = 0.0f64;
    for value in vector {
        let value = *value as f64;
        norm += value * value;
    }
    norm
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, text: &str, verified: bool, provenance: Provenance) -> KnowledgeDoc {
        KnowledgeDoc {
            doc_id: id.to_string(),
            namespace: DEFAULT_NAMESPACE.to_string(),
            text: text.to_string(),
            category: "c".to_string(),
            source: "unknown".to_string(),
            provenance,
            verified,
            confidence: None,
            tags: vec![],
            concepts: vec![],
            evidence: vec![],
            revision: 1,
            created_at: "t".to_string(),
            updated_at: "t".to_string(),
            changes: vec![],
            vector: None,
            importance: DEFAULT_MEMORY_IMPORTANCE,
            pinned: false,
            status: LifecycleStatus::Active,
            reinforcement_count: 0,
            last_reinforced_at: None,
            ttl: None,
            claim_key: None,
            valid_from: None,
            valid_until: None,
            supersedes: None,
        }
    }

    #[test]
    fn trust_weight_prefers_verified_and_penalizes_model() {
        let verified = doc("a", "x", true, Provenance::Model);
        let model = doc("b", "x", false, Provenance::Model);
        let user = doc("c", "x", false, Provenance::User);
        let authored = doc("d", "x", false, Provenance::Authored);
        assert_eq!(verified.trust_weight(), 1.0);
        assert_eq!(model.trust_weight(), 0.7);
        assert!(user.trust_weight() > model.trust_weight());
        assert!(authored.trust_weight() > model.trust_weight());
        assert!(user.trust_weight() < 1.0);
    }

    #[test]
    fn tags_and_category_are_indexed() {
        let mut d = doc("a", "qwerty", true, Provenance::Authored);
        d.tags = vec!["uniquetag".to_string()];
        d.category = "specialcat".to_string();
        let index = build_index(&d);
        assert!(index.tf.contains_key("uniquetag"));
        assert!(index.tf.contains_key("specialcat"));
    }

    #[test]
    fn corpus_stats_stay_in_sync_across_index_updates() {
        fn assert_synced(store: &KnowledgeStore) {
            let total_len: usize = store.index.values().map(|index| index.len).sum();
            assert_eq!(store.total_index_len, total_len);
            let mut expected: HashMap<String, usize> = HashMap::new();
            for index in store.index.values() {
                for token in index.tf.keys() {
                    *expected.entry(token.clone()).or_insert(0) += 1;
                }
            }
            assert_eq!(store.document_frequency, expected);
            let mut expected_postings: HashMap<String, BTreeSet<String>> = HashMap::new();
            for (doc_id, index) in &store.index {
                for token in index.tf.keys() {
                    expected_postings
                        .entry(token.clone())
                        .or_default()
                        .insert(doc_id.clone());
                }
            }
            assert_eq!(store.postings, expected_postings);
            let mut actual_external: BTreeMap<usize, BTreeMap<String, f32>> = BTreeMap::new();
            for (dimension, entries) in &store.external_vector_postings {
                for (slot, value) in entries {
                    let doc_id = store.external_vector_doc_ids[*slot as usize]
                        .as_ref()
                        .expect("posting 的 slot 必须指向在册外部向量文档");
                    actual_external
                        .entry(*dimension)
                        .or_default()
                        .insert(doc_id.clone(), *value);
                }
            }
            let mut expected_external: BTreeMap<usize, BTreeMap<String, f32>> = BTreeMap::new();
            for (doc_id, index) in &store.index {
                if !index.has_external_vector {
                    continue;
                }
                for (dimension, value) in index.vector.iter().enumerate() {
                    if *value != 0.0 {
                        expected_external
                            .entry(dimension)
                            .or_default()
                            .insert(doc_id.clone(), *value);
                    }
                }
            }
            assert_eq!(actual_external, expected_external);
            assert_eq!(
                store.external_vector_slots.len(),
                store
                    .external_vector_doc_ids
                    .iter()
                    .filter(|doc_id| doc_id.is_some())
                    .count()
            );
            for (doc_id, slot) in &store.external_vector_slots {
                assert_eq!(
                    store.external_vector_doc_ids[*slot as usize].as_deref(),
                    Some(doc_id.as_str())
                );
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let mut store = KnowledgeStore::new(dir.path(), 5, 0.6, 0.5, 32, None, None).unwrap();
        let first = doc("p1", "alpha beta", true, Provenance::Authored);
        let second = doc("p2", "beta gamma", true, Provenance::Authored);
        store.upsert_doc(first.clone()).unwrap();
        store.upsert_doc(second).unwrap();
        assert_synced(&store);
        assert_eq!(store.document_frequency.get("beta"), Some(&2));

        // 替换同一 doc_id：旧 token 的 df / total_len 必须减去，新 token 必须加上。
        let mut changed = first;
        changed.text = "gamma delta".to_string();
        store.upsert_doc(changed).unwrap();
        assert_synced(&store);
        assert_eq!(store.document_frequency.get("beta"), Some(&1));
        assert_eq!(store.document_frequency.get("gamma"), Some(&2));
        assert_eq!(store.document_frequency.get("alpha"), None);

        assert!(store.remove("p1").unwrap());
        assert_synced(&store);
        assert_eq!(store.document_frequency.get("gamma"), Some(&1));
        assert_eq!(store.document_frequency.get("delta"), None);

        // 重载与清空也必须重建 / 清空派生统计。
        store.load().unwrap();
        assert_synced(&store);
        assert!(store.clear_all().unwrap() > 0);
        assert_synced(&store);
        assert!(store.document_frequency.is_empty());
        assert_eq!(store.total_index_len, 0);
    }

    #[test]
    fn external_vector_postings_accumulate_exact_cosine_and_stay_in_sync() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = KnowledgeStore::new(dir.path(), 5, 0.6, 0.5, 32, None, None).unwrap();
        let mut first = doc("v_alpha", "alpha", true, Provenance::Authored);
        first.vector = Some(vec![0.5, 0.0, -0.25, 0.0]);
        let mut second = doc("v_beta", "beta", true, Provenance::Authored);
        second.vector = Some(vec![0.0, 2.0, 0.0, 0.0]);
        let mut negative = doc("v_negative", "gamma", true, Provenance::Authored);
        negative.vector = Some(vec![-1.0, 0.0, 0.0, 0.0]);
        let hashed = doc("v_hashed", "alpha beta", true, Provenance::Authored);
        for document in [first.clone(), second, negative.clone(), hashed] {
            store.upsert_doc(document).unwrap();
        }
        assert_eq!(store.external_vector_postings.len(), 3);
        assert!(store
            .external_vector_postings
            .get(&1)
            .unwrap()
            .iter()
            .all(|(slot, _)| {
                store.external_vector_doc_ids[*slot as usize].as_deref() == Some("v_beta")
            }));

        let query = vec![2.0, 0.0, -4.0, 0.0];
        let options = SearchOptions::default()
            .mode(SearchMode::Vector)
            .top_k(10)
            .query_vector(query.clone());
        let hits = store.search("alpha", &options).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "v_alpha");
        assert_eq!(
            hits[0].vector_score.to_bits(),
            text::cosine(&query, first.vector.as_deref().unwrap()).to_bits(),
            "倒排累加必须与原余弦在同一维度顺序得到完全相同的 f64"
        );

        // 更新外部向量必须移除旧维度 postings 并加入新维度；删除文档与清空同样同步。
        let mut first_moved = first;
        first_moved.vector = Some(vec![0.0, 0.0, 3.0, 0.0]);
        store.upsert_doc(first_moved.clone()).unwrap();
        assert_eq!(store.external_vector_postings.get(&0).unwrap().len(), 1);
        let negative_slot = store.external_vector_postings[&0][0].0;
        assert_eq!(
            store.external_vector_doc_ids[negative_slot as usize].as_deref(),
            Some("v_negative")
        );
        assert_eq!(store.external_vector_postings.get(&2).unwrap().len(), 1);
        let hits = store
            .search(
                "alpha",
                &SearchOptions::default()
                    .mode(SearchMode::Vector)
                    .query_vector(vec![0.0, 0.0, 1.0, 0.0]),
            )
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, "v_alpha");
        assert_eq!(hits[0].vector_score.to_bits(), 1.0f64.to_bits());
        assert!(store.remove("v_negative").unwrap());
        assert!(!store.external_vector_postings.contains_key(&0));
        store.clear_all().unwrap();
        assert!(store.external_vector_postings.is_empty());
    }

    #[test]
    fn external_vector_candidates_preserve_hybrid_union_and_hidden_count() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = KnowledgeStore::new(dir.path(), 5, 0.6, 0.5, 32, None, None).unwrap();
        let mut visible_external = doc("visible_external", "alpha", true, Provenance::Authored);
        visible_external.vector = Some(vec![1.0, 0.0]);
        let mut hidden_external = doc("hidden_external", "alpha", true, Provenance::Authored);
        hidden_external.namespace = "private".to_string();
        hidden_external.vector = Some(vec![1.0, 0.0]);
        let bm25_only = doc("bm25_only", "alpha", true, Provenance::Authored);
        for document in [visible_external, hidden_external, bm25_only] {
            store.upsert_doc(document).unwrap();
        }
        let readable: BTreeSet<String> = ["default".to_string()].into_iter().collect();
        let options = SearchOptions::default()
            .mode(SearchMode::Hybrid)
            .top_k(10)
            .query_vector(vec![1.0, 0.0]);
        let outcome = store
            .search_scoped("alpha", &options, Some(&readable))
            .unwrap();
        let mut ids: Vec<&str> = outcome.hits.iter().map(|hit| hit.doc_id.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec!["bm25_only", "visible_external"]);
        assert_eq!(outcome.hidden, 1);

        // 查询向量与外部向量正交时，纯 Vector 通道没有候选，也不应把零分外部文档算进 hidden。
        let outcome = store
            .search_scoped(
                "alpha",
                &SearchOptions::default()
                    .mode(SearchMode::Vector)
                    .query_vector(vec![0.0, 1.0]),
                Some(&readable),
            )
            .unwrap();
        assert!(outcome.hits.is_empty());
        assert_eq!(outcome.hidden, 0);
    }

    #[test]
    fn structured_conflicts_extract_named_attributes_without_duplicating_switches() {
        let before = "默认端口 = 8080; retry_limit=3; mode=fast; ratio=50%; endpoint=https://example.com/a; auto_sync=true; 12:30";
        let after = "默认端口 = 9090; retry_limit=5; mode=safe; ratio=75%; endpoint=https://example.com/b; auto_sync=false; 12:45";
        let expected_before = vec![
            "mode=fast".to_string(),
            "ratio=50%".to_string(),
            "retry_limit=3".to_string(),
            "默认端口=8080".to_string(),
        ];
        let expected_after = vec![
            "mode=safe".to_string(),
            "ratio=75%".to_string(),
            "retry_limit=5".to_string(),
            "默认端口=9090".to_string(),
        ];
        let before_attributes = extract_attributes(&text::normalize_text(before));
        let after_attributes = extract_attributes(&text::normalize_text(after));
        assert_eq!(
            before_attributes.iter().cloned().collect::<Vec<_>>(),
            expected_before
        );
        assert_eq!(
            after_attributes.iter().cloned().collect::<Vec<_>>(),
            expected_after
        );
        // URL 里的冒号 / 斜杠、纯数字时间键、布尔开关不会重复成为 Attribute。
        assert!(before_attributes
            .iter()
            .all(|value| !value.starts_with("auto_sync")));
        assert!(before_attributes
            .iter()
            .all(|value| !value.starts_with("endpoint")));
        assert!(before_attributes
            .iter()
            .all(|value| !value.starts_with("12=")));

        let conflicts = detect_structured_conflicts(before, after);
        let attribute = conflicts
            .iter()
            .find(|conflict| conflict.kind == StructuredConflictKind::Attribute)
            .expect("命名属性差异必须出现");
        assert_eq!(attribute.before, expected_before);
        assert_eq!(attribute.after, expected_after);
        let switch = conflicts
            .iter()
            .find(|conflict| conflict.kind == StructuredConflictKind::Switch)
            .expect("布尔赋值仍只报告为 Switch");
        assert_eq!(switch.before, vec!["auto_sync=true".to_string()]);
        assert_eq!(switch.after, vec!["auto_sync=false".to_string()]);
    }

    #[test]
    fn persisted_passage_index_roundtrip_validates_structure_and_checksum() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = KnowledgeStore::new(dir.path(), 5, 0.6, 0.5, 32, None, None).unwrap();
        let document = doc(
            "persisted-index-roundtrip",
            "alpha beta alpha gamma",
            true,
            Provenance::Authored,
        );
        let index = PassageDocIndex::build(&document, 5, 1);
        assert!(index.is_consistent_with(&document, 5, 1));
        store.persist_passage_index(&document, &index).unwrap();
        let path = store.passage_index_path(&document.doc_id);
        assert_eq!(path.parent(), Some(store.passage_index_dir().as_path()));
        assert!(path.exists());
        assert_eq!(
            store.load_persisted_passage_index(&document, 5, 1).unwrap(),
            index
        );
        assert!(store
            .load_persisted_passage_index(&document, 6, 1)
            .is_none());

        let mut bad_range = index.clone();
        bad_range.windows[0].byte_end += 1;
        assert!(!bad_range.is_consistent_with(&document, 5, 1));
        let mut bad_len = index.clone();
        bad_len.windows[0].len += 1;
        assert!(!bad_len.is_consistent_with(&document, 5, 1));
        let mut bad_total = index.clone();
        bad_total.total_len += 1;
        assert!(!bad_total.is_consistent_with(&document, 5, 1));
        let mut zero_frequency = index.clone();
        *zero_frequency.windows[0].tf.values_mut().next().unwrap() = 0;
        assert!(!zero_frequency.is_consistent_with(&document, 5, 1));

        let mut record: PersistedPassageDocIndex =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        record.index_sha256 = "00".repeat(32);
        fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        assert!(store
            .load_persisted_passage_index(&document, 5, 1)
            .is_none());

        store.clear_all().unwrap();
        assert!(!store.passage_index_dir().exists());
    }
}
