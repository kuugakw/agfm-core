//! 通用概念关系图：概念节点、有类型 / 权重的有向边，以及有界多跳联想。
//!
//! 概念属于某个命名空间（与知识、Episode 共用保护域）。知识文档通过 `concepts: Vec<String>`
//! 引用概念；关联检索沿关系做双向遍历、按路径分数返回概念与最终知识（带最佳路径解释）。
//! 本层只保存宿主显式给出的概念与关系，不自动抽取实体、不调用 LLM 发现关系。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::access::validate_namespace_name;
use crate::error::{MemoryError, Result};
use crate::lifecycle::LifecycleStatus;
use crate::text;
use crate::util;

const GRAPH_DIR: &str = "graph";
const GRAPH_FILE: &str = "graph.json";
const GRAPH_FORMAT: &str = "agfm-concept-graph";
const GRAPH_VERSION: u32 = 1;

fn default_namespace() -> String {
    crate::access::DEFAULT_NAMESPACE.to_string()
}

/// 图谱中的一个概念节点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Concept {
    /// 稳定 ID；关系端点与知识文档的 `concepts` 引用它；全 workspace 唯一。
    pub concept_id: String,
    /// 所属命名空间；默认 `default`。概念只能在自己的命名空间里被联想 / 引用。
    #[serde(default = "default_namespace")]
    pub namespace: String,
    /// 主名称（也用作文本种子匹配）。
    pub name: String,
    /// 别名（参与种子匹配）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// 可选描述（只参与种子匹配，不作为知识正文）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 首次创建时间（RFC 3339）。
    pub created_at: String,
    /// 最近更新时间（RFC 3339）。
    pub updated_at: String,
}

/// 创建或完整替换一个概念的请求；同一 `concept_id` 再次提交保留 `created_at`。
#[derive(Debug, Clone, PartialEq)]
pub struct ConceptRequest {
    /// 稳定概念 ID。
    pub concept_id: String,
    /// 主名称。
    pub name: String,
    /// 目标命名空间；默认 `default`。已有概念不能被移动到别的命名空间。
    pub namespace: String,
    /// 别名。
    pub aliases: Vec<String>,
    /// 可选描述。
    pub description: Option<String>,
}

impl ConceptRequest {
    /// 创建最小概念请求（默认命名空间）。
    pub fn new(concept_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            concept_id: concept_id.into(),
            name: name.into(),
            namespace: default_namespace(),
            aliases: Vec::new(),
            description: None,
        }
    }

    /// 设置所属命名空间。
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = namespace.into();
        self
    }

    /// 追加一个别名。
    pub fn alias(mut self, alias: impl Into<String>) -> Self {
        self.aliases.push(alias.into());
        self
    }

    /// 追加多个别名。
    pub fn aliases<I, S>(mut self, aliases: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.aliases.extend(aliases.into_iter().map(Into::into));
        self
    }

    /// 设置描述。
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// 一条有类型、有方向、有权重的概念关系；两端概念必须在同一个命名空间。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    /// 由 `(namespace, from, kind, to)` 派生的稳定 ID；同三元组再次提交是更新。
    pub relation_id: String,
    /// 两端概念所属的命名空间。
    #[serde(default = "default_namespace")]
    pub namespace: String,
    /// 起点概念 ID。
    pub from: String,
    /// 终点概念 ID。
    pub to: String,
    /// 关系类型，例如 `depends_on`、`part_of`、`authored_by`。
    pub kind: String,
    /// 关联强度 `(0, 1]`，参与多跳路径分数。
    pub weight: f64,
    /// 可选备注。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// 首次创建时间（RFC 3339）。
    pub created_at: String,
    /// 最近更新时间（RFC 3339）。
    pub updated_at: String,
}

/// 创建或更新关系的请求；命名空间由两端概念推导。
#[derive(Debug, Clone, PartialEq)]
pub struct RelationRequest {
    /// 起点概念 ID。
    pub from: String,
    /// 终点概念 ID。
    pub to: String,
    /// 关系类型。
    pub kind: String,
    /// 关联强度 `(0, 1]`，默认 1.0。
    pub weight: f64,
    /// 可选备注。
    pub note: Option<String>,
}

impl RelationRequest {
    /// 以默认权重 1.0 创建关系请求。
    pub fn new(from: impl Into<String>, to: impl Into<String>, kind: impl Into<String>) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            kind: kind.into(),
            weight: 1.0,
            note: None,
        }
    }

    /// 设置关联强度 `(0, 1]`。
    pub fn weight(mut self, weight: f64) -> Self {
        self.weight = weight;
        self
    }

    /// 设置备注。
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// 多跳联想参数。
#[derive(Debug, Clone, PartialEq)]
pub struct AssociationOptions {
    /// 最大跳数，默认 2，允许 `1..=8`。
    pub max_hops: usize,
    /// 关联知识返回条数，默认 10，必须 > 0。
    pub top_k: usize,
    /// 每跳的额外衰减因子 `(0, 1]`，默认 0.5；路径分数 = 种子分 × Π(边权 × hop_decay)。
    pub hop_decay: f64,
    /// 低于该路径分数的中间 / 结果概念被剪枝，默认 0.05，范围 `[0, 1]`。
    pub min_score: f64,
    /// 只允许这些关系类型参与遍历；空集合表示全部。
    pub relation_kinds: Vec<String>,
    /// 显式种子概念 ID；不存在 / 不可见会返回 `NotFound`。可与文本种子同时使用。
    pub seeds: Vec<String>,
    /// 只在单个命名空间内联想（概念与最终知识都受限）；`None` 表示宿主全权时的所有命名空间。
    pub namespace: Option<String>,
    /// 最终知识是否也返回 Archived，默认 false。
    pub include_archived: bool,
}

impl Default for AssociationOptions {
    fn default() -> Self {
        Self {
            max_hops: 2,
            top_k: 10,
            hop_decay: 0.5,
            min_score: 0.05,
            relation_kinds: Vec::new(),
            seeds: Vec::new(),
            namespace: None,
            include_archived: false,
        }
    }
}

impl AssociationOptions {
    /// 默认参数。
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置最大跳数 `1..=8`。
    pub fn max_hops(mut self, max_hops: usize) -> Self {
        self.max_hops = max_hops;
        self
    }

    /// 设置关联知识条数。
    pub fn top_k(mut self, top_k: usize) -> Self {
        self.top_k = top_k;
        self
    }

    /// 设置每跳衰减因子。
    pub fn hop_decay(mut self, hop_decay: f64) -> Self {
        self.hop_decay = hop_decay;
        self
    }

    /// 设置路径分数剪枝下限。
    pub fn min_score(mut self, min_score: f64) -> Self {
        self.min_score = min_score;
        self
    }

    /// 加入一个允许的关系类型。
    pub fn relation_kind(mut self, kind: impl Into<String>) -> Self {
        self.relation_kinds.push(kind.into());
        self
    }

    /// 加入多个允许的关系类型。
    pub fn relation_kinds<I, S>(mut self, kinds: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.relation_kinds
            .extend(kinds.into_iter().map(Into::into));
        self
    }

    /// 加入一个显式种子概念 ID。
    pub fn seed(mut self, concept_id: impl Into<String>) -> Self {
        self.seeds.push(concept_id.into());
        self
    }

    /// 加入多个显式种子概念 ID。
    pub fn seeds<I, S>(mut self, seeds: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.seeds.extend(seeds.into_iter().map(Into::into));
        self
    }

    /// 限定单个命名空间（概念与最终知识都受限）。
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = Some(namespace.into());
        self
    }

    /// 最终知识是否包含 Archived。
    pub fn include_archived(mut self, include: bool) -> Self {
        self.include_archived = include;
        self
    }

    /// 校验参数；失败不会进入遍历。
    pub fn validate(&self) -> Result<()> {
        if !(1..=8).contains(&self.max_hops) {
            return Err(MemoryError::InvalidInput(
                "max_hops 必须在 1..=8 范围内".into(),
            ));
        }
        if self.top_k == 0 {
            return Err(MemoryError::InvalidInput("top_k 必须大于 0".into()));
        }
        if !(self.hop_decay.is_finite() && self.hop_decay > 0.0 && self.hop_decay <= 1.0) {
            return Err(MemoryError::InvalidInput(
                "hop_decay 必须在 (0.0, 1.0] 范围内".into(),
            ));
        }
        if !(self.min_score.is_finite() && (0.0..=1.0).contains(&self.min_score)) {
            return Err(MemoryError::InvalidInput(
                "min_score 必须在 [0.0, 1.0] 范围内".into(),
            ));
        }
        if self
            .relation_kinds
            .iter()
            .any(|kind| kind.trim().is_empty())
        {
            return Err(MemoryError::InvalidInput(
                "relation_kinds 不能包含空字符串".into(),
            ));
        }
        if self.seeds.iter().any(|seed| seed.trim().is_empty()) {
            return Err(MemoryError::InvalidInput("seeds 不能包含空概念 ID".into()));
        }
        if let Some(namespace) = &self.namespace {
            validate_namespace_name(namespace)?;
        }
        Ok(())
    }
}

/// 一个到达的概念及其最佳路径。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConceptHit {
    /// 完整概念节点。
    pub concept: Concept,
    /// 最佳路径分数（种子为 1.0 / 文本命中分为 0.9 或 0.75，逐跳乘以边权与 `hop_decay`）。
    pub score: f64,
    /// 跳数；种子为 0。
    pub hops: usize,
    /// 从种子到该概念的最佳概念 ID 路径（含两端）。
    pub path: Vec<String>,
}

/// 只包含概念图遍历的结果。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GraphAssociation {
    /// 原始查询文本（trim 后）。
    pub query: String,
    /// 匹配到的 / 显式给定的种子概念 ID。
    pub seed_concepts: Vec<String>,
    /// 到达的概念，按分数降序、ID 升序。
    pub concepts: Vec<ConceptHit>,
}

/// 一条被概念关联到的知识文档。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssociatedKnowledge {
    /// 完整知识文档，保留命名空间、生命周期与可信度字段。
    pub doc: crate::knowledge::KnowledgeDoc,
    /// 该文档引用的已到达概念中的最高分数。
    pub score: f64,
    /// 命中的概念 ID，按分数降序、ID 升序。
    pub matched_concepts: Vec<String>,
}

/// `MemoryHub::associate` / `MemorySession::associate` 的完整可解释结果。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssociationResult {
    /// 原始查询文本。
    pub query: String,
    /// 匹配到的 / 显式给定的种子概念 ID。
    pub seed_concepts: Vec<String>,
    /// 到达的概念路径，按分数降序。
    pub concepts: Vec<ConceptHit>,
    /// 引用已到达概念且通过命名空间可见性 / 生命周期过滤的知识，按分数降序，最多 `top_k`。
    pub knowledge: Vec<AssociatedKnowledge>,
}

/// 一张 `graph/graph.json` 文件：概念与关系都是原子写入的人类可读 JSON。
#[derive(Debug, Serialize, Deserialize)]
struct GraphFile {
    format: String,
    version: u32,
    concepts: BTreeMap<String, Concept>,
    relations: BTreeMap<String, Relation>,
}

/// 概念 / 关系图存储。
pub struct GraphStore {
    dir: PathBuf,
    path: PathBuf,
    concepts: BTreeMap<String, Concept>,
    relations: BTreeMap<String, Relation>,
    generation: u64,
}

impl GraphStore {
    pub(crate) fn new(workspace: &Path) -> Result<Self> {
        let dir = workspace.join(GRAPH_DIR);
        fs::create_dir_all(&dir)?;
        let path = dir.join(GRAPH_FILE);
        let mut store = Self {
            dir,
            path,
            concepts: BTreeMap::new(),
            relations: BTreeMap::new(),
            generation: 0,
        };
        match fs::read(&store.path) {
            Ok(bytes) => {
                let graph: GraphFile = serde_json::from_slice(&bytes).map_err(|err| {
                    MemoryError::Corrupt(format!("解析 {} 失败: {err}", store.path.display()))
                })?;
                if graph.format != GRAPH_FORMAT || graph.version != GRAPH_VERSION {
                    return Err(MemoryError::Corrupt(format!(
                        "{} 不是受支持的概念关系图",
                        store.path.display()
                    )));
                }
                for (id, concept) in &graph.concepts {
                    validate_concept_entry(id, concept)?;
                }
                for (key, relation) in &graph.relations {
                    validate_relation_entry(key, relation, &graph.concepts)?;
                }
                store.concepts = graph.concepts;
                store.relations = graph.relations;
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        Ok(store)
    }

    /// 图谱目录。
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn write_state(
        &self,
        concepts: &BTreeMap<String, Concept>,
        relations: &BTreeMap<String, Relation>,
    ) -> Result<()> {
        util::write_json_atomic(
            &self.path,
            &GraphFile {
                format: GRAPH_FORMAT.to_string(),
                version: GRAPH_VERSION,
                concepts: concepts.clone(),
                relations: relations.clone(),
            },
        )
    }

    /// 创建或完整替换一个概念（保留旧 `created_at`）；写盘成功后才替换内存。
    ///
    /// 同一 `concept_id` 被另一个命名空间占用时返回 `InvalidInput`（不能跨命名空间复用 / 移动）。
    pub fn upsert_concept(&mut self, request: ConceptRequest) -> Result<Concept> {
        validate_namespace_name(&request.namespace)?;
        let concept_id = required_trimmed(&request.concept_id, "concept_id")?;
        let name = required_trimmed(&request.name, "name")?;
        let aliases = normalized_aliases(request.aliases);
        let description = normalized_optional(request.description);
        if let Some(existing) = self.concepts.get(&concept_id) {
            if existing.namespace != request.namespace {
                return Err(MemoryError::InvalidInput(format!(
                    "concept_id `{concept_id}` 已属于命名空间 {}；不能跨命名空间复用或移动",
                    existing.namespace
                )));
            }
        }
        let now = util::now_timestamp();
        let created_at = self
            .concepts
            .get(&concept_id)
            .map_or_else(|| now.clone(), |existing| existing.created_at.clone());
        let concept = Concept {
            concept_id: concept_id.clone(),
            namespace: request.namespace.clone(),
            name,
            aliases,
            description,
            created_at,
            updated_at: now,
        };
        let mut concepts = self.concepts.clone();
        concepts.insert(concept_id, concept.clone());
        self.write_state(&concepts, &self.relations)?;
        self.concepts = concepts;
        self.generation = self.generation.wrapping_add(1);
        Ok(concept)
    }

    /// 删除概念并级联删除所有引用它的关系；知识文档上的 `concepts` 引用保持不变（变为不可达）。
    pub fn remove_concept(&mut self, concept_id: &str) -> Result<bool> {
        let concept_id = concept_id.trim();
        if !self.concepts.contains_key(concept_id) {
            return Ok(false);
        }
        let mut concepts = self.concepts.clone();
        concepts.remove(concept_id);
        let relations: BTreeMap<String, Relation> = self
            .relations
            .iter()
            .filter(|(_, relation)| relation.from != concept_id && relation.to != concept_id)
            .map(|(id, relation)| (id.clone(), relation.clone()))
            .collect();
        self.write_state(&concepts, &relations)?;
        self.concepts = concepts;
        self.relations = relations;
        self.generation = self.generation.wrapping_add(1);
        Ok(true)
    }

    /// 按 ID 获取概念。
    pub fn get_concept(&self, concept_id: &str) -> Option<&Concept> {
        self.concepts.get(concept_id.trim())
    }

    /// 概念列表（可按命名空间过滤），按 ID 排序。
    pub fn list_concepts(&self, namespace: Option<&str>) -> Vec<Concept> {
        self.concepts
            .values()
            .filter(|concept| namespace.is_none_or(|wanted| concept.namespace == wanted))
            .cloned()
            .collect()
    }

    /// 新增关系，或更新同一 `(from, kind, to)` 三元组的权重 / 备注。
    ///
    /// 两端概念必须已存在且在同一命名空间；不能自环；权重有限且在 `(0, 1]`。
    pub fn relate(&mut self, request: RelationRequest) -> Result<Relation> {
        let from = required_trimmed(&request.from, "from")?;
        let to = required_trimmed(&request.to, "to")?;
        let kind = required_trimmed(&request.kind, "kind")?;
        validate_relation(&from, &to, &kind, request.weight)?;
        let Some(from_concept) = self.concepts.get(&from) else {
            return Err(MemoryError::NotFound(format!("关系起点概念不存在: {from}")));
        };
        let from_namespace = from_concept.namespace.clone();
        let Some(to_concept) = self.concepts.get(&to) else {
            return Err(MemoryError::NotFound(format!("关系终点概念不存在: {to}")));
        };
        if to_concept.namespace != from_namespace {
            return Err(MemoryError::InvalidInput(format!(
                "关系两端必须在同一个命名空间：{from} 在 {from_namespace}，{to} 在 {}",
                to_concept.namespace
            )));
        }
        let relation_id = relation_id(&from_namespace, &from, &kind, &to);
        let now = util::now_timestamp();
        let created_at = self
            .relations
            .get(&relation_id)
            .map_or_else(|| now.clone(), |existing| existing.created_at.clone());
        let relation = Relation {
            relation_id: relation_id.clone(),
            namespace: from_namespace,
            from,
            to,
            kind,
            weight: request.weight,
            note: normalized_optional(request.note),
            created_at,
            updated_at: now,
        };
        let mut relations = self.relations.clone();
        relations.insert(relation_id, relation.clone());
        self.write_state(&self.concepts, &relations)?;
        self.relations = relations;
        self.generation = self.generation.wrapping_add(1);
        Ok(relation)
    }

    /// 按精确 relation_id 删除关系。
    pub fn unrelate(&mut self, relation_id: &str) -> Result<bool> {
        let relation_id = relation_id.trim();
        if !self.relations.contains_key(relation_id) {
            return Ok(false);
        }
        let mut relations = self.relations.clone();
        relations.remove(relation_id);
        self.write_state(&self.concepts, &relations)?;
        self.relations = relations;
        self.generation = self.generation.wrapping_add(1);
        Ok(true)
    }

    /// 按 ID 获取关系。
    pub fn get_relation(&self, relation_id: &str) -> Option<&Relation> {
        self.relations.get(relation_id.trim())
    }

    /// 关系列表（可按命名空间过滤），按 relation_id 排序。
    pub fn list_relations(&self, namespace: Option<&str>) -> Vec<Relation> {
        self.relations
            .values()
            .filter(|relation| namespace.is_none_or(|wanted| relation.namespace == wanted))
            .cloned()
            .collect()
    }

    /// 概念总数。
    pub fn concept_count(&self) -> usize {
        self.concepts.len()
    }

    /// 关系总数。
    pub fn relation_count(&self) -> usize {
        self.relations.len()
    }

    /// 内存图的变更代次；供上层关联结果缓存避免在写入 / 删除后复用旧结果。
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// 各命名空间的概念数量。
    pub fn namespace_stats(&self) -> BTreeMap<String, usize> {
        let mut stats = BTreeMap::new();
        for concept in self.concepts.values() {
            *stats.entry(concept.namespace.clone()).or_insert(0) += 1;
        }
        stats
    }

    /// 宿主全权联想：不过滤令牌可见性（可用 `options.namespace` 限定单个命名空间）。
    pub fn associate(&self, query: &str, options: &AssociationOptions) -> Result<GraphAssociation> {
        self.associate_scoped(query, options, None)
    }

    /// 从文本查询（概念名 / ID / 别名 / 描述）或显式种子出发，沿关系最多走 `max_hops` 跳。
    ///
    /// `readable = Some(set)` 时，只有该集合内命名空间的概念 / 关系能成为种子或路径节点；
    /// 越界种子与不存在一样返回 `NotFound`（不泄露存在性）。边按**双向**遍历，返回值带最佳路径。
    pub fn associate_scoped(
        &self,
        query: &str,
        options: &AssociationOptions,
        readable: Option<&BTreeSet<String>>,
    ) -> Result<GraphAssociation> {
        options.validate()?;
        let query = query.trim();
        let scope_contains = |namespace: &str| {
            options
                .namespace
                .as_deref()
                .is_none_or(|wanted| namespace == wanted)
                && readable.is_none_or(|set| set.contains(namespace))
        };
        let allowed_kinds: HashSet<String> = options
            .relation_kinds
            .iter()
            .map(|kind| text::canonical_text(kind))
            .collect();
        let neighbor_relations: Vec<&Relation> = self
            .relations
            .values()
            .filter(|relation| {
                scope_contains(&relation.namespace)
                    && (allowed_kinds.is_empty()
                        || allowed_kinds.contains(&text::canonical_text(&relation.kind)))
            })
            .collect();

        let mut reached: HashMap<String, Reach> = HashMap::new();
        let mut seeds = HashSet::new();
        let query_canonical = text::canonical_text(query);
        let query_tokens: HashSet<String> = text::tokenize(query).into_iter().collect();
        for concept in self.concepts.values() {
            if !scope_contains(&concept.namespace) {
                continue;
            }
            let Some(score) = seed_match_score(concept, &query_canonical, &query_tokens) else {
                continue;
            };
            seeds.insert(concept.concept_id.clone());
            reached.insert(
                concept.concept_id.clone(),
                Reach {
                    score,
                    hops: 0,
                    path: vec![concept.concept_id.clone()],
                },
            );
        }
        for seed in &options.seeds {
            let seed = seed.trim().to_string();
            if !self
                .concepts
                .get(&seed)
                .is_some_and(|concept| scope_contains(&concept.namespace))
            {
                return Err(MemoryError::NotFound(format!(
                    "种子概念不存在或不在当前范围内: {seed}"
                )));
            }
            seeds.insert(seed.clone());
            let replace = reached
                .get(&seed)
                .is_none_or(|existing| existing.score < 1.0);
            if replace {
                reached.insert(
                    seed.clone(),
                    Reach {
                        score: 1.0,
                        hops: 0,
                        path: vec![seed],
                    },
                );
            }
        }

        let mut frontier: Vec<(String, f64, Vec<String>)> = reached
            .iter()
            .filter(|(_, reach)| reach.hops == 0)
            .map(|(id, reach)| (id.clone(), reach.score, reach.path.clone()))
            .collect();
        frontier.sort_by(|left, right| left.0.cmp(&right.0));
        for _ in 0..options.max_hops {
            if frontier.is_empty() {
                break;
            }
            let mut next = Vec::new();
            for (current, current_score, path) in &frontier {
                for relation in &neighbor_relations {
                    let neighbor = if relation.from == *current {
                        &relation.to
                    } else if relation.to == *current {
                        &relation.from
                    } else {
                        continue;
                    };
                    if !self.concepts.contains_key(neighbor) {
                        continue;
                    }
                    let score = current_score * relation.weight * options.hop_decay;
                    if score + 1e-12 < options.min_score || score <= 0.0 {
                        continue;
                    }
                    let better = reached
                        .get(neighbor)
                        .is_none_or(|existing| score > existing.score + 1e-12);
                    if !better {
                        continue;
                    }
                    let mut next_path = path.clone();
                    next_path.push(neighbor.clone());
                    let reach = Reach {
                        score,
                        hops: path.len(),
                        path: next_path.clone(),
                    };
                    reached.insert(neighbor.clone(), reach);
                    next.push((neighbor.clone(), score, next_path));
                }
            }
            frontier = next;
        }

        let mut seed_concepts: Vec<String> = seeds.into_iter().collect();
        seed_concepts.sort();
        let mut concepts: Vec<ConceptHit> = reached
            .into_iter()
            .filter_map(|(id, reach)| {
                self.concepts.get(&id).cloned().map(|concept| ConceptHit {
                    concept,
                    score: round_score(reach.score),
                    hops: reach.hops,
                    path: reach.path,
                })
            })
            .collect();
        concepts.sort_by(|left, right| {
            right
                .score
                .total_cmp(&left.score)
                .then_with(|| left.concept.concept_id.cmp(&right.concept.concept_id))
        });
        Ok(GraphAssociation {
            query: query.to_string(),
            seed_concepts,
            concepts,
        })
    }

    pub(crate) fn reset_after_clear(&mut self) {
        self.concepts.clear();
        self.relations.clear();
        self.generation = self.generation.wrapping_add(1);
        let _ = fs::create_dir_all(&self.dir);
    }
}

struct Reach {
    score: f64,
    hops: usize,
    path: Vec<String>,
}

fn required_trimmed(value: &str, field: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        Err(MemoryError::InvalidInput(format!(
            "{field} 必须为非空字符串"
        )))
    } else {
        Ok(value.to_string())
    }
}

fn normalized_optional(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn normalized_aliases(aliases: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut normalized = Vec::new();
    for alias in aliases {
        let alias = alias.trim();
        if !alias.is_empty() && seen.insert(text::canonical_text(alias)) {
            normalized.push(alias.to_string());
        }
    }
    normalized
}

fn validate_relation(from: &str, to: &str, kind: &str, weight: f64) -> Result<()> {
    if from.trim().is_empty() || to.trim().is_empty() {
        return Err(MemoryError::InvalidInput(
            "关系端点必须为非空概念 ID".into(),
        ));
    }
    if from.trim() == to.trim() {
        return Err(MemoryError::InvalidInput("概念不能与自身建立关系".into()));
    }
    if kind.trim().is_empty() {
        return Err(MemoryError::InvalidInput(
            "关系 kind 必须为非空字符串".into(),
        ));
    }
    if !(weight.is_finite() && weight > 0.0 && weight <= 1.0) {
        return Err(MemoryError::InvalidInput(
            "关系 weight 必须在 (0.0, 1.0] 范围内".into(),
        ));
    }
    Ok(())
}

fn relation_id(namespace: &str, from: &str, kind: &str, to: &str) -> String {
    let digest = util::sha256_hex(format!("{namespace}\n{from}\n{kind}\n{to}"));
    format!("rel_{}", &digest[..24])
}

fn validate_concept_entry(key: &str, concept: &Concept) -> Result<()> {
    if key.trim().is_empty()
        || key != key.trim()
        || key != concept.concept_id
        || concept.name.trim().is_empty()
        || concept.name.trim() != concept.name
    {
        return Err(MemoryError::Corrupt(format!(
            "概念 `{key}` 的键 / 内嵌 concept_id / 名称不一致或为空"
        )));
    }
    validate_namespace_name(&concept.namespace)
        .map_err(|err| MemoryError::Corrupt(format!("概念 `{key}` 的 namespace 无效: {err}")))?;
    Ok(())
}

fn validate_relation_entry(
    key: &str,
    relation: &Relation,
    concepts: &BTreeMap<String, Concept>,
) -> Result<()> {
    let canonical_id = relation_id(
        &relation.namespace,
        &relation.from,
        &relation.kind,
        &relation.to,
    );
    if relation.from.trim() != relation.from
        || relation.to.trim() != relation.to
        || relation.kind.trim() != relation.kind
        || key != relation.relation_id
        || key != canonical_id
    {
        return Err(MemoryError::Corrupt(format!(
            "关系 `{key}` 的键 / 内嵌 relation_id / (namespace, from, kind, to) 派生 ID 不一致"
        )));
    }
    validate_relation(
        &relation.from,
        &relation.to,
        &relation.kind,
        relation.weight,
    )
    .map_err(|err| MemoryError::Corrupt(format!("关系 `{key}` 无效: {err}")))?;
    let from_concept = concepts
        .get(&relation.from)
        .ok_or_else(|| MemoryError::Corrupt(format!("关系 {key} 引用了不存在的起点概念")))?;
    let to_concept = concepts
        .get(&relation.to)
        .ok_or_else(|| MemoryError::Corrupt(format!("关系 {key} 引用了不存在的终点概念")))?;
    if from_concept.namespace != relation.namespace || to_concept.namespace != relation.namespace {
        return Err(MemoryError::Corrupt(format!(
            "关系 {key} 的 namespace 与两端概念的命名空间不一致"
        )));
    }
    Ok(())
}

fn seed_match_score(
    concept: &Concept,
    query_canonical: &str,
    query_tokens: &HashSet<String>,
) -> Option<f64> {
    if query_canonical.is_empty() {
        return None;
    }
    let terms = std::iter::once(&concept.name)
        .chain(std::iter::once(&concept.concept_id))
        .chain(concept.aliases.iter())
        .chain(concept.description.iter());
    let mut best: Option<f64> = None;
    for term in terms {
        let term_canonical = text::canonical_text(term);
        let term_tokens: HashSet<String> = text::tokenize(term).into_iter().collect();
        let score = if query_canonical == term_canonical {
            Some(1.0)
        } else if term_canonical.chars().count() >= 2 && query_canonical.contains(&term_canonical) {
            Some(0.9)
        } else if !query_tokens.is_empty()
            && !term_tokens.is_empty()
            && query_tokens.iter().all(|token| term_tokens.contains(token))
        {
            Some(0.75)
        } else {
            None
        };
        if let Some(score) = score {
            best = Some(best.map_or(score, |current: f64| current.max(score)));
        }
    }
    best
}

fn round_score(score: f64) -> f64 {
    (score * 10_000.0).round() / 10_000.0
}

/// 只读检查 `graph/graph.json`；返回（读取文件数，问题列表）。
pub(crate) fn diagnose(root: &Path) -> (usize, Vec<(PathBuf, String)>) {
    let path = root.join(GRAPH_DIR).join(GRAPH_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return (0, Vec::new()),
        Err(err) => return (1, vec![(path, format!("无法读取概念关系图: {err}"))]),
    };
    let mut issues = Vec::new();
    let graph = match serde_json::from_slice::<GraphFile>(&bytes) {
        Ok(graph) => graph,
        Err(err) => {
            issues.push((path, format!("无法解析概念关系图: {err}")));
            return (1, issues);
        }
    };
    if graph.format != GRAPH_FORMAT || graph.version != GRAPH_VERSION {
        issues.push((path.clone(), "概念关系图格式或版本不匹配".to_string()));
    }
    for (id, concept) in &graph.concepts {
        if let Err(problem) = validate_concept_entry(id, concept) {
            issues.push((path.clone(), problem.to_string()));
        }
    }
    for (key, relation) in &graph.relations {
        if let Err(problem) = validate_relation_entry(key, relation, &graph.concepts) {
            issues.push((path.clone(), problem.to_string()));
        }
    }
    (1, issues)
}

/// 关联检索需要的最终知识是否仍可见：生命周期 +（可选的）命名空间范围。
pub(crate) fn knowledge_visible(
    doc: &crate::knowledge::KnowledgeDoc,
    options: &AssociationOptions,
    readable: Option<&BTreeSet<String>>,
) -> bool {
    (options.include_archived || doc.status == LifecycleStatus::Active)
        && options
            .namespace
            .as_deref()
            .is_none_or(|wanted| doc.namespace == wanted)
        && readable.is_none_or(|set| set.contains(&doc.namespace))
}
