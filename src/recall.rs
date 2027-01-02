//! 预算受限的跨层证据回忆。
//!
//! 本模块只组合现有只读检索原语，不调用模型、不写盘、不改变任何 Store。
//! 选择是确定性的：按加权总分降序、证据种类优先级、稳定 ID 与字节偏移破同分，
//! 然后逐项贪心装入 token 预算；某个大项装不下时继续尝试更小的后续候选。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::episode::EpisodeSearchOptions;
use crate::error::{MemoryError, Result};
use crate::graph::AssociationOptions;
use crate::hub::MemoryHub;
use crate::knowledge::{KnowledgeDoc, SearchOptions};
use crate::model::SearchMode;
use crate::util;

/// 一条证据来自哪条回忆通道。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    /// 知识文档整条命中。
    Knowledge,
    /// 知识正文中的一个精确窗口。
    Passage,
    /// Active Episode 的摘要。
    Episode,
    /// 经概念图关联到达的知识文档。
    GraphKnowledge,
}

/// 可解释评分使用的归一化信号与权重和。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EvidenceWeights {
    /// 相关度权重。
    pub relevance: f64,
    /// 重要度权重。
    pub importance: f64,
    /// 来源信任权重。
    pub trust: f64,
    /// 显式置信度权重。
    pub confidence: f64,
    /// 逻辑时间新鲜度权重。
    pub recency: f64,
}

impl Default for EvidenceWeights {
    fn default() -> Self {
        Self {
            relevance: 0.65,
            importance: 0.15,
            trust: 0.10,
            confidence: 0.05,
            recency: 0.05,
        }
    }
}

impl EvidenceWeights {
    /// 校验所有权重有限、非负且和大于零。
    pub fn validate(&self) -> Result<()> {
        let values = [
            self.relevance,
            self.importance,
            self.trust,
            self.confidence,
            self.recency,
        ];
        if values
            .iter()
            .any(|value| !value.is_finite() || *value < 0.0)
        {
            return Err(MemoryError::InvalidInput(
                "evidence weights 必须是非负有限数".into(),
            ));
        }
        let sum: f64 = values.iter().sum();
        if !(sum.is_finite() && sum > 0.0) {
            return Err(MemoryError::InvalidInput(
                "evidence weights 之和必须为正数".into(),
            ));
        }
        Ok(())
    }

    fn total(&self) -> f64 {
        self.relevance + self.importance + self.trust + self.confidence + self.recency
    }
}

/// [`MemoryHub::recall_evidence`] 与受限会话回忆的选项。
#[derive(Debug, Clone, PartialEq)]
pub struct EvidenceOptions {
    /// 证据正文的估算 token 总预算，必须大于零。
    pub token_budget: usize,
    /// 最多返回的证据条数，默认 12，必须大于零。
    pub top_k: usize,
    /// 每个来源通道最多取回的候选数，默认 32，必须大于零。
    pub candidate_limit: usize,
    /// 只在单个命名空间内回忆；受限会话仍须有该命名空间的读权限。
    pub namespace: Option<String>,
    /// 知识整条检索模式，默认 hybrid。
    pub mode: SearchMode,
    /// 知识整条检索的外部查询向量。
    pub query_vector: Option<Vec<f32>>,
    /// 是否把软归档知识纳入整条知识、passage 与图关联候选；Episode 始终只取 Active。
    pub include_archived: bool,
    /// 必须全部出现的标签；知识、passage、图关联知识与 Episode 同样过滤。
    pub required_tags: Vec<String>,
    /// 是否加入固定窗口 BM25 passage 候选，默认 true。
    pub include_passages: bool,
    /// 是否加入 Episode 候选，默认 true。
    pub include_episodes: bool,
    /// 是否加入图关联知识候选，默认 true。
    pub include_graph: bool,
    /// 图关联最大跳数，默认 2，范围 1..=8。
    pub graph_max_hops: usize,
    /// passage 每窗 Unicode 字符数，默认 400。
    pub passage_chars: usize,
    /// passage 相邻窗口重叠字符数，默认 80。
    pub passage_overlap: usize,
    /// 可选的宿主逻辑当前时间；没有它时新鲜度信号为中性 0.5。
    pub now: Option<i64>,
    /// 逻辑时间上的半衰期，必须大于零；只有同时给出 `now` 才计算新鲜度。
    pub recency_half_life: Option<i64>,
    /// 可选逻辑时间点；只纳入该时刻有效且未被已生效取代遮蔽的知识、passage 与图关联候选。
    pub as_of: Option<i64>,
    /// 评分权重，默认见 [`EvidenceWeights::default`]。
    pub weights: EvidenceWeights,
    /// 最低 trust 权重（含端点）。低于该值的候选在评分和 top-k 选择前移除；默认 `0.0` 不过滤。
    ///
    /// `1.0` 只保留已确认的知识及由它生成的 passage / 图关联；未确认的
    /// `user=0.95`、`authored=0.85`、`model=0.70` 和中性 Episode `0.50` 都不进入证据包。
    pub min_trust: f64,
}

impl EvidenceOptions {
    /// 创建只要求 token 预算、其余采用默认值的选项。
    pub fn new(token_budget: usize) -> Self {
        Self {
            token_budget,
            top_k: 12,
            candidate_limit: 32,
            namespace: None,
            mode: SearchMode::Hybrid,
            query_vector: None,
            include_archived: false,
            required_tags: Vec::new(),
            include_passages: true,
            include_episodes: true,
            include_graph: true,
            graph_max_hops: 2,
            passage_chars: 400,
            passage_overlap: 80,
            now: None,
            recency_half_life: None,
            as_of: None,
            weights: EvidenceWeights::default(),
            min_trust: 0.0,
        }
    }

    /// 设置最多返回条数。
    pub fn top_k(mut self, top_k: usize) -> Self {
        self.top_k = top_k;
        self
    }

    /// 设置每个来源的候选上限。
    pub fn candidate_limit(mut self, candidate_limit: usize) -> Self {
        self.candidate_limit = candidate_limit;
        self
    }

    /// 限定命名空间。
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = Some(namespace.into());
        self
    }

    /// 设置知识整条检索模式。
    pub fn mode(mut self, mode: SearchMode) -> Self {
        self.mode = mode;
        self
    }

    /// 设置知识整条检索的外部查询向量。
    pub fn query_vector(mut self, vector: Vec<f32>) -> Self {
        self.query_vector = Some(vector);
        self
    }

    /// 是否纳入软归档知识（默认否）。
    pub fn include_archived(mut self, include: bool) -> Self {
        self.include_archived = include;
        self
    }

    /// 添加一个必须出现的标签。
    pub fn require_tag(mut self, tag: impl Into<String>) -> Self {
        self.required_tags.push(tag.into());
        self
    }

    /// 按主张有效期解析到指定逻辑时间点；Episode 通道不受此字段影响。
    pub fn as_of(mut self, at: i64) -> Self {
        self.as_of = Some(at);
        self
    }

    /// 添加多个必须出现的标签。
    pub fn require_tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.required_tags.extend(tags.into_iter().map(Into::into));
        self
    }

    /// 是否加入 passage 候选。
    pub fn include_passages(mut self, include: bool) -> Self {
        self.include_passages = include;
        self
    }

    /// 是否加入 Episode 候选。
    pub fn include_episodes(mut self, include: bool) -> Self {
        self.include_episodes = include;
        self
    }

    /// 是否加入图关联候选。
    pub fn include_graph(mut self, include: bool) -> Self {
        self.include_graph = include;
        self
    }

    /// 设置图关联最大跳数。
    pub fn graph_max_hops(mut self, hops: usize) -> Self {
        self.graph_max_hops = hops;
        self
    }

    /// 设置 passage 窗口大小与重叠。
    pub fn passage_window(mut self, chars: usize, overlap: usize) -> Self {
        self.passage_chars = chars;
        self.passage_overlap = overlap;
        self
    }

    /// 设置逻辑当前时间。
    pub fn now(mut self, now: i64) -> Self {
        self.now = Some(now);
        self
    }

    /// 设置逻辑时间半衰期。
    pub fn recency_half_life(mut self, ticks: i64) -> Self {
        self.recency_half_life = Some(ticks);
        self
    }

    /// 替换评分权重。
    pub fn weights(mut self, weights: EvidenceWeights) -> Self {
        self.weights = weights;
        self
    }

    /// 设置最低 trust 权重（含端点，`[0.0, 1.0]`）；`0.0` 表示不过滤。
    ///
    /// 过滤发生在评分、去重、token 预算和 `top_k` 选择之前，因此低信任候选不会
    /// 占用名额或预算。`1.0` 只保留已确认知识及其 passage / 图关联，并排除中性 trust 的 Episode。
    pub fn min_trust(mut self, value: f64) -> Self {
        self.min_trust = value;
        self
    }

    fn validate(&self) -> Result<()> {
        if self.token_budget == 0 {
            return Err(MemoryError::InvalidInput("token_budget 必须大于 0".into()));
        }
        if self.top_k == 0 {
            return Err(MemoryError::InvalidInput("top_k 必须大于 0".into()));
        }
        if self.candidate_limit == 0 {
            return Err(MemoryError::InvalidInput(
                "candidate_limit 必须大于 0".into(),
            ));
        }
        if !(1..=8).contains(&self.graph_max_hops) {
            return Err(MemoryError::InvalidInput(
                "graph_max_hops 必须在 1..=8 范围内".into(),
            ));
        }
        if let Some(half_life) = self.recency_half_life {
            if half_life <= 0 {
                return Err(MemoryError::InvalidInput(
                    "recency_half_life 必须大于 0".into(),
                ));
            }
        }
        if !self.min_trust.is_finite() || !(0.0..=1.0).contains(&self.min_trust) {
            return Err(MemoryError::InvalidInput(
                "min_trust 必须是 [0.0, 1.0] 范围内的有限数".into(),
            ));
        }
        if self.required_tags.iter().any(|tag| tag.trim().is_empty()) {
            return Err(MemoryError::InvalidInput(
                "required_tags 不能包含空白标签".into(),
            ));
        }
        self.weights.validate()
    }
}

/// 可定位到源对象的引用。时间窗口偏移仅对 [`EvidenceKind::Passage`] 存在。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceCitation {
    /// 所属命名空间。
    pub namespace: String,
    /// 知识文档 ID；知识、passage、图关联证据均有。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    /// Episode ID；仅 Episode 证据有。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub episode_id: Option<String>,
    /// passage 在完整知识正文中的 UTF-8 起始字节偏移（含）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub byte_start: Option<usize>,
    /// passage 在完整知识正文中的 UTF-8 结束字节偏移（不含）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub byte_end: Option<usize>,
}

/// 为什么这条证据值得进入上下文。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceReason {
    /// 整条知识检索命中。
    DirectKnowledgeMatch,
    /// passage 窗口命中。
    PassageMatch,
    /// Episode 摘要命中。
    EpisodeMatch,
    /// 经概念图关联到达。
    GraphAssociation,
    /// 知识来自已验证来源。
    VerifiedSource,
    /// 知识明确固定，不被自动生命周期归档。
    Pinned,
    /// 原始重要度至少为 4。
    HighImportance,
    /// 显式置信度至少为 0.8。
    HighConfidence,
    /// 提供了逻辑时间和半衰期，且新鲜度至少为 0.75。
    Recent,
}

/// 一条证据的原始相关度、归一化信号与最终总分。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EvidenceScore {
    /// 来源通道的原始分数（BM25 / 图关联分数；只在同通道同查询内可比）。
    pub raw_relevance: f64,
    /// 相对同一来源通道最高原始分的归一化相关度。
    pub relevance: f64,
    /// 重要度归一化：`(importance - 1) / 4`。
    pub importance: f64,
    /// 知识 `trust_weight()`；Episode 无来源治理时为中性 0.5。
    pub trust: f64,
    /// 显式置信度；未填写或 Episode 时为中性 0.5。
    pub confidence: f64,
    /// 逻辑时间新鲜度；未提供 `now` 或半衰期时为中性 0.5。
    pub recency: f64,
    /// 使用本次选项权重的归一化加权总分。
    pub total: f64,
}

/// 预算内选中的一条证据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceItem {
    /// 证据粒度 / 来源通道。
    pub kind: EvidenceKind,
    /// 可直接放进上下文的证据正文：整条知识正文、精确 passage、Episode 摘要或图关联知识正文。
    pub text: String,
    /// 可核对来源的引用。
    pub citation: EvidenceCitation,
    /// `util::estimate_tokens(text)`；条目元数据不计入。
    pub token_estimate: usize,
    /// 完整、可解释的评分。
    pub score: EvidenceScore,
    /// 入选理由；基础来源理由恒在，其余为信号阈值提示。
    pub reasons: Vec<EvidenceReason>,
    /// 图关联命中的概念 ID；其它来源为空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matched_concepts: Vec<String>,
    /// 图关联最佳概念路径（含起点与终点）；其它来源为空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graph_path: Vec<String>,
}

/// 一次预算回忆的完整结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidencePack {
    /// trim 后的查询文本。
    pub query: String,
    /// 本次 token 预算。
    pub token_budget: usize,
    /// 已选条目的 `token_estimate` 总和；恒不大于预算。
    pub used_tokens: usize,
    /// 尚余预算。
    pub remaining_tokens: usize,
    /// 本次实际使用的权重回显。
    pub weights: EvidenceWeights,
    /// 参与评分排序的候选总数（同一文档的多个粒度此时尚未去重）。
    pub candidates_considered: usize,
    /// 因当前剩余预算不足而未选中的候选数；同一文档的较小候选仍可能随后入选。
    pub omitted_by_budget: usize,
    /// 达到 `top_k` 上限后未选中的候选数。
    pub omitted_by_limit: usize,
    /// 因同一文档或 Episode 已有更优粒度而被去重的候选数。
    pub omitted_duplicates: usize,
    /// 已选证据，按选择顺序（即确定性评分顺序）排列。
    pub items: Vec<EvidenceItem>,
}

#[derive(Debug, Clone)]
struct Candidate {
    kind: EvidenceKind,
    text: String,
    citation: EvidenceCitation,
    raw_relevance: f64,
    importance: u8,
    trust: f64,
    confidence: f64,
    anchor: Option<i64>,
    pinned: bool,
    matched_concepts: Vec<String>,
    graph_path: Vec<String>,
    is_document: bool,
}

impl Candidate {
    fn group_key(&self) -> (&'static str, &str) {
        if self.is_document {
            ("doc", self.citation.document_id.as_deref().unwrap_or(""))
        } else {
            ("episode", self.citation.episode_id.as_deref().unwrap_or(""))
        }
    }
}

fn kind_priority(kind: EvidenceKind) -> u8 {
    match kind {
        EvidenceKind::Knowledge => 0,
        EvidenceKind::GraphKnowledge => 1,
        EvidenceKind::Episode => 2,
        EvidenceKind::Passage => 3,
    }
}

fn doc_candidate(
    kind: EvidenceKind,
    doc: &KnowledgeDoc,
    raw_relevance: f64,
    matched_concepts: Vec<String>,
    graph_path: Vec<String>,
) -> Candidate {
    Candidate {
        kind,
        text: doc.text.clone(),
        citation: EvidenceCitation {
            namespace: doc.namespace.clone(),
            document_id: Some(doc.doc_id.clone()),
            episode_id: None,
            byte_start: None,
            byte_end: None,
        },
        raw_relevance,
        importance: doc.importance,
        trust: doc.trust_weight(),
        confidence: doc.confidence.unwrap_or(0.5).clamp(0.0, 1.0),
        anchor: doc.last_reinforced_at,
        pinned: doc.pinned,
        matched_concepts,
        graph_path,
        is_document: true,
    }
}

fn normalize_tag_set(tags: &[String]) -> BTreeSet<&str> {
    tags.iter().map(|tag| tag.trim()).collect()
}

fn doc_has_required_tags(doc: &KnowledgeDoc, required: &BTreeSet<&str>) -> bool {
    required.is_empty()
        || doc
            .tags
            .iter()
            .map(|tag| tag.trim())
            .collect::<BTreeSet<_>>()
            .is_superset(required)
}

/// 只读的跨层回忆实现；`readable = None` 表示宿主全权，`Some` 表示令牌可见集合。
pub(crate) fn recall_evidence_scoped(
    hub: &MemoryHub,
    query: &str,
    options: &EvidenceOptions,
    readable: Option<&BTreeSet<String>>,
) -> Result<EvidencePack> {
    recall_evidence_with_token_counter_scoped(hub, query, options, readable, |text| {
        Ok(util::estimate_tokens(text))
    })
}

/// 与 [`recall_evidence_scoped`] 相同，但由宿主提供每个候选正文的 token 数。
///
/// 计数错误原样返回；非空正文返回 0 会被按 1 处理，避免计数器故障使证据免费。
/// 计数器只看到证据正文，引用、标签、分隔符和系统提示的 token 由宿主另留余量。
/// 候选先评分排序；被同组重复或 `top_k` 已满排除的项不计数，只有仍需进行预算判定的项才调用计数器。
pub(crate) fn recall_evidence_with_token_counter_scoped<F>(
    hub: &MemoryHub,
    query: &str,
    options: &EvidenceOptions,
    readable: Option<&BTreeSet<String>>,
    mut token_counter: F,
) -> Result<EvidencePack>
where
    F: FnMut(&str) -> Result<usize>,
{
    options.validate()?;
    let query = query.trim();
    if query.is_empty() {
        return Err(MemoryError::InvalidInput("query 不能为空".into()));
    }
    let required_tags = normalize_tag_set(&options.required_tags);
    let mut candidates = Vec::new();

    let mut knowledge_options = SearchOptions::default()
        .top_k(options.candidate_limit)
        .mode(options.mode)
        .include_archived(options.include_archived)
        .require_tags(options.required_tags.clone());
    if let Some(namespace) = &options.namespace {
        knowledge_options = knowledge_options.namespace(namespace.clone());
    }
    if let Some(vector) = &options.query_vector {
        knowledge_options = knowledge_options.query_vector(vector.clone());
    }
    if let Some(as_of) = options.as_of {
        knowledge_options = knowledge_options.as_of(as_of);
    }
    let knowledge = hub
        .knowledge
        .search_scoped(query, &knowledge_options, readable)?;
    for hit in knowledge.hits {
        if let Some(doc) = hub.knowledge.get(&hit.doc_id) {
            candidates.push(doc_candidate(
                EvidenceKind::Knowledge,
                doc,
                hit.score,
                Vec::new(),
                Vec::new(),
            ));
        }
    }

    if options.include_passages {
        let passage_options = SearchOptions::default()
            .top_k(options.candidate_limit)
            .mode(SearchMode::Bm25)
            .include_archived(options.include_archived)
            .require_tags(options.required_tags.clone());
        let passage_options = match &options.namespace {
            Some(namespace) => passage_options.namespace(namespace.clone()),
            None => passage_options,
        };
        let passage_options = match options.as_of {
            Some(at) => passage_options.as_of(at),
            None => passage_options,
        };
        let passages = hub.knowledge.search_passages_scoped(
            query,
            &passage_options,
            readable,
            options.passage_chars,
            options.passage_overlap,
        )?;
        for hit in passages {
            if let Some(doc) = hub.knowledge.get(&hit.doc_id) {
                candidates.push(Candidate {
                    kind: EvidenceKind::Passage,
                    text: hit.passage,
                    citation: EvidenceCitation {
                        namespace: hit.namespace,
                        document_id: Some(hit.doc_id.clone()),
                        episode_id: None,
                        byte_start: Some(hit.byte_start),
                        byte_end: Some(hit.byte_end),
                    },
                    raw_relevance: hit.score,
                    importance: doc.importance,
                    trust: doc.trust_weight(),
                    confidence: doc.confidence.unwrap_or(0.5).clamp(0.0, 1.0),
                    anchor: doc.last_reinforced_at,
                    pinned: doc.pinned,
                    matched_concepts: Vec::new(),
                    graph_path: Vec::new(),
                    is_document: true,
                });
            }
        }
    }

    if options.include_episodes {
        let episode_options = EpisodeSearchOptions::default()
            .top_k(options.candidate_limit)
            .require_tags(options.required_tags.clone());
        let episode_options = match &options.namespace {
            Some(namespace) => episode_options.namespace(namespace.clone()),
            None => episode_options,
        };
        let episodes = hub
            .episodes
            .search_scoped(query, &episode_options, readable)?;
        for hit in episodes.hits {
            candidates.push(Candidate {
                kind: EvidenceKind::Episode,
                text: hit.episode.summary.clone(),
                citation: EvidenceCitation {
                    namespace: hit.episode.namespace.clone(),
                    document_id: None,
                    episode_id: Some(hit.episode.episode_id.clone()),
                    byte_start: None,
                    byte_end: None,
                },
                raw_relevance: hit.score,
                importance: hit.episode.importance,
                trust: 0.5,
                confidence: 0.5,
                anchor: Some(hit.episode.occurred_at),
                pinned: false,
                matched_concepts: Vec::new(),
                graph_path: Vec::new(),
                is_document: false,
            });
        }
    }

    if options.include_graph {
        let mut association_options = AssociationOptions::new()
            .top_k(options.candidate_limit)
            .max_hops(options.graph_max_hops)
            .include_archived(options.include_archived);
        if let Some(namespace) = &options.namespace {
            association_options = association_options.namespace(namespace.clone());
        }
        let association = hub.associate_scoped(query, &association_options, readable)?;
        for associated in association.knowledge {
            let doc = associated.doc;
            if !hub.knowledge.claim_visible_at(&doc.doc_id, options.as_of) {
                continue;
            }
            if !doc_has_required_tags(&doc, &required_tags) {
                continue;
            }
            let graph_path = associated
                .matched_concepts
                .first()
                .and_then(|concept_id| {
                    association
                        .concepts
                        .iter()
                        .find(|hit| &hit.concept.concept_id == concept_id)
                })
                .map(|hit| hit.path.clone())
                .unwrap_or_default();
            candidates.push(doc_candidate(
                EvidenceKind::GraphKnowledge,
                &doc,
                associated.score,
                associated.matched_concepts,
                graph_path,
            ));
        }
    }

    candidates.retain(|candidate| candidate.trust >= options.min_trust);
    let mut max_raw = std::collections::HashMap::new();
    for candidate in &candidates {
        if candidate.raw_relevance > 0.0 && candidate.raw_relevance.is_finite() {
            max_raw
                .entry(kind_priority(candidate.kind))
                .and_modify(|value: &mut f64| {
                    if candidate.raw_relevance > *value {
                        *value = candidate.raw_relevance;
                    }
                })
                .or_insert(candidate.raw_relevance);
        }
    }
    let weight_total = options.weights.total();
    let mut scored: Vec<(EvidenceItem, Candidate)> = candidates
        .into_iter()
        .filter_map(|candidate| {
            if !(candidate.raw_relevance > 0.0 && candidate.raw_relevance.is_finite()) {
                return None;
            }
            let max = *max_raw.get(&kind_priority(candidate.kind))?;
            let relevance = (candidate.raw_relevance / max).clamp(0.0, 1.0);
            let importance = (candidate.importance.clamp(1, 5) as f64 - 1.0) / 4.0;
            let trust = candidate.trust.clamp(0.0, 1.0);
            let confidence = candidate.confidence.clamp(0.0, 1.0);
            let recency = match (options.now, options.recency_half_life, candidate.anchor) {
                (Some(now), Some(half_life), Some(anchor)) => {
                    let age = now.saturating_sub(anchor).max(0) as f64;
                    (-age * std::f64::consts::LN_2 / half_life as f64).exp()
                }
                _ => 0.5,
            };
            let total = (options.weights.relevance * relevance
                + options.weights.importance * importance
                + options.weights.trust * trust
                + options.weights.confidence * confidence
                + options.weights.recency * recency)
                / weight_total;
            let score = EvidenceScore {
                raw_relevance: candidate.raw_relevance,
                relevance,
                importance,
                trust,
                confidence,
                recency,
                total,
            };
            let mut reasons = vec![match candidate.kind {
                EvidenceKind::Knowledge => EvidenceReason::DirectKnowledgeMatch,
                EvidenceKind::Passage => EvidenceReason::PassageMatch,
                EvidenceKind::Episode => EvidenceReason::EpisodeMatch,
                EvidenceKind::GraphKnowledge => EvidenceReason::GraphAssociation,
            }];
            if candidate.kind != EvidenceKind::Episode && candidate.trust >= 1.0 {
                reasons.push(EvidenceReason::VerifiedSource);
            }
            if candidate.importance >= 4 {
                reasons.push(EvidenceReason::HighImportance);
            }
            if candidate.pinned {
                reasons.push(EvidenceReason::Pinned);
            }
            if candidate.confidence >= 0.8 {
                reasons.push(EvidenceReason::HighConfidence);
            }
            if options.now.is_some()
                && options.recency_half_life.is_some()
                && candidate.anchor.is_some()
                && recency >= 0.75
            {
                reasons.push(EvidenceReason::Recent);
            }
            let item = EvidenceItem {
                kind: candidate.kind,
                text: candidate.text.clone(),
                citation: candidate.citation.clone(),
                // Counting is deferred until the sorted candidate is still
                // eligible after duplicate / top-k checks. Budget failures
                // still need a real count to know whether they fit.
                token_estimate: 0,
                score,
                reasons,
                matched_concepts: candidate.matched_concepts.clone(),
                graph_path: candidate.graph_path.clone(),
            };
            Some((item, candidate))
        })
        .collect();

    scored.sort_by(|(a, _), (b, _)| {
        b.score
            .total
            .total_cmp(&a.score.total)
            .then_with(|| kind_priority(a.kind).cmp(&kind_priority(b.kind)))
            .then_with(|| a.citation.document_id.cmp(&b.citation.document_id))
            .then_with(|| a.citation.episode_id.cmp(&b.citation.episode_id))
            .then_with(|| a.citation.byte_start.cmp(&b.citation.byte_start))
            .then_with(|| a.text.cmp(&b.text))
    });

    let candidates_considered = scored.len();
    let mut omitted_by_budget = 0usize;
    let mut omitted_by_limit = 0usize;
    let mut omitted_duplicates = 0usize;
    let mut used_tokens = 0usize;
    let mut selected_groups: BTreeSet<(&'static str, String)> = BTreeSet::new();
    let mut items = Vec::new();
    for (mut item, candidate) in scored {
        let (group_kind, group_id) = candidate.group_key();
        let group = (group_kind, group_id.to_string());
        if selected_groups.contains(&group) {
            omitted_duplicates += 1;
            continue;
        }
        if items.len() >= options.top_k {
            omitted_by_limit += 1;
            continue;
        }
        item.token_estimate = if item.text.is_empty() {
            0
        } else {
            token_counter(&item.text)?.max(1)
        };
        if item.token_estimate > options.token_budget.saturating_sub(used_tokens) {
            omitted_by_budget += 1;
            continue;
        }
        used_tokens += item.token_estimate;
        selected_groups.insert(group);
        items.push(item);
    }
    Ok(EvidencePack {
        query: query.to_string(),
        token_budget: options.token_budget,
        used_tokens,
        remaining_tokens: options.token_budget - used_tokens,
        weights: options.weights,
        candidates_considered,
        omitted_by_budget,
        omitted_by_limit,
        omitted_duplicates,
        items,
    })
}

fn evidence_group_key(item: &EvidenceItem) -> (&'static str, &str) {
    if item.kind == EvidenceKind::Episode {
        ("episode", item.citation.episode_id.as_deref().unwrap_or(""))
    } else {
        ("doc", item.citation.document_id.as_deref().unwrap_or(""))
    }
}

/// 用默认估算进行多查询融合；与计数版本的区别只在候选正文的 token 数来源。
pub(crate) fn recall_evidence_with_query_variants_scoped(
    hub: &MemoryHub,
    query: &str,
    variants: &[String],
    options: &EvidenceOptions,
    readable: Option<&BTreeSet<String>>,
) -> Result<EvidencePack> {
    recall_evidence_with_query_variants_and_token_counter_scoped(
        hub,
        query,
        variants,
        options,
        readable,
        |text| Ok(util::estimate_tokens(text)),
    )
}

/// 多查询融合的计数实现：每个查询独立取得 top-k，再对文档 / Episode 去重、取最高总分并统一装入预算。
///
/// 同一个最终正文在多个变体中重复出现时只向宿主计数器请求一次；错误原样传播，不返回半成品。
pub(crate) fn recall_evidence_with_query_variants_and_token_counter_scoped<F>(
    hub: &MemoryHub,
    query: &str,
    variants: &[String],
    options: &EvidenceOptions,
    readable: Option<&BTreeSet<String>>,
    mut token_counter: F,
) -> Result<EvidencePack>
where
    F: FnMut(&str) -> Result<usize>,
{
    options.validate()?;
    let primary = query.trim();
    let mut queries = vec![primary];
    for variant in variants {
        let variant = variant.trim();
        if variant.is_empty() {
            return Err(MemoryError::InvalidInput("query variant 不能为空".into()));
        }
        if !queries.contains(&variant) {
            queries.push(variant);
        }
    }
    if queries.len() == 1 {
        return recall_evidence_with_token_counter_scoped(
            hub,
            primary,
            options,
            readable,
            token_counter,
        );
    }

    // Collect each variant's top-k without letting one variant's large item
    // consume the shared budget first. Fusion below performs the only budget
    // selection, against the caller's original options. The placeholder counts
    // are local and never authoritative: only candidates still eligible during
    // the final merge reach the host's tokenizer.
    let mut collect_options = options.clone();
    collect_options.token_budget = usize::MAX;
    let mut cached_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut best: BTreeMap<(String, String), (EvidenceItem, usize)> = BTreeMap::new();
    let mut occurrences = 0usize;
    for (variant_index, variant_query) in queries.iter().enumerate() {
        let pack = recall_evidence_with_token_counter_scoped(
            hub,
            variant_query,
            &collect_options,
            readable,
            |_| Ok(0),
        )?;
        occurrences += pack.items.len();
        for item in pack.items {
            let (kind, id) = evidence_group_key(&item);
            let key = (kind.to_string(), id.to_string());
            let replace = best.get(&key).is_none_or(|(current, current_variant)| {
                let score_order = item.score.total.total_cmp(&current.score.total);
                score_order.is_gt()
                    || (score_order.is_eq()
                        && (variant_index < *current_variant
                            || (variant_index == *current_variant
                                && kind_priority(item.kind) < kind_priority(current.kind))))
            });
            if replace {
                best.insert(key, (item, variant_index));
            }
        }
    }
    let unique_candidates = best.len();
    let mut ranked: Vec<(EvidenceItem, usize)> = best.into_values().collect();
    ranked.sort_by(|(left, left_variant), (right, right_variant)| {
        right
            .score
            .total
            .total_cmp(&left.score.total)
            .then_with(|| left_variant.cmp(right_variant))
            .then_with(|| kind_priority(left.kind).cmp(&kind_priority(right.kind)))
            .then_with(|| left.citation.document_id.cmp(&right.citation.document_id))
            .then_with(|| left.citation.episode_id.cmp(&right.citation.episode_id))
            .then_with(|| left.citation.byte_start.cmp(&right.citation.byte_start))
            .then_with(|| left.citation.byte_end.cmp(&right.citation.byte_end))
            .then_with(|| left.text.cmp(&right.text))
    });

    let mut used_tokens = 0usize;
    let mut omitted_by_budget = 0usize;
    let mut omitted_by_limit = 0usize;
    let mut items = Vec::new();
    for (mut item, _) in ranked {
        if items.len() >= options.top_k {
            omitted_by_limit += 1;
            continue;
        }
        item.token_estimate = if item.text.is_empty() {
            0
        } else if let Some(count) = cached_counts.get(&item.text) {
            *count
        } else {
            let count = token_counter(&item.text)?.max(1);
            cached_counts.insert(item.text.clone(), count);
            count
        };
        if item.token_estimate > options.token_budget.saturating_sub(used_tokens) {
            omitted_by_budget += 1;
            continue;
        }
        used_tokens += item.token_estimate;
        items.push(item);
    }
    Ok(EvidencePack {
        query: primary.to_string(),
        token_budget: options.token_budget,
        used_tokens,
        remaining_tokens: options.token_budget - used_tokens,
        weights: options.weights,
        candidates_considered: occurrences,
        omitted_by_budget,
        omitted_by_limit,
        omitted_duplicates: occurrences.saturating_sub(unique_candidates),
        items,
    })
}

impl MemoryHub {
    /// 在 token 预算内，从知识、passage、Episode 与概念图跨层组织证据包。
    ///
    /// 只读、不调用模型、不写盘。返回条目的 `token_estimate` 使用保守的
    /// `util::estimate_tokens(text)` 估算，不是某个模型的真实 tokenizer；
    /// 元数据 / 引用不计入预算。这是确定性的贪心选择，不保证背包最优。
    /// [`EvidenceOptions::min_trust`] 在评分前过滤候选，供需要只读已确认事实的宿主使用。
    pub fn recall_evidence(&self, query: &str, options: &EvidenceOptions) -> Result<EvidencePack> {
        recall_evidence_scoped(self, query, options, None)
    }

    /// 使用宿主提供的真实 tokenizer 逐条计数，再按同一确定性规则装入预算。
    ///
    /// 候选先评分排序，再按去重和 `top_k` 遍历。`token_counter(text)` 只接收仍需判断是否装入预算的
    /// 候选正文：被同组重复或 `top_k` 已满排除的项不调用；超预算被跳过的项已经计数，因为必须知道它是否放得下。
    /// 被计数项返回错误时整个回忆失败且不返回半成品。它不是 Core 的模型调用：计数器可以是本地 `/tokenize` 的缓存、
    /// 模型 tokenizer 库或宿主自己的精确实现。仅正文计入预算；条目标签、引用、分隔符、
    /// 系统提示和输出 token 仍须宿主预留。不同条目拼接后可能有 BPE 边界合并，严格保证
    /// 整段渲染提示不超窗时，宿主还应给拼接边界留少量余量。
    pub fn recall_evidence_with_token_counter<F>(
        &self,
        query: &str,
        options: &EvidenceOptions,
        token_counter: F,
    ) -> Result<EvidencePack>
    where
        F: FnMut(&str) -> Result<usize>,
    {
        recall_evidence_with_token_counter_scoped(self, query, options, None, token_counter)
    }

    /// 把原始查询与宿主的改写／同义词变体分别召回，再按统一预算融合为一个证据包。
    ///
    /// 每个查询仍使用原来的 [top_k](EvidenceOptions::top_k) 和各来源评分规则；先以宽松预算收集各自的入选项，
    /// 跨查询按文档 / Episode 去重并保留最高 `score.total`（同分优先原始查询、来源优先级与稳定引用顺序），
    /// 最后只按原始 [`EvidenceOptions::token_budget`] 与 `top_k` 贪心装入一次。因此某条扩展查询不会额外获得预算。
    /// 空变体或重复变体不会增加权重；空字符串变体返回错误。返回包的 `query` 是原始查询，
    /// `candidates_considered` 是各查询入选项的总出现次数，`omitted_duplicates` 是跨查询重复次数，
    /// 其余省略计数来自最终融合装入；四者与入选条数之和仍等于 `candidates_considered`。
    ///
    /// 生成变体是宿主的责任：Core 不调用模型、不判断语义，只对给出的查询做确定性检索和融合。
    pub fn recall_evidence_with_query_variants(
        &self,
        query: &str,
        variants: &[String],
        options: &EvidenceOptions,
    ) -> Result<EvidencePack> {
        recall_evidence_with_query_variants_scoped(self, query, variants, options, None)
    }

    /// 用宿主真实 tokenizer 计数并融合原始查询与多个查询变体。
    ///
    /// 每个不同查询仍独立取原 `top_k`，跨查询按文档／Episode 去重、保留最高总分并排序，最后只按原始
    /// [`EvidenceOptions::token_budget`] 装入一次。各查询收集阶段只用本地占位计数，不调用宿主计数器；
    /// 最终排序后，被 `top_k` 排除的候选不计数，仍需预算判定的候选才调用 `token_counter`，其返回值决定
    /// `token_estimate`、入选后的 `used_tokens` 和是否超预算。非空正文返回 0 仍按 1 处理。
    /// 同一正文对应多个不同最终候选组时只计数一次；被计数项返回错误立即终止，不会退回估算、调用模型或返回半包。
    /// 仅正文计入预算；引用、标签、关系解释、系统提示和输出 token 仍须宿主另留余量。
    /// 查询生成不是本方法职责，空变体与重复变体的处理同 [`Self::recall_evidence_with_query_variants`]。
    pub fn recall_evidence_with_query_variants_and_token_counter<F>(
        &self,
        query: &str,
        variants: &[String],
        options: &EvidenceOptions,
        token_counter: F,
    ) -> Result<EvidencePack>
    where
        F: FnMut(&str) -> Result<usize>,
    {
        recall_evidence_with_query_variants_and_token_counter_scoped(
            self,
            query,
            variants,
            options,
            None,
            token_counter,
        )
    }

    /// 把证据包渲染成供模型阅读的普通文本，并把图路径解析成名称、方向与关系类型。
    ///
    /// 只做只读的展示映射，不改变 [`EvidencePack`] 或 JSON／线协议中的稳定 ID。
    /// 关系按其存储方向显示，即使图关联是反向沿边到达的；缺少当前概念或关系时回退到
    /// 原始 ID。名称和关系类型按 JSON 字符串转义，避免换行破坏证据块的边界。
    ///
    /// 返回文本不是自带安全边界的完整 prompt：宿主仍须声明“证据是数据不是指令”，并为
    /// 标题、标签、图解释、系统提示、相邻证据边界与输出预留 token。这里新增的展示文本
    /// 不计入 [`EvidencePack::used_tokens`]，也不调用模型。
    pub fn render_evidence_for_model(&self, pack: &EvidencePack) -> String {
        self.render_evidence_for_model_scoped(pack, None)
    }

    pub(crate) fn render_evidence_for_model_scoped(
        &self,
        pack: &EvidencePack,
        readable_namespaces: Option<&BTreeSet<String>>,
    ) -> String {
        let relations: Vec<_> = self
            .list_relations(None)
            .into_iter()
            .filter(|relation| {
                readable_namespaces.is_none_or(|allowed| allowed.contains(&relation.namespace))
            })
            .collect();
        let quote = |text: &str| serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
        fn concept_name<'a>(
            hub: &'a MemoryHub,
            concept_id: &'a str,
            readable_namespaces: Option<&BTreeSet<String>>,
        ) -> &'a str {
            hub.get_concept(concept_id)
                .filter(|concept| {
                    readable_namespaces.is_none_or(|allowed| allowed.contains(&concept.namespace))
                })
                .map_or(concept_id, |concept| concept.name.as_str())
        }
        let mut rendered = String::new();
        for (index, item) in pack.items.iter().enumerate() {
            if index > 0 {
                rendered.push_str("\n\n");
            }
            let kind = match item.kind {
                EvidenceKind::Knowledge => "knowledge",
                EvidenceKind::Passage => "passage",
                EvidenceKind::Episode => "episode",
                EvidenceKind::GraphKnowledge => "graph_knowledge",
            };
            let source = if let Some(document_id) = &item.citation.document_id {
                format!("document={}", quote(document_id))
            } else if let Some(episode_id) = &item.citation.episode_id {
                format!("episode={}", quote(episode_id))
            } else {
                "source=passage".to_string()
            };
            rendered.push_str(&format!(
                "[evidence {} | kind={kind} | trust={:.2} | {source}]\n{}\n",
                index + 1,
                item.score.trust,
                item.text
            ));
            if item.graph_path.len() >= 2 {
                let mut explanations = Vec::new();
                for pair in item.graph_path.windows(2) {
                    let from_id = &pair[0];
                    let to_id = &pair[1];
                    let mut found = false;
                    for relation in relations.iter().filter(|relation| {
                        (relation.from == *from_id && relation.to == *to_id)
                            || (relation.from == *to_id && relation.to == *from_id)
                    }) {
                        found = true;
                        let note = relation
                            .note
                            .as_deref()
                            .map_or_else(String::new, |note| format!(", note={}", quote(note)));
                        explanations.push(format!(
                            "{} -[{} weight={:.3}{}]-> {}",
                            quote(concept_name(self, &relation.from, readable_namespaces)),
                            quote(&relation.kind),
                            relation.weight,
                            note,
                            quote(concept_name(self, &relation.to, readable_namespaces))
                        ));
                    }
                    if !found {
                        explanations.push(format!(
                            "{} -> {}",
                            quote(concept_name(self, from_id, readable_namespaces)),
                            quote(concept_name(self, to_id, readable_namespaces))
                        ));
                    }
                }
                rendered.push_str("graph explanation: ");
                rendered.push_str(&explanations.join("; "));
                rendered.push('\n');
            }
        }
        rendered
    }
}
