//! 通用事件记忆（Episode）：何时、谁参与、发生了什么、因何而起。
//!
//! 知识层保存“结论 / 事实”，Episode 保存“发生过的事件”：时间、作用域（core 里就是
//! 命名空间）、参与者（可带类型化角色）、直接因果、重要性、来源与结构化详情。
//! 它填的是 staging / archival（只有过程）与 knowledge（只有结论）之间的空白。
//!
//! 这一层同样宿主无关：`occurred_at` 是宿主定义的逻辑时钟刻度，内核不解释成秒或回合；
//! 命名空间与能力令牌的保护域同样适用于 Episode。撤回 / 更正不会删除旧事件：只追加
//! `status / status_reason / status_changed_at / superseded_by / revision` 等审计字段。

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::access::{validate_namespace_name, DEFAULT_NAMESPACE};
use crate::error::{MemoryError, Result};
use crate::knowledge::Evidence;
use crate::lifecycle::validate_importance;
use crate::quota::{persisted_json_len, RecordBudget};
use crate::text;
use crate::util;

/// 未显式指定 `top_k` 时事件检索返回的最大条数。
pub const DEFAULT_EPISODE_TOP_K: usize = 10;
/// 事件重要度的最小值（与知识共用同一套 `1..=5` 刻度）。
pub const MIN_EPISODE_IMPORTANCE: u8 = 1;
/// 事件重要度的最大值。
pub const MAX_EPISODE_IMPORTANCE: u8 = 5;
/// 事件重要度的缺省值。
pub const DEFAULT_EPISODE_IMPORTANCE: u8 = 3;

const DEFAULT_EPISODE_KIND: &str = "event";
// 与游戏线 episode 的短记忆 BM25 默认一致；摘要通常较短，所以 b 较低。
const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.2;
const SNIPPET_MAX_CHARS: usize = 160;

fn default_kind() -> String {
    DEFAULT_EPISODE_KIND.to_string()
}

fn default_namespace() -> String {
    DEFAULT_NAMESPACE.to_string()
}

fn default_importance() -> u8 {
    DEFAULT_EPISODE_IMPORTANCE
}

/// 参与者在事件中的类型化角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpisodeRole {
    /// 发起或执行动作的角色。
    Actor,
    /// 动作直接承受者 / 状态被改变者。
    Patient,
    /// 动作指向但不一定承担结果的目标。
    Target,
    /// 从事件结果获益者。
    Beneficiary,
    /// 在场目击但没有被建模为动作对象的参与者。
    Witness,
}

impl EpisodeRole {
    /// 规范小写字符串。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Actor => "actor",
            Self::Patient => "patient",
            Self::Target => "target",
            Self::Beneficiary => "beneficiary",
            Self::Witness => "witness",
        }
    }
}

impl fmt::Display for EpisodeRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for EpisodeRole {
    type Err = MemoryError;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "actor" => Ok(Self::Actor),
            "patient" => Ok(Self::Patient),
            "target" => Ok(Self::Target),
            "beneficiary" => Ok(Self::Beneficiary),
            "witness" => Ok(Self::Witness),
            other => Err(MemoryError::InvalidInput(format!(
                "EpisodeRole 必须是 actor / patient / target / beneficiary / witness，收到 `{other}`"
            ))),
        }
    }
}

/// 一条“某参与者在事件中担任某角色”的指派。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EpisodeParticipantRole {
    /// 被指派的参与者 ID。
    pub participant: String,
    /// 该参与者在事件中的角色。
    pub role: EpisodeRole,
}

impl EpisodeParticipantRole {
    /// 创建一条角色指派。
    pub fn new(participant: impl Into<String>, role: EpisodeRole) -> Self {
        Self {
            participant: participant.into(),
            role,
        }
    }
}

/// 事件是否仍可被默认检索与显式巩固。撤回 / 更正都不删除正文。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpisodeStatus {
    /// 正常参与默认检索与巩固。
    #[default]
    Active,
    /// 已撤回：默认检索与巩固跳过；原文、原因与时间保留。
    Retracted,
    /// 已被新 Episode 更正：默认检索与巩固跳过；原文保留并指向替代事件。
    Superseded,
}

/// 一条已持久化的通用事件。
///
/// `occurred_at` 是宿主定义的**逻辑时钟**刻度（与知识生命周期使用的 `now` 同一类刻度，
/// 内核不解释成秒 / 回合）；`recorded_at` 是实际落盘时间（RFC 3339），二者完全分开。
/// `namespace` 是 core 的访问与隔离作用域，不是普通标签：它与知识共用同一套命名空间与
/// 能力令牌保护域。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Episode {
    /// 唯一标识（自动形如 `ep_<16hex>`；显式 ID 只在不存在时可用）。
    pub episode_id: String,
    /// 所属命名空间；缺失时归 `default`。
    #[serde(default = "default_namespace")]
    pub namespace: String,
    /// 事件发生的逻辑时钟刻度。
    pub occurred_at: i64,
    /// 事件摘要，也是主要的词面检索正文；显式巩固时它就是知识正文。
    pub summary: String,
    /// 事件类型，如 `event`、`dialogue`、`action`、`promise`、`observation`。
    #[serde(default = "default_kind")]
    pub kind: String,
    /// 参与者；检索时要求同时包含过滤条件里的每一位。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub participants: Vec<String>,
    /// 类型化参与者角色；被指派者同时出现在 `participants`，普通参与者可以没有角色。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub participant_roles: Vec<EpisodeParticipantRole>,
    /// 导致本事件的直接前置 Episode ID（不含传递闭包，只引用同命名空间里已存在的事件）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caused_by: Vec<String>,
    /// 可选地点（宿主自定义字符串，可空）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// 重要度 `1..=5`，默认 3；参与检索排序与显式巩固的阈值筛选。
    #[serde(default = "default_importance")]
    pub importance: u8,
    /// 标签（也参与词面检索）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// 来源标识（如 `conversation:42`、`import:foo`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// 结构化补充信息；原样保存，核心检索只索引摘要、类型、参与者、地点与标签。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
    /// 事件状态；默认 `active`。`retracted` / `superseded` 是审计性撤回，不是删除。
    #[serde(default)]
    pub status: EpisodeStatus,
    /// 撤回 / 更正原因（最后一次）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_reason: Option<String>,
    /// 撤回 / 更正发生的逻辑时钟值（最后一次）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_changed_at: Option<i64>,
    /// 若已更正：替代它的新 Episode ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// 若本事件是某次更正的替代：被它更正的旧 Episode ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    /// 修订号：创建为 1；每次撤回 / 更正使原事件 +1。正文从不被覆盖。
    #[serde(default)]
    pub revision: u32,
    /// 实际保存时间（RFC 3339）；与 `occurred_at` 的逻辑时钟无关。
    pub recorded_at: String,
}

impl Episode {
    /// 把本事件转换为知识可引用的证据（`kind = "episode"`）。
    pub fn evidence(&self) -> Evidence {
        let mut evidence = Evidence::new("episode", &self.episode_id);
        evidence.at = Some(self.recorded_at.clone());
        evidence
    }

    /// 是否仍是正常参与默认检索 / 巩固的 Active 事件。
    pub fn is_active(&self) -> bool {
        self.status == EpisodeStatus::Active
    }

    /// 是否已被撤回或更正（非 Active）。
    pub fn is_withdrawn(&self) -> bool {
        self.status != EpisodeStatus::Active
    }
}

/// 记录一条事件的请求。
#[derive(Debug, Clone, PartialEq)]
pub struct EpisodeRequest {
    /// 可选显式 ID；不传时生成 `ep_<16hex>`。已存在的 ID 不会被覆盖。
    pub episode_id: Option<String>,
    /// 事件发生的逻辑时钟刻度。
    pub occurred_at: i64,
    /// 事件摘要（不能为空）。
    pub summary: String,
    /// 事件类型（不能为空；默认 `event`）。
    pub kind: String,
    /// 目标命名空间（默认 `default`；必须已创建）。
    pub namespace: String,
    /// 参与者。
    pub participants: Vec<String>,
    /// 类型化参与者角色；被指派者自动并入 `participants`。
    pub participant_roles: Vec<EpisodeParticipantRole>,
    /// 直接因果前置 Episode ID（必须已存在且同命名空间）。
    pub caused_by: Vec<String>,
    /// 可选地点。
    pub location: Option<String>,
    /// 重要度 `1..=5`。
    pub importance: u8,
    /// 标签。
    pub tags: Vec<String>,
    /// 来源标识。
    pub source: Option<String>,
    /// 结构化补充信息。
    pub details: Option<Value>,
}

impl EpisodeRequest {
    /// 创建一条默认 `kind=event`、`namespace=default`、`importance=3` 的事件请求。
    pub fn new(occurred_at: i64, summary: impl Into<String>) -> Self {
        Self {
            episode_id: None,
            occurred_at,
            summary: summary.into(),
            kind: DEFAULT_EPISODE_KIND.to_string(),
            namespace: DEFAULT_NAMESPACE.to_string(),
            participants: Vec::new(),
            participant_roles: Vec::new(),
            caused_by: Vec::new(),
            location: None,
            importance: DEFAULT_EPISODE_IMPORTANCE,
            tags: Vec::new(),
            source: None,
            details: None,
        }
    }

    /// 指定显式事件 ID。
    pub fn episode_id(mut self, episode_id: impl Into<String>) -> Self {
        self.episode_id = Some(episode_id.into());
        self
    }

    /// 设置事件类型。
    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = kind.into();
        self
    }

    /// 设置目标命名空间。
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = namespace.into();
        self
    }

    /// 追加一位参与者。
    pub fn participant(mut self, participant: impl Into<String>) -> Self {
        self.participants.push(participant.into());
        self
    }

    /// 追加多位参与者。
    pub fn participants<I, S>(mut self, participants: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.participants
            .extend(participants.into_iter().map(Into::into));
        self
    }

    /// 追加一个类型化参与者角色；同时确保该参与者出现在普通参与者集合中。
    pub fn role(mut self, participant: impl Into<String>, role: EpisodeRole) -> Self {
        let participant = participant.into();
        self.participant_roles
            .push(EpisodeParticipantRole::new(participant.clone(), role));
        self.participants.push(participant);
        self
    }

    /// 追加一个直接因果前置 Episode。
    pub fn caused_by(mut self, episode_id: impl Into<String>) -> Self {
        self.caused_by.push(episode_id.into());
        self
    }

    /// 设置地点。
    pub fn location(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    /// 设置重要度 `1..=5`。
    pub fn importance(mut self, importance: u8) -> Self {
        self.importance = importance;
        self
    }

    /// 追加一个标签。
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    /// 追加多个标签。
    pub fn tags<I, S>(mut self, tags: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags.extend(tags.into_iter().map(Into::into));
        self
    }

    /// 设置来源标识。
    pub fn source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// 附加任意结构化详情；原样保存，不参与核心检索。
    pub fn details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }
}

/// Episode 检索选项；所有过滤条件同时生效（AND）。
///
/// `participants` 里的每一位都必须出席；`participant_roles` 里的每条指派都必须匹配。
/// `occurred_at` 的 from / to 都是闭区间。`namespace` 是精确的命名空间过滤。
/// 默认只检索 Active 事件；`include_withdrawn(true)` 才把已撤回 / 已更正的历史事件一起纳入。
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct EpisodeSearchOptions {
    /// 返回条数，缺省 [`DEFAULT_EPISODE_TOP_K`]；显式 0 返回 `InvalidInput`。
    pub top_k: Option<usize>,
    /// 只在这个命名空间内检索。
    pub namespace: Option<String>,
    /// 必须全部出席的参与者。
    pub participants: Vec<String>,
    /// 必须全部匹配的类型化角色指派。
    pub participant_roles: Vec<EpisodeParticipantRole>,
    /// 限定地点（规范化后完全相等）。
    pub location: Option<String>,
    /// 限定事件类型（规范化后完全相等）。
    pub kind: Option<String>,
    /// 发生时间下界（含，逻辑时钟）。
    pub from_occurred_at: Option<i64>,
    /// 发生时间上界（含，逻辑时钟）。
    pub to_occurred_at: Option<i64>,
    /// 最低重要度。
    pub min_importance: Option<u8>,
    /// 是否也检索已撤回 / 已更正的旧事件；默认 false。
    pub include_withdrawn: bool,
    /// 必须全部出现的标签（去除首尾空白后精确比较；空标签报 `InvalidInput`）。
    pub required_tags: Vec<String>,
}

impl EpisodeSearchOptions {
    /// 设置返回条数。
    pub fn top_k(mut self, top_k: usize) -> Self {
        self.top_k = Some(top_k);
        self
    }

    /// 限定命名空间。
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = Some(namespace.into());
        self
    }

    /// 追加一位必须出席的参与者。
    pub fn participant(mut self, participant: impl Into<String>) -> Self {
        self.participants.push(participant.into());
        self
    }

    /// 追加多位必须全部出席的参与者。
    pub fn participants<I, S>(mut self, participants: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.participants
            .extend(participants.into_iter().map(Into::into));
        self
    }

    /// 追加一条必须匹配的角色指派。
    pub fn role(mut self, participant: impl Into<String>, role: EpisodeRole) -> Self {
        self.participant_roles
            .push(EpisodeParticipantRole::new(participant, role));
        self
    }

    /// 限定地点。
    pub fn location(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    /// 限定事件类型。
    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// 设置发生时间的闭区间（逻辑时钟）。
    pub fn occurred_range(mut self, from: i64, to: i64) -> Self {
        self.from_occurred_at = Some(from);
        self.to_occurred_at = Some(to);
        self
    }

    /// 设置最低重要度。
    pub fn min_importance(mut self, importance: u8) -> Self {
        self.min_importance = Some(importance);
        self
    }

    /// 是否包含已撤回 / 已更正的旧事件；默认不包含。
    pub fn include_withdrawn(mut self, include: bool) -> Self {
        self.include_withdrawn = include;
        self
    }

    /// 追加一个必须出现的标签；多个标签之间是 AND。
    pub fn require_tag(mut self, tag: impl Into<String>) -> Self {
        self.required_tags.push(tag.into());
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

/// 一条 Episode 检索命中。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EpisodeHit {
    /// 命中的事件。
    pub episode: Episode,
    /// BM25 得分；空查询的浏览结果为 0。只在同一查询内可比。
    pub score: f64,
    /// 围绕命中词的摘要片段；完整正文仍在 `episode.summary`。
    pub snippet: String,
}

/// 受限事件检索的结果：命中 + 因命名空间未授权而被排除的命中数量。
#[derive(Debug, Clone, Serialize)]
pub struct EpisodeSearchOutcome {
    /// 可读范围内的命中（按分数排序，已截断到 `top_k`）。
    pub hits: Vec<EpisodeHit>,
    /// 不可读命名空间里本应命中的条数（截断前统计）；只给数量，不泄露正文。
    pub hidden: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct EpisodeSearchCacheKey {
    query: String,
    top_k: usize,
    options: EpisodeSearchOptions,
    readable: Option<Vec<String>>,
}

struct EpisodeSearchCache {
    capacity: usize,
    entries: VecDeque<(EpisodeSearchCacheKey, EpisodeSearchOutcome)>,
}

impl EpisodeSearchCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::new(),
        }
    }

    fn get(&mut self, key: &EpisodeSearchCacheKey) -> Option<EpisodeSearchOutcome> {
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

    fn put(&mut self, key: EpisodeSearchCacheKey, outcome: EpisodeSearchOutcome) {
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

/// 一次撤回 / 更正的结果，也是审计记录的形状。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeCorrection {
    /// 被撤回 / 更正的旧事件。
    pub episode_id: String,
    /// 更正时指向的新事件；纯撤回是 `None`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// 宿主给出的原因。
    pub reason: String,
    /// 本次撤回 / 更正使用的逻辑时钟值。
    pub at: i64,
}

struct EpisodeIndex {
    tf: HashMap<String, u32>,
    len: usize,
}

/// Episode 存储 + 内存 BM25 索引。
pub struct EpisodeStore {
    dir: PathBuf,
    max_docs_per_namespace: Option<usize>,
    max_record_bytes: Option<usize>,
    record_budget: Option<Arc<RecordBudget>>,
    episodes: BTreeMap<String, Episode>,
    index: HashMap<String, EpisodeIndex>,
    /// 已存在但不能当作正常事件加载的文件（JSON 损坏、episode_id / 文件名不匹配、重复 ID）。
    /// 规范化路径身份集合；写入时命中这些路径必须拒绝覆盖，保护现场供取证。
    protected_paths: HashSet<String>,
    /// 与知识检索同上限的进程内 LRU；Episode 写入 / 撤回 / 更正 / 删除 / 重载都会清空。
    search_cache: RefCell<EpisodeSearchCache>,
}

impl EpisodeStore {
    /// 打开（或创建）`<workspace>/episodes/` 并加载全部事件、重建内存索引。
    pub(crate) fn new(
        workspace: &Path,
        search_cache_entries: usize,
        max_docs_per_namespace: Option<usize>,
        max_record_bytes: Option<usize>,
    ) -> Result<Self> {
        let dir = workspace.join("episodes");
        fs::create_dir_all(&dir)?;
        let mut store = Self {
            dir,
            max_docs_per_namespace,
            max_record_bytes,
            record_budget: None,
            episodes: BTreeMap::new(),
            index: HashMap::new(),
            protected_paths: HashSet::new(),
            search_cache: RefCell::new(EpisodeSearchCache::new(search_cache_entries)),
        };
        store.load()?;
        Ok(store)
    }

    /// Episode 目录。
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn episode_path(&self, episode_id: &str) -> PathBuf {
        self.dir
            .join(format!("{}.json", util::hashed_stem(episode_id, "episode")))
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
        self.episodes.clear();
        self.index.clear();
        self.protected_paths.clear();
        self.invalidate_search_cache();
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
            // 坏的单个事件不阻止其它事件加载；doctor() 会报告该文件。
            let Ok(episode) = serde_json::from_slice::<Episode>(&bytes) else {
                self.protected_paths.insert(util::path_identity(&path));
                continue;
            };
            if episode.episode_id.trim().is_empty()
                || self.episode_path(&episode.episode_id) != path
                || self.episodes.contains_key(&episode.episode_id)
            {
                self.protected_paths.insert(util::path_identity(&path));
                continue;
            }
            let index = build_index(&episode);
            self.index.insert(episode.episode_id.clone(), index);
            self.episodes.insert(episode.episode_id.clone(), episode);
        }
        Ok(())
    }

    fn next_episode_id(&self) -> Result<String> {
        loop {
            let candidate = format!("ep_{}", util::unique_hex(16));
            if !self.episodes.contains_key(&candidate)
                && !util::path_entry_exists(&self.episode_path(&candidate))?
            {
                return Ok(candidate);
            }
        }
    }

    /// 当前已加载 Episode 按实际持久化 JSON 格式序列化后的字节总数。
    pub(crate) fn persisted_state_bytes(&self) -> Result<u64> {
        let mut total = 0u64;
        for episode in self.episodes.values() {
            total = total
                .checked_add(persisted_json_len(episode)?)
                .ok_or_else(|| {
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

    fn upsert_episode(&mut self, episode: Episode) -> Result<()> {
        let new_bytes = if self.max_record_bytes.is_some() || self.record_budget.is_some() {
            Some(persisted_json_len(&episode)?)
        } else {
            None
        };
        if let (Some(limit), Some(bytes)) = (self.max_record_bytes, new_bytes) {
            if bytes > limit as u64 {
                return Err(MemoryError::QuotaExceeded(format!(
                    "Episode `{}` 的持久化 JSON 为 {bytes} 字节，超过 max_record_bytes={limit}",
                    episode.episode_id
                )));
            }
        }
        let budget_change = if let Some(budget) = self.record_budget.clone() {
            let new_bytes = new_bytes.expect("有聚合预算时一定计算了新字节数");
            let old_bytes = self
                .episodes
                .get(&episode.episode_id)
                .map(persisted_json_len)
                .transpose()?
                .unwrap_or(0);
            budget.check_replace(old_bytes, new_bytes)?;
            Some((budget, old_bytes, new_bytes))
        } else {
            None
        };
        if !self.episodes.contains_key(&episode.episode_id) {
            if let Some(limit) = self.max_docs_per_namespace {
                let count = self
                    .episodes
                    .values()
                    .filter(|existing| existing.namespace == episode.namespace)
                    .count();
                if count >= limit {
                    return Err(MemoryError::QuotaExceeded(format!(
                        "命名空间 `{}` 的 Episode 数已达 max_episodes_per_namespace={limit}，拒绝新建 `{}`",
                        episode.namespace, episode.episode_id
                    )));
                }
            }
        }
        let path = self.episode_path(&episode.episode_id);
        let identity = util::path_identity(&path);
        let occupied_by_other = self.episodes.keys().any(|id| {
            id != &episode.episode_id && util::path_identity(&self.episode_path(id)) == identity
        });
        let occupied_on_disk =
            !self.episodes.contains_key(&episode.episode_id) && util::path_entry_exists(&path)?;
        if self.protected_paths.contains(&identity) || occupied_by_other || occupied_on_disk {
            return Err(MemoryError::Corrupt(format!(
                "Episode 文件 {} 已被其它事件占用或无法作为正常事件加载（JSON 损坏、episode_id / 文件名不匹配或重复、文件名哈希碰撞）；拒绝覆盖，请先体检并备份后手动修复或清理",
                path.display()
            )));
        }
        util::write_json_atomic(&path, &episode)?;
        self.index
            .insert(episode.episode_id.clone(), build_index(&episode));
        self.episodes.insert(episode.episode_id.clone(), episode);
        if let Some((budget, old_bytes, new_bytes)) = budget_change {
            budget.commit_replace(old_bytes, new_bytes);
        }
        self.invalidate_search_cache();
        Ok(())
    }

    /// `correct` 会新增替代事件并更新旧事件；在第一次写盘前按两份最终记录的合计大小
    /// 检查单条上限与共享账本，避免第二条记录超限时第一条已经落盘。
    fn preflight_correction_quota(
        &self,
        replacement: &Episode,
        superseded: &Episode,
        original_bytes: u64,
    ) -> Result<()> {
        let replacement_bytes = persisted_json_len(replacement)?;
        let superseded_bytes = persisted_json_len(superseded)?;
        if let Some(limit) = self.max_record_bytes {
            for (label, bytes) in [
                ("替代事件", replacement_bytes),
                ("被更正事件", superseded_bytes),
            ] {
                if bytes > limit as u64 {
                    return Err(MemoryError::QuotaExceeded(format!(
                        "Episode 更正的{label}持久化 JSON 为 {bytes} 字节，超过 max_record_bytes={limit}"
                    )));
                }
            }
        }
        if let Some(budget) = &self.record_budget {
            let final_pair_bytes =
                replacement_bytes
                    .checked_add(superseded_bytes)
                    .ok_or_else(|| {
                        MemoryError::QuotaExceeded("知识 / Episode 合计字节数溢出".into())
                    })?;
            // 用两份最终记录替换批前那一条旧记录。
            budget.check_replace(original_bytes, final_pair_bytes)?;
        }
        Ok(())
    }

    /// 记录一条事件并原子写入单文件；写入失败不改内存。事件只追加、不覆盖已有 ID。
    pub fn record(&mut self, request: EpisodeRequest) -> Result<Episode> {
        let request = normalized_request(&request)?;
        let episode_id = match request.episode_id.clone() {
            Some(id) => {
                if self.episodes.contains_key(&id) {
                    return Err(MemoryError::InvalidInput(format!(
                        "episode_id `{id}` 已存在；事件只追加，不支持覆盖（更正请用 correct_episode）"
                    )));
                }
                if util::path_entry_exists(&self.episode_path(&id))? {
                    return Err(MemoryError::Corrupt(format!(
                        "{} 已存在但未能加载；拒绝覆盖可能是唯一副本的损坏事件文件",
                        self.episode_path(&id).display()
                    )));
                }
                id
            }
            None => self.next_episode_id()?,
        };
        self.validate_causality(&request, &episode_id)?;
        let episode = build_episode(episode_id, request, None);
        self.upsert_episode(episode.clone())?;
        Ok(episode)
    }

    /// 校验 `caused_by`：非空、不重复、不是自己、引用的事件必须已存在且在同一命名空间。
    fn validate_causality(&self, request: &EpisodeRequest, episode_id: &str) -> Result<()> {
        for cause in &request.caused_by {
            if cause == episode_id {
                return Err(MemoryError::InvalidInput(
                    "事件不能把自己列为因果前置".into(),
                ));
            }
            let Some(source) = self.episodes.get(cause) else {
                return Err(MemoryError::InvalidInput(format!(
                    "caused_by 引用的 Episode 不存在: {cause}"
                )));
            };
            if source.namespace != request.namespace {
                return Err(MemoryError::InvalidInput(format!(
                    "caused_by 引用的事件 {cause} 属于命名空间 {}，与当前事件命名空间 {} 不一致",
                    source.namespace, request.namespace
                )));
            }
        }
        Ok(())
    }

    /// 撤回一条事件：保留原文，只标记 `status = Retracted` 并记录原因 / 时间。
    ///
    /// 重复撤回且原因相同是幂等的（不改写第一次的审计时间）；已更正的事件不能再撤回，
    /// 已撤回的事件不能改成另一个原因——历史只追加，不覆盖。
    pub fn retract(
        &mut self,
        episode_id: &str,
        reason: &str,
        at: i64,
    ) -> Result<EpisodeCorrection> {
        let id = episode_id.trim();
        if id.is_empty() {
            return Err(MemoryError::InvalidInput(
                "episode_id 必须为非空字符串".into(),
            ));
        }
        let reason = required_trimmed(reason, "reason")?;
        let existing = self
            .episodes
            .get(id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("Episode 不存在: {id}")))?;
        match existing.status {
            EpisodeStatus::Retracted => {
                if existing.status_reason.as_deref() == Some(reason.as_str()) {
                    return Ok(EpisodeCorrection {
                        episode_id: id.to_string(),
                        superseded_by: None,
                        reason,
                        at: existing.status_changed_at.unwrap_or(at),
                    });
                }
                return Err(MemoryError::InvalidInput(format!(
                    "Episode `{id}` 已被撤回，不能改成不同原因（原原因：{}）",
                    existing.status_reason.as_deref().unwrap_or("")
                )));
            }
            EpisodeStatus::Superseded => {
                return Err(MemoryError::InvalidInput(format!(
                    "Episode `{id}` 已被更正，不能再撤回"
                )))
            }
            EpisodeStatus::Active => {}
        }
        let mut next = existing;
        next.status = EpisodeStatus::Retracted;
        next.status_reason = Some(reason.clone());
        next.status_changed_at = Some(at);
        next.revision = next.revision.saturating_add(1);
        self.upsert_episode(next)?;
        Ok(EpisodeCorrection {
            episode_id: id.to_string(),
            superseded_by: None,
            reason,
            at,
        })
    }

    /// 用一条新事件更正旧事件：新事件保留 `supersedes = Some(旧 ID)`，旧事件变成
    /// `status = Superseded` 并指向 `superseded_by = 新 ID`，原文与更正原因都保留。
    ///
    /// - 替代事件强制落在旧事件同一个命名空间（不允许借更正跨命名空间写入）；
    /// - 旧事件必须仍是 Active；已撤回 / 已更正的事件不能再次改成不同结果；
    /// - 相同参数重试是幂等的：若替代事件已写入而旧事件尚未标记（上次中途失败），
    ///   重试会复用内容相同、`supersedes` 指向旧事件的替代事件，再完成旧事件标记；
    /// - `at` 是这次更正使用的逻辑时钟值（记录在旧事件 `status_changed_at` 上）。
    pub fn correct(
        &mut self,
        episode_id: &str,
        mut replacement: EpisodeRequest,
        reason: &str,
        at: i64,
    ) -> Result<EpisodeCorrection> {
        let id = episode_id.trim().to_string();
        if id.is_empty() {
            return Err(MemoryError::InvalidInput(
                "episode_id 必须为非空字符串".into(),
            ));
        }
        let reason = required_trimmed(reason, "reason")?;
        let existing = self
            .episodes
            .get(&id)
            .cloned()
            .ok_or_else(|| MemoryError::NotFound(format!("Episode 不存在: {id}")))?;
        if existing.status == EpisodeStatus::Retracted {
            return Err(MemoryError::InvalidInput(format!(
                "Episode `{id}` 已被撤回，不能更正"
            )));
        }
        // 替代事件必须留在旧事件的命名空间里；忽略请求里的 namespace。
        replacement.namespace = existing.namespace.clone();
        let normalized = normalized_request(&replacement)?;
        if normalized.episode_id.as_deref() == Some(id.as_str()) {
            return Err(MemoryError::InvalidInput(
                "更正后的 Episode ID 不能与被更正事件相同".into(),
            ));
        }

        if existing.status == EpisodeStatus::Superseded {
            let target = existing.superseded_by.clone().ok_or_else(|| {
                MemoryError::Corrupt(format!(
                    "Episode `{id}` 标记为 superseded 但缺少 superseded_by"
                ))
            })?;
            let stored = self.episodes.get(&target).cloned().ok_or_else(|| {
                MemoryError::Corrupt(format!(
                    "Episode `{id}` 的更正指向不存在的替代事件 `{target}`"
                ))
            })?;
            let mut expected = normalized.clone();
            if expected.episode_id.is_none() {
                expected.episode_id = Some(target.clone());
            }
            if existing.status_reason.as_deref() == Some(reason.as_str())
                && expected.episode_id.as_deref() == Some(target.as_str())
                && matches_replacement(&expected, &stored, &id)
            {
                return Ok(EpisodeCorrection {
                    episode_id: id,
                    superseded_by: Some(target),
                    reason,
                    at: existing.status_changed_at.unwrap_or(at),
                });
            }
            return Err(MemoryError::InvalidInput(format!(
                "Episode `{id}` 已被更正为不同结果，不能再次改成另一个版本"
            )));
        }

        // 旧事件仍是 Active。先看替代事件是否已因上次部分失败而存在（相同内容 → 复用）。
        let mut retry_id: Option<String> = None;
        if let Some(new_id) = normalized.episode_id.as_deref() {
            if new_id == id {
                return Err(MemoryError::InvalidInput(
                    "更正后的 Episode ID 不能与被更正事件相同".into(),
                ));
            }
            if let Some(stored) = self.episodes.get(new_id) {
                if matches_replacement(&normalized, stored, &id) {
                    retry_id = Some(new_id.to_string());
                } else {
                    return Err(MemoryError::InvalidInput(format!(
                        "episode_id `{new_id}` 已存在；事件只追加，不支持覆盖"
                    )));
                }
            } else if util::path_entry_exists(&self.episode_path(new_id))? {
                return Err(MemoryError::Corrupt(format!(
                    "{} 已存在但未能加载；拒绝覆盖可能是唯一副本的损坏事件文件",
                    self.episode_path(new_id).display()
                )));
            }
        } else if let Some(stored) = self.episodes.values().find(|candidate| {
            candidate.status == EpisodeStatus::Active
                && candidate.supersedes.as_deref() == Some(id.as_str())
                && matches_replacement(&normalized, candidate, &id)
        }) {
            retry_id = Some(stored.episode_id.clone());
        }

        let replacement_is_new = retry_id.is_none();
        let replacement_episode = match retry_id {
            Some(retry_id) => self.episodes.get(&retry_id).cloned().ok_or_else(|| {
                MemoryError::Corrupt(format!("Episode `{retry_id}` 在更正重试时消失"))
            })?,
            None => {
                let new_id = match normalized.episode_id.clone() {
                    Some(new_id) => new_id,
                    None => self.next_episode_id()?,
                };
                self.validate_causality(&normalized, &new_id)?;
                build_episode(new_id, normalized, Some(id.clone()))
            }
        };

        let original_bytes = if replacement_is_new {
            Some(persisted_json_len(&existing)?)
        } else {
            None
        };
        let mut next = existing;
        next.status = EpisodeStatus::Superseded;
        next.status_reason = Some(reason.clone());
        next.status_changed_at = Some(at);
        next.superseded_by = Some(replacement_episode.episode_id.clone());
        next.revision = next.revision.saturating_add(1);
        if let Some(original_bytes) = original_bytes {
            self.preflight_correction_quota(&replacement_episode, &next, original_bytes)?;
            self.upsert_episode(replacement_episode.clone())?;
        }
        self.upsert_episode(next)?;
        Ok(EpisodeCorrection {
            episode_id: id,
            superseded_by: Some(replacement_episode.episode_id),
            reason,
            at,
        })
    }

    /// 按 ID 取事件（包含已撤回 / 已更正的旧事件）。
    pub fn get(&self, episode_id: &str) -> Option<&Episode> {
        self.episodes.get(episode_id)
    }

    /// 列出全部事件（可按命名空间过滤；包含撤回 / 更正的旧事件），按发生时间、保存时间、ID 升序。
    pub fn list(&self, namespace: Option<&str>) -> Vec<Episode> {
        let mut episodes: Vec<Episode> = self
            .episodes
            .values()
            .filter(|episode| namespace.is_none_or(|wanted| episode.namespace == wanted))
            .cloned()
            .collect();
        episodes.sort_by(|a, b| {
            a.occurred_at
                .cmp(&b.occurred_at)
                .then_with(|| compare_recorded_at(&a.recorded_at, &b.recorded_at))
                .then_with(|| a.episode_id.cmp(&b.episode_id))
        });
        episodes
    }

    /// 删除一条事件（硬删除）：先删磁盘文件，成功后再移除内存索引。
    ///
    /// 若该 ID 的规范路径是损坏 / 错绑的受保护文件，拒绝删除（请备份后手动修复）。
    /// 不存在时返回 `false`。
    pub fn remove(&mut self, episode_id: &str) -> Result<bool> {
        let path = self.episode_path(episode_id);
        if self.protected_paths.contains(&util::path_identity(&path))
            && !self.episodes.contains_key(episode_id)
        {
            return Err(MemoryError::Corrupt(format!(
                "Episode `{episode_id}` 的规范路径是损坏或错绑的受保护文件，不能只删这一个路径；请备份后手动修复"
            )));
        }
        let old_bytes = if self.record_budget.is_some() {
            self.episodes
                .get(episode_id)
                .map(persisted_json_len)
                .transpose()?
                .unwrap_or(0)
        } else {
            0
        };
        let file_existed = match fs::remove_file(&path) {
            Ok(()) => true,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(err) => return Err(err.into()),
        };
        let was_loaded = self.episodes.remove(episode_id).is_some();
        self.index.remove(episode_id);
        if was_loaded {
            if let Some(budget) = &self.record_budget {
                budget.release(old_bytes);
            }
        }
        self.invalidate_search_cache();
        Ok(was_loaded || file_existed)
    }

    /// 仅清空内存视图，供 `MemoryHub::clear_all` 提交后调用。
    pub(crate) fn reset_after_clear(&mut self) {
        self.episodes.clear();
        self.index.clear();
        self.protected_paths.clear();
        self.invalidate_search_cache();
    }

    fn invalidate_search_cache(&mut self) {
        self.search_cache.get_mut().entries.clear();
    }

    /// 事件总数（包含撤回 / 更正的旧事件）。
    pub fn len(&self) -> usize {
        self.episodes.len()
    }

    /// 是否没有任何事件。
    pub fn is_empty(&self) -> bool {
        self.episodes.is_empty()
    }

    /// 各命名空间的事件数量（包含旧事件）。
    pub fn namespace_stats(&self) -> BTreeMap<String, usize> {
        let mut stats = BTreeMap::new();
        for episode in self.episodes.values() {
            *stats.entry(episode.namespace.clone()).or_insert(0) += 1;
        }
        stats
    }

    /// 宿主全权检索事件：返回命中（已截断到 `top_k`）。
    pub fn search(&self, query: &str, options: &EpisodeSearchOptions) -> Result<Vec<EpisodeHit>> {
        Ok(self.search_scoped(query, options, None)?.hits)
    }

    /// 受限检索：`readable = None` 表示宿主全权（不隐藏）；`Some(set)` 只返回集合内
    /// 命名空间的命中，`hidden` 只给不可读命名空间里本应命中的数量（截断前统计）。
    pub fn search_scoped(
        &self,
        query: &str,
        options: &EpisodeSearchOptions,
        readable: Option<&BTreeSet<String>>,
    ) -> Result<EpisodeSearchOutcome> {
        // 规范化后的标签集合同时用于过滤与缓存键，避免 trim / 重复造成等价条件重复计算。
        let mut options = options.clone();
        if options
            .required_tags
            .iter()
            .any(|tag| tag.trim().is_empty())
        {
            return Err(MemoryError::InvalidInput(
                "required_tags 不能包含空白标签".into(),
            ));
        }
        for tag in &mut options.required_tags {
            *tag = tag.trim().to_string();
        }
        options.required_tags.sort();
        options.required_tags.dedup();
        let top_k = self.validate_search_options(&options)?;
        let cache_key = EpisodeSearchCacheKey {
            query: query.to_string(),
            top_k,
            options: options.clone(),
            readable: readable.map(|allowed| allowed.iter().cloned().collect()),
        };
        if let Some(outcome) = self.search_cache.borrow_mut().get(&cache_key) {
            return Ok(outcome);
        }
        let ranked = self.rank(query, &options)?;
        let outcome = match readable {
            None => {
                let mut hits = ranked;
                hits.truncate(top_k);
                EpisodeSearchOutcome { hits, hidden: 0 }
            }
            Some(readable) => {
                let hidden = ranked
                    .iter()
                    .filter(|hit| !readable.contains(&hit.episode.namespace))
                    .count();
                let hits = ranked
                    .into_iter()
                    .filter(|hit| readable.contains(&hit.episode.namespace))
                    .take(top_k)
                    .collect();
                EpisodeSearchOutcome { hits, hidden }
            }
        };
        self.search_cache
            .borrow_mut()
            .put(cache_key, outcome.clone());
        Ok(outcome)
    }

    /// 先校验 `top_k` 等选项，返回截断前的 `top_k`。
    fn validate_search_options(&self, options: &EpisodeSearchOptions) -> Result<usize> {
        let top_k = options.top_k.unwrap_or(DEFAULT_EPISODE_TOP_K);
        if top_k == 0 {
            return Err(MemoryError::InvalidInput("top_k 必须大于 0".into()));
        }
        if let Some(namespace) = &options.namespace {
            validate_namespace_name(namespace)?;
        }
        if let (Some(from), Some(to)) = (options.from_occurred_at, options.to_occurred_at) {
            if from > to {
                return Err(MemoryError::InvalidInput(
                    "from_occurred_at 不能大于 to_occurred_at".into(),
                ));
            }
        }
        if let Some(importance) = options.min_importance {
            validate_importance(importance)?;
        }
        for participant in &options.participants {
            if participant.trim().is_empty() {
                return Err(MemoryError::InvalidInput(
                    "participant 过滤条件必须为非空字符串".into(),
                ));
            }
        }
        for assignment in &options.participant_roles {
            if assignment.participant.trim().is_empty() {
                return Err(MemoryError::InvalidInput(
                    "participant_roles 过滤条件的参与者必须为非空字符串".into(),
                ));
            }
        }
        Ok(top_k)
    }

    /// 按选项过滤 + 打分 + 排序，**不截断**（供 search / search_scoped 共用）。
    fn rank(&self, query: &str, options: &EpisodeSearchOptions) -> Result<Vec<EpisodeHit>> {
        let trimmed = query.trim();
        let query_tokens = text::tokenize(trimmed);
        if !trimmed.is_empty() && query_tokens.is_empty() {
            return Ok(Vec::new());
        }
        let terms: Vec<String> = {
            let mut unique: HashSet<String> = HashSet::new();
            let mut terms = Vec::new();
            for token in &query_tokens {
                if unique.insert(token.clone()) {
                    terms.push(token.clone());
                }
            }
            terms.sort();
            terms
        };
        let filter_participants: Vec<String> = options
            .participants
            .iter()
            .map(|participant| text::canonical_text(participant.trim()))
            .collect();
        let filter_tags: Vec<&str> = options.required_tags.iter().map(String::as_str).collect();
        let filter_roles: Vec<(String, EpisodeRole)> = options
            .participant_roles
            .iter()
            .map(|assignment| {
                (
                    text::canonical_text(assignment.participant.trim()),
                    assignment.role,
                )
            })
            .collect();
        let filter_location = options.location.as_deref().map(text::canonical_text);
        let filter_kind = options.kind.as_deref().map(text::canonical_text);

        let candidates: Vec<&Episode> = self
            .episodes
            .values()
            .filter(|episode| {
                options
                    .namespace
                    .as_deref()
                    .is_none_or(|wanted| episode.namespace == wanted)
                    && filter_location.as_ref().is_none_or(|location| {
                        episode
                            .location
                            .as_ref()
                            .is_some_and(|value| canonical_equals(location, value))
                    })
                    && filter_kind
                        .as_ref()
                        .is_none_or(|kind| canonical_equals(kind, &episode.kind))
                    && options
                        .from_occurred_at
                        .is_none_or(|from| episode.occurred_at >= from)
                    && options
                        .to_occurred_at
                        .is_none_or(|to| episode.occurred_at <= to)
                    && options
                        .min_importance
                        .is_none_or(|min| episode.importance >= min)
                    && (options.include_withdrawn || episode.status == EpisodeStatus::Active)
                    && filter_tags
                        .iter()
                        .all(|required| episode.tags.iter().any(|actual| actual == required))
                    && filter_participants.iter().all(|required| {
                        episode
                            .participants
                            .iter()
                            .any(|actual| canonical_equals(required, actual))
                    })
                    && filter_roles.iter().all(|(participant, role)| {
                        episode.participant_roles.iter().any(|actual| {
                            actual.role == *role
                                && canonical_equals(participant, &actual.participant)
                        })
                    })
            })
            .collect();

        let mut document_frequency: HashMap<&str, usize> = HashMap::new();
        if !terms.is_empty() {
            for term in &terms {
                let frequency = candidates
                    .iter()
                    .filter(|episode| {
                        self.index
                            .get(&episode.episode_id)
                            .is_some_and(|index| index.tf.contains_key(term))
                    })
                    .count();
                document_frequency.insert(term, frequency);
            }
        }
        let count = candidates.len() as f64;
        let average_length = if candidates.is_empty() {
            0.0
        } else {
            candidates
                .iter()
                .map(|episode| {
                    self.index
                        .get(&episode.episode_id)
                        .map_or(0, |index| index.len) as f64
                })
                .sum::<f64>()
                / count
        };

        let mut hits = Vec::new();
        for episode in candidates {
            let score = if terms.is_empty() {
                0.0
            } else {
                let Some(index) = self.index.get(&episode.episode_id) else {
                    continue;
                };
                let mut score = 0.0;
                for term in &terms {
                    let tf = *index.tf.get(term).unwrap_or(&0) as f64;
                    if tf == 0.0 {
                        continue;
                    }
                    let df = *document_frequency.get(term.as_str()).unwrap_or(&0) as f64;
                    let idf = (1.0 + (count - df + 0.5) / (df + 0.5)).ln();
                    let length_norm = 1.0 - BM25_B + BM25_B * index.len as f64 / average_length;
                    score += idf * (tf * (BM25_K1 + 1.0)) / (tf + BM25_K1 * length_norm);
                }
                if score <= 0.0 {
                    continue;
                }
                score
            };
            hits.push(EpisodeHit {
                episode: episode.clone(),
                score,
                snippet: text::snippet(&episode.summary, &query_tokens, SNIPPET_MAX_CHARS),
            });
        }
        hits.sort_by(|a, b| {
            let relevance = if terms.is_empty() {
                // 空查询是“最近发生了什么”的浏览：发生时间优先，其次重要度。
                b.episode
                    .occurred_at
                    .cmp(&a.episode.occurred_at)
                    .then_with(|| b.episode.importance.cmp(&a.episode.importance))
            } else {
                b.score
                    .total_cmp(&a.score)
                    .then_with(|| b.episode.importance.cmp(&a.episode.importance))
                    .then_with(|| b.episode.occurred_at.cmp(&a.episode.occurred_at))
            };
            relevance
                .then_with(|| compare_recorded_at(&b.episode.recorded_at, &a.episode.recorded_at))
                .then_with(|| a.episode.episode_id.cmp(&b.episode.episode_id))
        });
        Ok(hits)
    }
}

fn build_episode(
    episode_id: String,
    request: EpisodeRequest,
    supersedes: Option<String>,
) -> Episode {
    Episode {
        episode_id,
        namespace: request.namespace,
        occurred_at: request.occurred_at,
        summary: request.summary,
        kind: request.kind,
        participants: request.participants,
        participant_roles: request.participant_roles,
        caused_by: request.caused_by,
        location: request.location,
        importance: request.importance,
        tags: request.tags,
        source: request.source,
        details: request.details,
        status: EpisodeStatus::Active,
        status_reason: None,
        status_changed_at: None,
        superseded_by: None,
        supersedes,
        revision: 1,
        recorded_at: util::now_timestamp(),
    }
}

/// 校验并规范化请求字段（trim、去重、角色参与者并入 participants、因果引用去重）。
fn normalized_request(request: &EpisodeRequest) -> Result<EpisodeRequest> {
    validate_namespace_name(&request.namespace)?;
    validate_importance(request.importance)?;
    let episode_id = match &request.episode_id {
        Some(id) => {
            let id = id.trim();
            if id.is_empty() {
                return Err(MemoryError::InvalidInput(
                    "episode_id 必须为非空字符串".into(),
                ));
            }
            Some(id.to_string())
        }
        None => None,
    };
    let mut participants = normalized_list(request.participants.clone(), "participant")?;
    let participant_roles =
        normalized_participant_roles(request.participant_roles.clone(), &mut participants)?;
    let caused_by = normalized_episode_refs(request.caused_by.clone(), "caused_by")?;
    Ok(EpisodeRequest {
        episode_id,
        occurred_at: request.occurred_at,
        summary: required_trimmed(&request.summary, "summary")?,
        kind: required_trimmed(&request.kind, "kind")?,
        namespace: request.namespace.clone(),
        participants,
        participant_roles,
        caused_by,
        location: normalized_optional(request.location.clone(), "location")?,
        importance: request.importance,
        tags: normalized_list(request.tags.clone(), "tag")?,
        source: normalized_optional(request.source.clone(), "source")?,
        details: request.details.clone(),
    })
}

/// 判断一个已存 Episode 是否就是某个规范化请求（且是 `old` 的 Active 替代）。
fn matches_replacement(request: &EpisodeRequest, episode: &Episode, old_id: &str) -> bool {
    episode.status == EpisodeStatus::Active
        && episode.supersedes.as_deref() == Some(old_id)
        && request
            .episode_id
            .as_deref()
            .is_none_or(|id| id == episode.episode_id)
        && episode.namespace == request.namespace
        && episode.occurred_at == request.occurred_at
        && episode.summary == request.summary
        && episode.kind == request.kind
        && episode.participants == request.participants
        && episode.participant_roles == request.participant_roles
        && episode.caused_by == request.caused_by
        && episode.location == request.location
        && episode.importance == request.importance
        && episode.tags == request.tags
        && episode.source == request.source
        && episode.details == request.details
}

fn required_trimmed(value: &str, field: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(MemoryError::InvalidInput(format!(
            "{field} 必须为非空字符串"
        )));
    }
    Ok(trimmed.to_string())
}

fn normalized_optional(value: Option<String>, field: &str) -> Result<Option<String>> {
    match value {
        Some(value) => Ok(Some(required_trimmed(&value, field)?)),
        None => Ok(None),
    }
}

fn normalized_list(values: Vec<String>, field: &str) -> Result<Vec<String>> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for value in values {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(MemoryError::InvalidInput(format!(
                "{field} 必须为非空字符串"
            )));
        }
        let canonical = text::canonical_text(trimmed);
        if seen.insert(canonical) {
            result.push(trimmed.to_string());
        }
    }
    Ok(result)
}

fn normalized_participant_roles(
    values: Vec<EpisodeParticipantRole>,
    participants: &mut Vec<String>,
) -> Result<Vec<EpisodeParticipantRole>> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for assignment in values {
        let participant = assignment.participant.trim();
        if participant.is_empty() {
            return Err(MemoryError::InvalidInput(
                "participant_roles.participant 必须为非空字符串".into(),
            ));
        }
        if seen.insert((text::canonical_text(participant), assignment.role)) {
            if !participants
                .iter()
                .any(|existing| canonical_equals(existing, participant))
            {
                participants.push(participant.to_string());
            }
            result.push(EpisodeParticipantRole::new(participant, assignment.role));
        }
    }
    Ok(result)
}

fn normalized_episode_refs(values: Vec<String>, field: &str) -> Result<Vec<String>> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for value in values {
        let value = value.trim();
        if value.is_empty() {
            return Err(MemoryError::InvalidInput(format!(
                "{field} 必须为非空 Episode ID"
            )));
        }
        if !seen.insert(value.to_string()) {
            return Err(MemoryError::InvalidInput(format!(
                "{field} 重复引用 `{value}`"
            )));
        }
        result.push(value.to_string());
    }
    Ok(result)
}

fn canonical_equals(left: &str, right: &str) -> bool {
    text::canonical_text(left) == text::canonical_text(right)
}

/// 保存时间是带时区偏移的 RFC 3339 字符串；按绝对时刻比较，无效时间戳统一排在最后。
fn compare_recorded_at(left: &str, right: &str) -> std::cmp::Ordering {
    let instant = |value: &str| {
        chrono::DateTime::parse_from_rfc3339(value)
            .ok()
            .map(|time| (time.timestamp(), time.timestamp_subsec_nanos()))
    };
    match (instant(left), instant(right)) {
        (Some(left_instant), Some(right_instant)) => left_instant
            .cmp(&right_instant)
            .then_with(|| left.cmp(right)),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => left.cmp(right),
    }
}

fn build_index(episode: &Episode) -> EpisodeIndex {
    let mut tokens = text::tokenize(&episode.summary);
    tokens.extend(text::tokenize(&episode.kind));
    if let Some(location) = &episode.location {
        tokens.extend(text::tokenize(location));
    }
    for participant in &episode.participants {
        tokens.extend(text::tokenize(participant));
    }
    for tag in &episode.tags {
        tokens.extend(text::tokenize(tag));
    }
    let len = tokens.len();
    EpisodeIndex {
        tf: text::token_frequencies(&tokens),
        len,
    }
}
