//! `agfm` — AGFM Core 的命令行入口。
#![forbid(unsafe_code)]

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use serde::Serialize;
use serde_json::{json, Value};

use agfm_core::{
    AccessRight, ArchiveCategory, AssociationOptions, BehaviorStatus, CoarseType, ConceptRequest,
    Config, ConsolidationPolicy, DecisionRequest, EpisodeParticipantRole, EpisodeRequest,
    EpisodeRole, EpisodeSearchOptions, EpisodeStatus, EvidenceOptions, EvidencePack, GrantRequest,
    KnowledgeUpdate, LifecycleArchiveReason, LifecyclePolicy, LifecycleStatus, MemoryError,
    MemoryHub, MemoryRestoreOptions, PassageHit, Provenance, RelationRequest, RememberRequest,
    RememberStatus, RiskLevel, SearchMode, SearchOptions, StageOptions, VerifyStatus,
};

#[derive(Parser, Debug)]
#[command(
    name = "agfm",
    version,
    about = "AGFM Core — 本地优先、可审查的分层记忆引擎 CLI",
    long_about = "把本地 AI 应用与 Agent 的记忆存成可读的 JSON 与 JSONL。\n数据目录默认是 ./agfm_core_data，可用 -w / --workspace 或环境变量 AGFM_WORKSPACE 指定。"
)]
struct Cli {
    /// workspace 数据目录
    #[arg(
        short = 'w',
        long,
        global = true,
        env = "AGFM_WORKSPACE",
        default_value = "agfm_core_data"
    )]
    workspace: PathBuf,

    /// 以 JSON 输出到 stdout
    #[arg(long, global = true)]
    json: bool,

    /// 能力令牌：只允许访问知识层、Episode 与概念图（checkpoint 等宿主命令拒绝）
    #[arg(long, global = true, env = "AGFM_TOKEN", hide_env_values = true)]
    token: Option<String>,

    /// 本次打开的活动上下文窗口上限（token 估算值）；覆盖默认 128000，不持久化配置
    #[arg(long, global = true, env = "AGFM_CONTEXT_MAX_TOKENS")]
    context_max_tokens: Option<usize>,

    /// 本次打开的上下文超限时一次淘汰最旧内容的比例，取值 (0, 1]；覆盖默认 0.5，不持久化配置
    #[arg(long, global = true, env = "AGFM_CONTEXT_EVICTION_RATIO")]
    context_eviction_ratio: Option<f64>,

    /// 关闭 JSONL 追加后的逐条 sync_data，换取吞吐；默认每条成功追加都同步到稳定存储
    #[arg(
        long,
        global = true,
        env = "AGFM_NO_SYNC_JSONL_WRITES",
        action = clap::ArgAction::SetTrue
    )]
    no_sync_jsonl_writes: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// 写入一条临时流水（同时进入上下文窗口）
    Stage {
        /// 粗分类
        kind: CoarseType,
        /// 流水内容
        content: String,
        /// 来源标识，如 gui / dialogue / agent
        #[arg(long, default_value = "")]
        source: String,
        /// 风险等级
        #[arg(long)]
        risk: Option<RiskLevel>,
        /// 验证状态
        #[arg(long)]
        verify: Option<VerifyStatus>,
        /// 附加元数据 JSON（或 @文件）
        #[arg(long)]
        metadata: Option<String>,
    },
    /// 查看临时流水（只显示最新的 N 条，按时间顺序输出）
    Log {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// 只读检索 staging 与 archival 的原始流水（宿主命令，不提炼知识）
    HistorySearch {
        /// 要在原始流水正文中查找的词面查询
        query: String,
        /// 最多返回的命中条数
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// 单次查询最多读取的原始 JSONL 字节数（默认 32 MiB）
        #[arg(long)]
        max_scan_bytes: Option<usize>,
        /// 单次查询最多检查的非空历史行数，含重复、损坏行与 marker（默认 50000）
        #[arg(long)]
        max_records: Option<usize>,
    },
    /// 把临时流水归档到分类文件（幂等，可重复调用）
    Archive {
        /// 只写入指定分类（默认按粗分类自动路由）
        #[arg(long)]
        category: Option<ArchiveCategory>,
    },
    /// 精确状态快照
    Snapshot {
        #[command(subcommand)]
        command: SnapshotCommand,
    },
    /// 全量记忆检查点与时间线分支（与只恢复状态快照的 snapshot 不同）
    Checkpoint {
        #[command(subcommand)]
        command: CheckpointCommand,
    },
    /// 写入一条知识（默认是未确认的模型自述，相似内容会要求确认）
    Remember {
        /// 知识正文
        text: String,
        /// 分类
        #[arg(long, default_value = "general")]
        category: String,
        /// 目标命名空间（默认 default）
        #[arg(long)]
        namespace: Option<String>,
        /// 显式 doc_id
        #[arg(long)]
        doc_id: Option<String>,
        /// 来源标识
        #[arg(long)]
        source: Option<String>,
        /// 来源可信层级（默认 model）
        #[arg(long)]
        provenance: Option<Provenance>,
        /// 标记为已确认（宿主确认过的事实）
        #[arg(long)]
        verified: bool,
        /// 置信度 0~1
        #[arg(long)]
        confidence: Option<f64>,
        /// 标签，可重复
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        /// 概念引用 ID，可重复（概念关系图的联想入口）
        #[arg(long = "concept", value_name = "CONCEPT_ID")]
        concepts: Vec<String>,
        /// 确认覆盖 / 更新冲突报告里的已有条目
        #[arg(long)]
        confirm: bool,
        /// 重要度 1~5（默认 3）；只影响生命周期策略，不改变检索排名
        #[arg(long, default_value_t = 3)]
        importance: u8,
        /// 固定住，跳过自动生命周期归档
        #[arg(long)]
        pinned: bool,
        /// 显式 TTL（逻辑时钟单位，必须 > 0；从 last-reinforced-at 起算，每次强化续期）
        #[arg(long)]
        ttl: Option<i64>,
        /// 初始强化锚点（逻辑时钟值；不设则文档不衰减、TTL 不生效，直到一次 knowledge reinforce）
        #[arg(long)]
        last_reinforced_at: Option<i64>,
        /// 主张键（同命名空间的单值槽位；普通知识不设置）
        #[arg(long)]
        claim_key: Option<String>,
        /// 主张生效的逻辑时间下界（含）
        #[arg(long)]
        valid_from: Option<i64>,
        /// 主张失效的逻辑时间上界（不含）
        #[arg(long)]
        valid_until: Option<i64>,
        /// 显式取代的当前链尾主张 doc_id（需要 --claim-key 与 --valid-from）
        #[arg(long)]
        supersedes: Option<String>,
    },
    /// 检索知识（默认 hybrid：BM25 + 本地哈希向量 RRF 融合）
    Recall {
        /// 查询文本
        query: String,
        /// 返回条数
        #[arg(long)]
        top_k: Option<usize>,
        /// 只在指定分类内检索
        #[arg(long)]
        category: Option<String>,
        /// 必须出现的标签（可重复；多个标签是 AND）
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        /// 只在指定命名空间内检索
        #[arg(long)]
        namespace: Option<String>,
        /// 检索模式
        #[arg(long, default_value = "hybrid")]
        mode: SearchMode,
        /// 连已软归档的知识一起检索（默认只搜 Active）
        #[arg(long)]
        include_archived: bool,
        /// 改做长文档窗口级检索（只支持 --mode bm25；--top-k 限制窗口条数）
        #[arg(long)]
        passages: bool,
        /// passage 模式每窗 Unicode 字符数
        #[arg(long)]
        passage_chars: Option<usize>,
        /// passage 模式相邻窗口重叠字符数
        #[arg(long)]
        passage_overlap: Option<usize>,
        /// 逻辑时间点：只检索当时有效且未被已生效取代遮蔽的主张
        #[arg(long)]
        as_of: Option<i64>,
    },
    /// 在 token 预算内组织知识、passage、Episode 与图关联的可解释证据包（只读）
    Evidence {
        /// 查询文本
        query: String,
        /// 证据正文的估算 token 总预算（必须大于 0）
        #[arg(long)]
        token_budget: usize,
        /// 最多返回的证据条数
        #[arg(long, default_value_t = 12)]
        top_k: usize,
        /// 每个来源通道的候选上限（默认 32）
        #[arg(long)]
        candidate_limit: Option<usize>,
        /// 只在指定命名空间内回忆（带令牌时仍须获该命名空间 read）
        #[arg(long)]
        namespace: Option<String>,
        /// 知识整条检索模式
        #[arg(long, default_value = "hybrid")]
        mode: SearchMode,
        /// 连已软归档知识一起纳入
        #[arg(long)]
        include_archived: bool,
        /// 所有来源都必须出现的标签，可重复（AND）
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        /// 不加入 passage 通道
        #[arg(long)]
        no_passages: bool,
        /// 不加入 Episode 通道
        #[arg(long)]
        no_episodes: bool,
        /// 不加入图关联通道
        #[arg(long)]
        no_graph: bool,
        /// 图关联最大跳数（1..=8）
        #[arg(long, default_value_t = 2)]
        graph_max_hops: usize,
        /// passage 每窗 Unicode 字符数
        #[arg(long, default_value_t = 400)]
        passage_chars: usize,
        /// passage 相邻窗口重叠字符数
        #[arg(long, default_value_t = 80)]
        passage_overlap: usize,
        /// 逻辑当前时间（用于新鲜度评分）
        #[arg(long)]
        now: Option<i64>,
        /// 逻辑时间的新鲜度半衰期（与 --now 同时提供才生效）
        #[arg(long)]
        recency_half_life: Option<i64>,
        /// 逻辑时间点：只纳入当时有效且未被已生效取代遮蔽的知识 / passage / 图关联
        #[arg(long)]
        as_of: Option<i64>,
        /// 仅纳入 trust 权重不低于该值的候选（0.0～1.0，含端点）；1.0 只留已确认知识，排除未确认说法和中性 Episode
        #[arg(long)]
        min_trust: Option<f64>,
        /// 输出供模型阅读的证据文本，并把图路径解析成概念名称、关系类型、方向与权重；不能用 --json
        #[arg(long)]
        prompt: bool,
        /// 追加一条宿主生成的查询变体（可重复）；与主查询分别召回后跨查询去重并共用一次预算，不调用模型
        #[arg(long = "query-variant", value_name = "QUERY")]
        query_variants: Vec<String>,
    },
    /// 审计由 Episode 证据支撑的知识，并可显式软归档隔离失效派生知识（宿主命令）
    Derived {
        #[command(subcommand)]
        command: DerivedCommand,
    },
    /// 查看一个主张槽位的完整取代链时间线（宿主 / 只读）
    Timeline {
        /// 主张键（非空）
        claim_key: String,
        /// 命名空间
        #[arg(long, default_value = "default")]
        namespace: String,
    },
    /// 运行一次确定性维护：派生隔离、Episode 巩固、生命周期软归档（宿主命令）
    Maintain {
        /// 维护策略 JSON 文件路径：{now, consolidation?, lifecycle?, quarantine_invalid_derived}
        #[arg(long, value_name = "FILE")]
        policy: PathBuf,
    },
    /// 定向硬擦除知识、证据引用与副本并返回统一残留报告（宿主命令，不可逆）
    Erase {
        /// 要擦除的知识文档 ID
        doc_id: String,
    },
    /// 长文档固定窗口检索（仅 BM25；返回字符偏移可核对的 PassageHit）
    Passage {
        /// 查询文本
        query: String,
        /// 返回窗口条数
        #[arg(long)]
        top_k: Option<usize>,
        /// 只在指定分类内检索
        #[arg(long)]
        category: Option<String>,
        /// 必须出现的标签，可重复（多个标签是 AND）
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        /// 只在指定命名空间内检索
        #[arg(long)]
        namespace: Option<String>,
        /// 连已软归档的知识一起检索（默认只搜 Active）
        #[arg(long)]
        include_archived: bool,
        /// 每窗 Unicode 字符数（默认 400）
        #[arg(long, default_value_t = 400)]
        passage_chars: usize,
        /// 相邻窗口重叠字符数（必须小于 --passage-chars；默认 80）
        #[arg(long, default_value_t = 80)]
        passage_overlap: usize,
        /// 逻辑时间点：只检索当时有效且未被已生效取代遮蔽的主张
        #[arg(long)]
        as_of: Option<i64>,
    },
    /// 查看 / 确认 / 删除知识
    Knowledge {
        #[command(subcommand)]
        command: KnowledgeCommand,
    },
    /// 正反合决策审查（结构闸门：不可逆拒绝；可逆须给出恢复路径）
    Decide {
        /// 决策内容
        decision: String,
        /// 风险等级
        #[arg(long)]
        risk: RiskLevel,
        /// 正面理由（支持做）
        #[arg(long)]
        thesis: Option<String>,
        /// 反面理由（反对 / 风险）
        #[arg(long)]
        antithesis: Option<String>,
        /// 操作是否不可逆：true / false
        #[arg(long, value_name = "true|false")]
        irreversible: Option<bool>,
        /// 若可逆：如何回滚 / 恢复
        #[arg(long)]
        recoverable_via: Option<String>,
    },
    /// 行为三态（in_progress / done / retired）
    Behavior {
        #[command(subcommand)]
        command: BehaviorCommand,
    },
    /// 有上界的上下文窗口
    Context {
        #[command(subcommand)]
        command: ContextCommand,
    },
    /// 归档 + 清理过期临时流水 + 统计
    Cleanup,
    /// 打印总览统计
    Stats,
    /// 按区域查看 workspace 实际磁盘占用（只读；不是配额）
    Usage,
    /// 数据体检（发现坏行 / 坏文件时退出码为 2）
    Doctor {
        /// 未恢复事务目录年龄达到该秒数时标为 stale（只影响告警，不自动清理）
        #[arg(
            long,
            default_value_t = agfm_core::DEFAULT_TRANSACTION_RESIDUE_ALERT_AFTER_SECONDS,
            value_name = "SECONDS"
        )]
        stale_transactions_after: u64,
    },
    /// 打开已初始化的 workspace 完成中断事务恢复后重新体检（会修改数据；不接受令牌）
    Recover,
    /// 清空全部业务数据（必须显式加 --yes）
    ClearAll {
        #[arg(long)]
        yes: bool,
    },
    /// 命名空间：OS 方向访问控制的地址空间
    Namespace {
        #[command(subcommand)]
        command: NamespaceCommand,
    },
    /// 能力令牌：可撤销、可过期的受限访问凭证
    Capability {
        #[command(subcommand)]
        command: CapabilityCommand,
    },
    /// 显式生命周期清理：按逻辑时钟预览 / 软归档衰减到阈值或 TTL 到期的知识（不删除）
    Lifecycle {
        /// 本次评估使用的逻辑时钟值
        now: i64,
        /// 距上次强化多少个时钟单位衰减一级（必须 > 0）
        #[arg(long)]
        stale_after: i64,
        /// 衰减后的有效重要度不高于此值时归档；0 关闭因衰减归档
        #[arg(long, default_value_t = 1)]
        archive_at_or_below: u8,
        /// 不归档 TTL 已到期的知识（默认会归档）
        #[arg(long)]
        keep_expired: bool,
        /// 真正写盘归档；不加时只预览、不改动
        #[arg(long)]
        apply: bool,
    },
    /// 通用事件记忆（Episode）：发生了什么、谁参与、直接因果、撤回 / 更正与显式巩固
    Episode {
        #[command(subcommand)]
        command: EpisodeCommand,
    },
    /// 概念关系图（0.5）：概念节点、有类型 / 权重关系、有界多跳联想
    Graph {
        #[command(subcommand)]
        command: GraphCommand,
    },
}

#[derive(Subcommand, Debug)]
enum SnapshotCommand {
    /// 创建快照
    Create {
        /// 快照名称
        name: String,
        /// 状态 JSON 对象（或 @文件）
        #[arg(long)]
        state: Option<String>,
        /// 同时保存当前上下文窗口
        #[arg(long)]
        include_context: bool,
        /// 元数据 JSON（或 @文件）
        #[arg(long)]
        metadata: Option<String>,
    },
    /// 列出快照
    List,
    /// 恢复快照（精确 ID、名称或 ID 前缀），打印 state 并同时恢复上下文
    Restore {
        /// 快照 ID / 名称 / 前缀
        target: String,
    },
    /// 按精确 snapshot_id 删除快照
    Delete { snapshot_id: String },
}

#[derive(Subcommand, Debug)]
enum CheckpointCommand {
    /// 列出全量记忆检查点
    List,
    /// 保存当前全部业务记忆层
    Create {
        /// 检查点名称；可重复，查找同名时取最新
        name: String,
        /// 备注
        #[arg(long)]
        message: Option<String>,
    },
    /// 恢复全部业务记忆层，并重建内存索引
    Restore {
        /// 检查点 ID，或精确名称（取最新）
        target: String,
        /// 从目标状态创建并切换到新分支（不指定则回到目标所属分支）
        #[arg(long)]
        branch: Option<String>,
        /// 不自动保存恢复前的当前状态
        #[arg(long)]
        no_save: bool,
    },
    /// 列出时间线分支及其头检查点
    Branches,
    /// 删除未被分支头或父链引用的精确检查点 ID
    Delete { checkpoint_id: String },
}

#[derive(Args, Debug)]
struct EpisodeFields {
    /// 事件摘要
    summary: String,
    /// 事件发生的逻辑时钟刻度
    #[arg(long)]
    occurred_at: i64,
    /// 事件类型（默认 event）
    #[arg(long, default_value = "event")]
    kind: String,
    /// 参与者，可重复
    #[arg(long = "participant", value_name = "PARTICIPANT")]
    participants: Vec<String>,
    /// 类型化角色，形如 `参与者:角色`（actor / patient / target / beneficiary / witness），可重复
    #[arg(long = "role", value_name = "PARTICIPANT:ROLE")]
    roles: Vec<String>,
    /// 直接因果前置 Episode ID，可重复
    #[arg(long = "caused-by", value_name = "EPISODE_ID")]
    caused_by: Vec<String>,
    /// 可选地点
    #[arg(long)]
    location: Option<String>,
    /// 重要度 1~5（默认 3）
    #[arg(long, default_value_t = 3)]
    importance: u8,
    /// 标签，可重复
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<String>,
    /// 来源标识
    #[arg(long)]
    source: Option<String>,
    /// 结构化详情 JSON（或 @文件）
    #[arg(long)]
    details: Option<String>,
}

#[derive(Subcommand, Debug)]
enum EpisodeCommand {
    /// 记录一条事件（只追加；已有 episode_id 不会覆盖）
    Record {
        /// 显式 episode_id（可选；默认生成 ep_<16hex>）
        #[arg(long)]
        episode_id: Option<String>,
        /// 目标命名空间（默认 default）
        #[arg(long)]
        namespace: Option<String>,
        #[command(flatten)]
        fields: EpisodeFields,
    },
    /// 按 ID 查看一条事件（包含已撤回 / 已更正的旧事件）
    Get { episode_id: String },
    /// 列出事件（包含已撤回 / 已更正的历史事件）
    List {
        #[arg(long)]
        namespace: Option<String>,
    },
    /// 检索事件（空查询 "" 为按发生时间浏览）
    Search {
        query: String,
        #[arg(long)]
        top_k: Option<usize>,
        #[arg(long)]
        namespace: Option<String>,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long = "participant", value_name = "PARTICIPANT")]
        participants: Vec<String>,
        /// 必须出现的标签（可重复；多个标签是 AND）
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        #[arg(long = "role", value_name = "PARTICIPANT:ROLE")]
        roles: Vec<String>,
        #[arg(long)]
        location: Option<String>,
        #[arg(long)]
        from: Option<i64>,
        #[arg(long)]
        to: Option<i64>,
        #[arg(long)]
        min_importance: Option<u8>,
        /// 连已撤回 / 已更正的旧事件一起检索
        #[arg(long)]
        include_withdrawn: bool,
    },
    /// 撤回一条事件（只标记，不删除原文）
    Retract {
        episode_id: String,
        #[arg(long)]
        reason: String,
        /// 撤回发生的逻辑时钟值
        #[arg(long)]
        at: i64,
    },
    /// 用一条新事件更正旧事件（旧事件保留并指向新事件）
    Correct {
        episode_id: String,
        /// 替代事件的显式 ID（可选；默认生成）
        #[arg(long)]
        new_id: Option<String>,
        /// 更正原因
        #[arg(long)]
        reason: String,
        /// 更正发生的逻辑时钟值
        #[arg(long)]
        at: i64,
        #[command(flatten)]
        fields: EpisodeFields,
    },
    /// 删除一条事件（硬删除）
    Remove { episode_id: String },
    /// 显式把重要 Episode 巩固为知识（不自动确认冲突、不调用 LLM）
    Consolidate {
        /// 写入知识的分类
        #[arg(long)]
        category: String,
        /// 最低事件重要度（默认 4）
        #[arg(long, default_value_t = 4)]
        min_importance: u8,
        /// 只巩固这个命名空间
        #[arg(long)]
        namespace: Option<String>,
        /// 只巩固这些事件类型，可重复；不传表示所有类型
        #[arg(long = "kind", value_name = "KIND")]
        kinds: Vec<String>,
        /// 发生时间下界（含）
        #[arg(long)]
        from: Option<i64>,
        /// 发生时间上界（含）
        #[arg(long)]
        to: Option<i64>,
        /// 本次最多尝试多少条未关联事件（默认 20）
        #[arg(long, default_value_t = 20)]
        max_items: usize,
    },
}

#[derive(Subcommand, Debug)]
enum GraphCommand {
    /// 概念节点：upsert / get / list / remove
    Concept {
        #[command(subcommand)]
        command: GraphConceptCommand,
    },
    /// 有类型 / 权重的关系：add / get / list / remove
    Relation {
        #[command(subcommand)]
        command: GraphRelationCommand,
    },
    /// 从文本或显式种子出发做有界多跳联想（结果带最佳路径解释）
    Associate {
        query: String,
        #[arg(long)]
        top_k: Option<usize>,
        #[arg(long)]
        max_hops: Option<usize>,
        #[arg(long)]
        hop_decay: Option<f64>,
        #[arg(long)]
        min_score: Option<f64>,
        /// 显式种子概念 ID，可重复
        #[arg(long = "seed", value_name = "CONCEPT_ID")]
        seeds: Vec<String>,
        /// 只允许这些关系类型参与遍历，可重复
        #[arg(long = "relation-kind", value_name = "KIND")]
        relation_kinds: Vec<String>,
        /// 只在单个命名空间内联想
        #[arg(long)]
        namespace: Option<String>,
        /// 最终知识也包含已软归档条目
        #[arg(long)]
        include_archived: bool,
    },
}

#[derive(Subcommand, Debug)]
enum GraphConceptCommand {
    /// 创建或完整替换一个概念（需要目标命名空间的 write 权利）
    Upsert {
        concept_id: String,
        name: String,
        #[arg(long)]
        namespace: Option<String>,
        /// 别名，可重复
        #[arg(long = "alias", value_name = "ALIAS")]
        aliases: Vec<String>,
        /// 描述（也参与文本种子匹配）
        #[arg(long)]
        description: Option<String>,
    },
    /// 按 ID 查看概念
    Get { concept_id: String },
    /// 列出概念
    List {
        #[arg(long)]
        namespace: Option<String>,
    },
    /// 删除概念（级联删除其关系，知识引用字符串保留为不可达）
    Remove { concept_id: String },
}

#[derive(Subcommand, Debug)]
enum GraphRelationCommand {
    /// 新增关系，或更新同一 (from, kind, to) 三元组的权重 / 备注
    Add {
        from: String,
        to: String,
        #[arg(long)]
        kind: String,
        /// 关联强度 (0, 1]，默认 1.0
        #[arg(long, default_value_t = 1.0)]
        weight: f64,
        #[arg(long)]
        note: Option<String>,
    },
    /// 按 relation_id 查看关系
    Get { relation_id: String },
    /// 列出关系
    List {
        #[arg(long)]
        namespace: Option<String>,
    },
    /// 按精确 relation_id 删除关系
    Remove { relation_id: String },
}

#[derive(Subcommand, Debug)]
enum DerivedCommand {
    /// 只读查看哪些知识引用了已撤回、已更正或缺失的 Episode 证据
    Audit,
    /// 显式把仍为 Active 的受影响知识软归档（幂等、可重试）
    Quarantine,
}

#[derive(Subcommand, Debug)]
enum KnowledgeCommand {
    /// 列出知识
    List {
        #[arg(long)]
        category: Option<String>,
        /// 只列出某个命名空间
        #[arg(long)]
        namespace: Option<String>,
    },
    /// 查看一条知识
    Get { doc_id: String },
    /// 确认一条知识（verified=true，provenance=user）
    Confirm { doc_id: String },
    /// 再次使用 / 接触一条知识：重要度 +1，刷新锚点，已软归档则重新激活
    Reinforce {
        doc_id: String,
        /// 本次强化发生的逻辑时钟值（不能早于原锚点）
        #[arg(long)]
        now: i64,
    },
    /// 更新已有知识的元数据（不改正文；未传字段保持原值）
    Update {
        doc_id: String,
        /// 新分类
        #[arg(long)]
        category: Option<String>,
        /// 新来源标识
        #[arg(long)]
        source: Option<String>,
        /// 新来源可信层级
        #[arg(long)]
        provenance: Option<Provenance>,
        /// 新确认状态：true / false
        #[arg(long, value_name = "true|false")]
        verified: Option<bool>,
        /// 新置信度 0~1
        #[arg(long)]
        confidence: Option<f64>,
        /// 清空置信度
        #[arg(long, conflicts_with = "confidence")]
        clear_confidence: bool,
        /// 新标签，可重复；传入时完整替换旧标签
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        /// 清空标签
        #[arg(long, conflicts_with = "tags")]
        clear_tags: bool,
        /// 新概念引用 ID，可重复；传入时完整替换旧引用
        #[arg(long = "concept", value_name = "CONCEPT_ID")]
        concepts: Vec<String>,
        /// 清空概念引用
        #[arg(long, conflicts_with = "concepts")]
        clear_concepts: bool,
        /// 新重要度 1~5
        #[arg(long)]
        importance: Option<u8>,
        /// 更新固定状态：true / false
        #[arg(long, value_name = "true|false")]
        pinned: Option<bool>,
        /// 手动软归档（不删除，默认检索跳过）
        #[arg(long, conflicts_with = "activate")]
        archive: bool,
        /// 手动重新激活已软归档知识
        #[arg(long, conflicts_with = "archive")]
        activate: bool,
        /// 新 TTL（逻辑时钟单位，必须 > 0；从最近强化锚点起算）
        #[arg(long)]
        ttl: Option<i64>,
        /// 清除 TTL
        #[arg(long, conflicts_with = "ttl")]
        clear_ttl: bool,
    },
    /// 显式预构建并持久化全部知识的 passage 窗口词频索引（宿主命令，不接受令牌）
    BuildPassageIndex {
        /// 每窗 Unicode 字符数（默认 400）
        #[arg(long, default_value_t = 400)]
        passage_chars: usize,
        /// 相邻窗口重叠字符数（必须小于 --passage-chars；默认 80）
        #[arg(long, default_value_t = 80)]
        passage_overlap: usize,
    },
    /// 删除一条知识
    Remove { doc_id: String },
}

#[derive(Subcommand, Debug)]
enum BehaviorCommand {
    /// 注册或更新行为模式
    Register {
        behavior_id: String,
        /// 行为模式（步骤 / 规则）
        #[arg(long)]
        pattern: String,
        /// 说明
        #[arg(long, default_value = "")]
        description: String,
        /// 初始状态
        #[arg(long, default_value = "in_progress")]
        status: BehaviorStatus,
    },
    /// 列出行为模式
    List {
        #[arg(long)]
        status: Option<BehaviorStatus>,
    },
    /// 查看一个行为模式
    Get { behavior_id: String },
    /// 标记为 in_progress
    Activate { behavior_id: String },
    /// 标记为 done
    Complete { behavior_id: String },
    /// 标记为 retired
    Retire { behavior_id: String },
}

#[derive(Subcommand, Debug)]
enum ContextCommand {
    /// 往上下文窗口追加一条内容
    Add {
        text: String,
        #[arg(long, default_value = "")]
        source: String,
    },
    /// 查看窗口用量
    Info,
    /// 打印当前窗口文本
    Show,
    /// 清空上下文（默认会先自动创建快照）
    Clear {
        /// 不创建清除前快照
        #[arg(long)]
        no_snapshot: bool,
    },
}

#[derive(Subcommand, Debug)]
enum NamespaceCommand {
    /// 新建命名空间（default 总是存在）
    Create {
        /// 命名空间名：小写字母 / 数字开头，可含 _ - .
        name: String,
    },
    /// 列出命名空间与当前知识条目数
    List,
}

#[derive(Subcommand, Debug)]
enum CapabilityCommand {
    /// 签发能力令牌（令牌明文只显示这一次）
    Grant {
        /// 宿主可读标签，如 agent:researcher
        #[arg(long)]
        label: String,
        /// 权利：read / write / confirm，可重复；write 与 confirm 蕴含 read
        #[arg(long = "right", value_name = "RIGHT")]
        rights: Vec<AccessRight>,
        /// 可访问的命名空间，可重复
        #[arg(long = "namespace", value_name = "NS")]
        namespaces: Vec<String>,
        /// 过期时间（RFC 3339）；缺省不过期
        #[arg(long)]
        expires_at: Option<String>,
    },
    /// 列出能力令牌的公开元数据（不含 secret）
    List,
    /// 撤销能力令牌
    Revoke { token_id: String },
    /// 查看访问审计（命名空间创建、令牌签发 / 撤销、拒绝访问）
    Audit {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
}

type CliResult = Result<i32, Box<dyn std::error::Error>>;

/// 已执行完成，但数据不健康或用户尚未确认（doctor 不健康 / archive 有失败 / clear-all 缺 --yes）。
const EXIT_ATTENTION: i32 = 2;
/// 需要调用方补充确认或信息：remember 的 needs_confirmation / decide 的 needs_more_info。
const EXIT_NEEDS_ACTION: i32 = 3;
/// 决策被明确拒绝。
const EXIT_REJECTED: i32 = 4;

/// Clap 构建完整命令树需要较多栈空间；独立解析线程给 debug 构建留出余量，
/// 避免新增命令后在 Windows 的默认主线程栈上溢出。运行逻辑仍在主线程执行。
fn parse_cli() -> Cli {
    std::thread::Builder::new()
        .name("agfm-arg-parse".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(Cli::parse)
        .expect("spawn CLI parser")
        .join()
        .unwrap_or_else(|payload| std::panic::resume_unwind(payload))
}

fn main() {
    let cli = parse_cli();
    let as_json = cli.json;
    match run(cli) {
        Ok(code) => {
            if code != 0 {
                std::process::exit(code);
            }
        }
        Err(err) => {
            if as_json {
                let payload = json!({"ok": false, "error": err.to_string()});
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload).unwrap_or_default()
                );
            } else {
                eprintln!("错误: {err}");
            }
            std::process::exit(1);
        }
    }
}

fn emit_json<T: Serialize + ?Sized>(value: &T) -> CliResult {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(0)
}

fn health_report(report: &agfm_core::DoctorReport, as_json: bool) -> CliResult {
    if as_json {
        println!("{}", serde_json::to_string_pretty(report)?);
    } else if report.healthy {
        println!(
            "健康：已检查 {} 个文件，没有发现问题。",
            report.checked_files
        );
    } else {
        println!(
            "发现 {} 个问题（已检查 {} 个文件）：",
            report.issues.len(),
            report.checked_files
        );
        for issue in &report.issues {
            match issue.line {
                Some(line) => println!(
                    "- [{}] {}:{}  {}",
                    issue.layer, issue.path, line, issue.message
                ),
                None => println!("- [{}] {}  {}", issue.layer, issue.path, issue.message),
            }
        }
    }
    if !as_json {
        if let Some(usage) = &report.workspace_usage {
            println!("workspace 实际占用: {} 字节", usage.total_bytes);
        }
    }
    Ok(if report.healthy { 0 } else { EXIT_ATTENTION })
}

#[derive(Serialize)]
struct RecoverReport {
    /// 打开前 `diagnose_workspace` 报告的 `transactions` 问题（随后由正常打开完成恢复 / 清理）。
    recovered_transactions: Vec<agfm_core::HealthIssue>,
    /// 恢复完成、释放锁后重新体检得到的报告。
    report: agfm_core::DoctorReport,
}

fn parse_json_input(raw: Option<&str>) -> Result<Option<Value>, Box<dyn std::error::Error>> {
    match raw {
        None => Ok(None),
        Some(text) if text.starts_with('@') => {
            let path = &text[1..];
            let content = std::fs::read_to_string(path)?;
            Ok(Some(serde_json::from_str(&content)?))
        }
        Some(text) => Ok(Some(serde_json::from_str(text)?)),
    }
}

fn parse_episode_roles(
    raw: &[String],
) -> Result<Vec<EpisodeParticipantRole>, Box<dyn std::error::Error>> {
    let mut roles = Vec::new();
    for item in raw {
        let Some((participant, role)) = item.rsplit_once(':') else {
            return Err(Box::new(MemoryError::InvalidInput(format!(
                "--role 需要 `参与者:角色` 形式，收到 `{item}`"
            ))));
        };
        let participant = participant.trim();
        if participant.is_empty() {
            return Err(Box::new(MemoryError::InvalidInput(
                "--role 的参与者必须为非空字符串".into(),
            )));
        }
        let role: EpisodeRole = role.trim().parse()?;
        roles.push(EpisodeParticipantRole::new(participant, role));
    }
    Ok(roles)
}

fn episode_request_from_fields(
    fields: EpisodeFields,
) -> Result<EpisodeRequest, Box<dyn std::error::Error>> {
    let EpisodeFields {
        summary,
        occurred_at,
        kind,
        participants,
        roles,
        caused_by,
        location,
        importance,
        tags,
        source,
        details,
    } = fields;
    let mut request = EpisodeRequest::new(occurred_at, summary)
        .kind(kind)
        .importance(importance);
    for participant in participants {
        request = request.participant(participant);
    }
    for role in parse_episode_roles(&roles)? {
        request = request.role(role.participant, role.role);
    }
    for cause in caused_by {
        request = request.caused_by(cause);
    }
    if let Some(location) = location {
        request = request.location(location);
    }
    for tag in tags {
        request = request.tag(tag);
    }
    if let Some(source) = source {
        request = request.source(source);
    }
    if let Some(details) = parse_json_input(details.as_deref())? {
        request = request.details(details);
    }
    Ok(request)
}

fn trust_label(verified: bool, provenance: Provenance) -> String {
    if verified {
        "已验证".to_string()
    } else {
        format!("未验证 · {provenance}")
    }
}

fn outcome_label(outcome: agfm_core::ReviewOutcome) -> &'static str {
    match outcome {
        agfm_core::ReviewOutcome::Approved => "已批准",
        agfm_core::ReviewOutcome::Rejected => "已拒绝",
        agfm_core::ReviewOutcome::NeedsMoreInfo => "需要更多信息",
    }
}

fn lifecycle_status_label(status: LifecycleStatus) -> &'static str {
    match status {
        LifecycleStatus::Active => "active",
        LifecycleStatus::Archived => "archived",
    }
}

fn archive_reason_label(reason: LifecycleArchiveReason) -> &'static str {
    match reason {
        LifecycleArchiveReason::TtlExpired => "ttl_expired",
        LifecycleArchiveReason::Decayed => "decayed",
    }
}

fn episode_status_label(status: EpisodeStatus) -> &'static str {
    match status {
        EpisodeStatus::Active => "active",
        EpisodeStatus::Retracted => "retracted",
        EpisodeStatus::Superseded => "superseded",
    }
}

fn report_behavior_status(
    hub: &MemoryHub,
    as_json: bool,
    behavior_id: &str,
    verb: &str,
    ok: bool,
) -> CliResult {
    if !ok {
        return Err(Box::new(MemoryError::NotFound(format!(
            "行为模式不存在: {behavior_id}"
        ))));
    }
    if as_json {
        let behavior = hub.get_behavior(behavior_id);
        return emit_json(&json!({
            "behavior_id": behavior_id,
            "status": behavior.map(|item| item.status),
        }));
    }
    println!("行为 {behavior_id} {verb}");
    Ok(0)
}

fn report_passage_hits(hits: &[PassageHit], as_json: bool) -> CliResult {
    if as_json {
        return emit_json(hits);
    }
    if hits.is_empty() {
        println!("没有命中的窗口。");
        return Ok(0);
    }
    for (index, hit) in hits.iter().enumerate() {
        println!(
            "{}. [{:.4}] {} · [{}] · [{}] · bytes {}..{}",
            index + 1,
            hit.score,
            hit.doc_id,
            hit.category,
            hit.namespace,
            hit.byte_start,
            hit.byte_end
        );
        println!("   {}", hit.passage.replace('\n', " ⏎ "));
    }
    Ok(0)
}

fn report_evidence_pack(pack: &EvidencePack, as_json: bool) -> CliResult {
    if as_json {
        return emit_json(pack);
    }
    println!(
        "证据包：{}/{} tokens（余 {}），{} 条；候选 {}，超预算略过 {}，超过条数上限 {}，同源去重 {}。",
        pack.used_tokens,
        pack.token_budget,
        pack.remaining_tokens,
        pack.items.len(),
        pack.candidates_considered,
        pack.omitted_by_budget,
        pack.omitted_by_limit,
        pack.omitted_duplicates
    );
    for (index, item) in pack.items.iter().enumerate() {
        let kind = match item.kind {
            agfm_core::EvidenceKind::Knowledge => "knowledge",
            agfm_core::EvidenceKind::Passage => "passage",
            agfm_core::EvidenceKind::Episode => "episode",
            agfm_core::EvidenceKind::GraphKnowledge => "graph_knowledge",
        };
        let source = if let Some(doc_id) = &item.citation.document_id {
            let offsets = match (item.citation.byte_start, item.citation.byte_end) {
                (Some(start), Some(end)) => format!(" bytes {start}..{end}"),
                _ => String::new(),
            };
            format!(
                "doc={} namespace={}{}",
                doc_id, item.citation.namespace, offsets
            )
        } else {
            format!(
                "episode={} namespace={}",
                item.citation.episode_id.as_deref().unwrap_or(""),
                item.citation.namespace
            )
        };
        let reasons = serde_json::to_string(&item.reasons)?;
        println!(
            "{}. [{kind}] total={:.4} raw={:.4} rel={:.3} imp={:.3} trust={:.3} conf={:.3} recency={:.3} tokens={} · {source} · reasons={reasons}",
            index + 1,
            item.score.total,
            item.score.raw_relevance,
            item.score.relevance,
            item.score.importance,
            item.score.trust,
            item.score.confidence,
            item.score.recency,
            item.token_estimate
        );
        if !item.graph_path.is_empty() {
            println!("   图路径：{}", item.graph_path.join(" -> "));
        }
        println!("   {}", item.text.replace('\n', " ⏎ "));
    }
    Ok(0)
}

fn report_raw_history(
    workspace: &std::path::Path,
    query: &str,
    limit: usize,
    max_scan_bytes: Option<usize>,
    max_records: Option<usize>,
    as_json: bool,
) -> CliResult {
    // Deliberately do not open MemoryHub: the read-only command must not acquire
    // the writer lock or run crash recovery that can repair a staging tail.
    let mut options = agfm_core::RawHistorySearchOptions::new(limit);
    if let Some(bytes) = max_scan_bytes {
        options = options.with_max_scan_bytes(bytes);
    }
    if let Some(records) = max_records {
        options = options.with_max_records(records);
    }
    let report = agfm_core::search_raw_history_with_options(workspace, query, &options)?;
    let exit_code = if report.scan_complete {
        0
    } else {
        EXIT_ATTENTION
    };
    if as_json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(exit_code);
    }
    println!(
        "原始历史查询 {:?}：命中 {} 条，显示 {} 条；有效扫描 {}，去重后 {}，跳过重复 {}，损坏行 {}。",
        report.query,
        report.match_count,
        report.items.len(),
        report.scanned_records,
        report.searched_records,
        report.duplicates_skipped,
        report.corrupt.len()
    );
    if let Some(reason) = report.incomplete_reason {
        println!(
            "注意：扫描不完整（{}），已读 {}/{} 字节、已检查 {}/{} 条历史行；以下命中与计数只代表已扫描前缀。",
            match reason {
                agfm_core::HistoryScanIncomplete::ByteBudget => "字节预算耗尽",
                agfm_core::HistoryScanIncomplete::RecordBudget => "记录预算耗尽",
            },
            report.bytes_read,
            report.max_scan_bytes,
            report.examined_lines,
            report.max_records
        );
    }
    for (index, hit) in report.items.iter().enumerate() {
        println!(
            "{}. [{}] score={:.4} {} (source={}, risk={}, verify={})",
            index + 1,
            match hit.layer {
                agfm_core::HistoryLayer::Staging => "staging",
                agfm_core::HistoryLayer::Archival => "archival",
            },
            hit.score,
            hit.timestamp,
            hit.source,
            hit.risk_level,
            hit.verify_status
        );
        println!(
            "   引用 {}:{} dedup_id={} origin={}#{}",
            hit.citation.file,
            hit.citation.line,
            hit.citation.dedup_id,
            hit.citation.original_source_file,
            hit.citation.original_entry_index
        );
        println!("   {}", hit.content.replace('\n', " ⏎ "));
    }
    for corrupt in &report.corrupt {
        println!(
            "  损坏行 {}:{} [{}] {}",
            corrupt.file,
            corrupt.line,
            match corrupt.layer {
                agfm_core::HistoryLayer::Staging => "staging",
                agfm_core::HistoryLayer::Archival => "archival",
            },
            corrupt.error
        );
    }
    Ok(exit_code)
}

fn run(cli: Cli) -> CliResult {
    let Cli {
        workspace,
        json: as_json,
        token,
        context_max_tokens,
        context_eviction_ratio,
        no_sync_jsonl_writes,
        command,
    } = cli;

    // doctor 必须在构造 MemoryHub 之前分派：否则不存在的 workspace 会被创建，
    // 而损坏的 meta/context 会让 open 直接失败，诊断报告反而无法产生。
    if let Command::Doctor {
        stale_transactions_after,
    } = &command
    {
        if token.is_some() {
            return Err(Box::new(MemoryError::PermissionDenied(
                "doctor 是宿主命令，不接受能力令牌".into(),
            )));
        }
        let report = agfm_core::diagnose_workspace_with_transaction_alert_after(
            &workspace,
            *stale_transactions_after,
        );
        return health_report(&report, as_json);
    }

    // 能力令牌只授权知识层（跨进程共享的那部分）。其它层是宿主私有的工作记忆，
    // 拿着令牌也不能借 CLI 越权访问；未带令牌时保持宿主全权。
    if token.is_some()
        && !matches!(
            &command,
            Command::Remember { .. }
                | Command::Recall { .. }
                | Command::Evidence { .. }
                | Command::Passage { .. }
                | Command::Knowledge { .. }
                | Command::Episode { .. }
                | Command::Graph { .. }
        )
    {
        return Err(Box::new(MemoryError::PermissionDenied(
            "能力令牌只适用于知识层、Episode 与 Graph 命令（remember / recall / evidence / passage / knowledge / episode / graph）；其它层仍是宿主私有"
                .into(),
        )));
    }
    if token.is_some()
        && matches!(
            &command,
            Command::Episode {
                command: EpisodeCommand::Consolidate { .. }
            }
        )
    {
        return Err(Box::new(MemoryError::PermissionDenied(
            "episode consolidate 是宿主命令（批量写入知识），不接受能力令牌".into(),
        )));
    }
    if token.is_some()
        && matches!(
            &command,
            Command::Knowledge {
                command: KnowledgeCommand::BuildPassageIndex { .. }
            }
        )
    {
        return Err(Box::new(MemoryError::PermissionDenied(
            "knowledge build-passage-index 是宿主命令（写派生索引文件），不接受能力令牌".into(),
        )));
    }
    if let Command::HistorySearch {
        query,
        limit,
        max_scan_bytes,
        max_records,
    } = &command
    {
        return report_raw_history(
            &workspace,
            query,
            *limit,
            *max_scan_bytes,
            *max_records,
            as_json,
        );
    }
    if matches!(&command, Command::Recover) && !workspace.join("meta.json").is_file() {
        return Err(Box::new(MemoryError::NotFound(format!(
            "workspace 尚未初始化，无法执行 recover: {}",
            workspace.display()
        ))));
    }
    let recover_before = if matches!(&command, Command::Recover) {
        Some(agfm_core::diagnose_workspace(&workspace))
    } else {
        None
    };

    let admission_limit = match std::env::var("AGFM_WORKSPACE_ADMISSION_BYTES") {
        Ok(raw) => Some(raw.trim().parse::<u64>().map_err(|_| {
            MemoryError::Config(format!(
                "AGFM_WORKSPACE_ADMISSION_BYTES 必须是正整数字节数，收到 {raw:?}"
            ))
        })?),
        Err(std::env::VarError::NotPresent) => None,
        Err(err) => {
            return Err(Box::new(MemoryError::Config(format!(
                "无法读取 AGFM_WORKSPACE_ADMISSION_BYTES：{err}"
            ))));
        }
    };
    let mut config = Config::new(workspace.clone());
    let mut has_override = false;
    if let Some(limit) = admission_limit {
        config = config.with_workspace_admission_bytes(limit);
        has_override = true;
    }
    if let Some(limit) = context_max_tokens {
        config = config.with_context_max_tokens(limit);
        has_override = true;
    }
    if let Some(ratio) = context_eviction_ratio {
        config = config.with_context_eviction_ratio(ratio);
        has_override = true;
    }
    if no_sync_jsonl_writes {
        config = config.with_sync_jsonl_writes(false);
        has_override = true;
    }
    let opened = if has_override {
        MemoryHub::with_config(config)
    } else {
        MemoryHub::open(&workspace)
    };
    let mut hub = match opened {
        Ok(hub) => hub,
        Err(err) => return Err(Box::new(err)),
    };

    match command {
        Command::Stage {
            kind,
            content,
            source,
            risk,
            verify,
            metadata,
        } => {
            let metadata = parse_json_input(metadata.as_deref())?;
            let mut opts = StageOptions::default().source(source);
            if let Some(risk) = risk {
                opts = opts.risk_level(risk);
            }
            if let Some(verify) = verify {
                opts = opts.verify_status(verify);
            }
            if let Some(metadata) = metadata {
                opts = opts.metadata(metadata);
            }
            let record = hub.stage(kind, &content, opts)?;
            if as_json {
                return emit_json(&record);
            }
            println!(
                "已写入流水 {} [{}] entry_index={} risk={} verify={} file={}",
                record.dedup_id,
                record.coarse_type,
                record.entry_index,
                record.risk_level,
                record.verify_status,
                record.source_file
            );
            Ok(0)
        }
        Command::Log { limit } => {
            let records = hub.read_all_staging()?;
            let start = records.len().saturating_sub(limit);
            let slice = &records[start..];
            if as_json {
                return emit_json(&slice);
            }
            if slice.is_empty() {
                println!("（没有临时流水）");
                return Ok(0);
            }
            for record in slice {
                println!(
                    "{} [{}] {}  (source={}, risk={}, verify={})",
                    record.timestamp,
                    record.coarse_type,
                    record.content.replace('\n', " ⏎ "),
                    record.source,
                    record.risk_level,
                    record.verify_status
                );
            }
            Ok(0)
        }
        Command::HistorySearch { .. } => unreachable!("history-search 在打开 MemoryHub 前已分派"),
        Command::Archive { category } => {
            let stats = hub.process_archival(category)?;
            let code = if stats.failed > 0 { EXIT_ATTENTION } else { 0 };
            if as_json {
                println!("{}", serde_json::to_string_pretty(&stats)?);
                return Ok(code);
            }
            println!(
                "归档完成：archived={} skipped={} failed={}",
                stats.archived, stats.skipped, stats.failed
            );
            Ok(code)
        }
        Command::Snapshot { command } => match command {
            SnapshotCommand::Create {
                name,
                state,
                include_context,
                metadata,
            } => {
                let state = parse_json_input(state.as_deref())?;
                let metadata = parse_json_input(metadata.as_deref())?;
                let meta = hub.create_snapshot(&name, state, include_context, metadata)?;
                if as_json {
                    return emit_json(&meta);
                }
                println!(
                    "已创建快照 {}\n文件: {}\n顶层字段数: {}，包含上下文: {}",
                    meta.snapshot_id,
                    meta.file_path.display(),
                    meta.state_size,
                    meta.has_context
                );
                Ok(0)
            }
            SnapshotCommand::List => {
                let metas = hub.list_snapshots()?;
                if as_json {
                    return emit_json(&metas);
                }
                if metas.is_empty() {
                    println!("（没有快照）");
                    return Ok(0);
                }
                for meta in metas {
                    println!(
                        "{}  {}  name={}  state_size={}  has_context={}",
                        meta.snapshot_id,
                        meta.timestamp,
                        meta.name,
                        meta.state_size,
                        meta.has_context
                    );
                }
                Ok(0)
            }
            SnapshotCommand::Restore { target } => match hub.restore_snapshot(&target)? {
                Some(state) => {
                    if as_json {
                        return emit_json(&state);
                    }
                    println!("已恢复快照 {target}");
                    println!("{}", serde_json::to_string_pretty(&state)?);
                    Ok(0)
                }
                None => Err(Box::new(MemoryError::NotFound(format!(
                    "找不到快照: {target}"
                )))),
            },
            SnapshotCommand::Delete { snapshot_id } => {
                let removed = hub.delete_snapshot(&snapshot_id)?;
                if !removed {
                    return Err(Box::new(MemoryError::NotFound(format!(
                        "找不到快照: {snapshot_id}"
                    ))));
                }
                if as_json {
                    return emit_json(&json!({"deleted": true, "snapshot_id": snapshot_id}));
                }
                println!("已删除快照 {snapshot_id}");
                Ok(0)
            }
        },
        Command::Checkpoint { command } => match command {
            CheckpointCommand::List => {
                let checkpoints = hub.list_memory_checkpoints();
                if as_json {
                    return emit_json(&checkpoints);
                }
                if checkpoints.is_empty() {
                    println!("（没有全量记忆检查点）");
                    return Ok(0);
                }
                for checkpoint in checkpoints {
                    println!(
                        "{}  branch={}  seq={}  name={}  files={}  bytes={}",
                        checkpoint.checkpoint_id,
                        checkpoint.branch,
                        checkpoint.sequence,
                        checkpoint.name,
                        checkpoint.file_count,
                        checkpoint.total_bytes
                    );
                }
                Ok(0)
            }
            CheckpointCommand::Create { name, message } => {
                let checkpoint = hub.create_memory_checkpoint(&name, message.as_deref())?;
                if as_json {
                    return emit_json(&checkpoint);
                }
                println!(
                    "已创建全量记忆检查点 {}：{}（分支 {}，{} 个文件，{} 字节）",
                    checkpoint.checkpoint_id,
                    checkpoint.name,
                    checkpoint.branch,
                    checkpoint.file_count,
                    checkpoint.total_bytes
                );
                Ok(0)
            }
            CheckpointCommand::Restore {
                target,
                branch,
                no_save,
            } => {
                let mut options = MemoryRestoreOptions::new().save_current(!no_save);
                if let Some(branch) = branch {
                    options = options.branch(branch);
                }
                let report = hub.restore_memory_checkpoint(&target, options)?;
                if as_json {
                    return emit_json(&report);
                }
                println!(
                    "已从检查点 {} 恢复 {} 个业务文件（{} 字节）",
                    report.checkpoint_id, report.files_restored, report.bytes_restored
                );
                println!("分支：{} → {}", report.previous_branch, report.branch);
                if let Some(safety) = report.safety_checkpoint {
                    println!(
                        "恢复前状态已保存为 {}（{}）",
                        safety.checkpoint_id, safety.name
                    );
                }
                Ok(0)
            }
            CheckpointCommand::Branches => {
                let active_branch = hub.current_memory_branch().to_string();
                let branches = hub.list_memory_branches();
                if as_json {
                    return emit_json(&json!({
                        "active_branch": active_branch,
                        "branches": branches,
                    }));
                }
                for branch in branches {
                    println!(
                        "{}  {}  head={}  forked_from={:?}",
                        branch.name,
                        if branch.active { "（当前）" } else { "" },
                        branch.head_checkpoint_id.as_deref().unwrap_or("（无）"),
                        branch.forked_from_checkpoint_id.as_deref()
                    );
                }
                Ok(0)
            }
            CheckpointCommand::Delete { checkpoint_id } => {
                let removed = hub.delete_memory_checkpoint(&checkpoint_id)?;
                if !removed {
                    return Err(Box::new(MemoryError::NotFound(format!(
                        "找不到记忆检查点: {checkpoint_id}"
                    ))));
                }
                if as_json {
                    return emit_json(&json!({
                        "deleted": true,
                        "checkpoint_id": checkpoint_id,
                    }));
                }
                println!("已删除记忆检查点 {checkpoint_id}");
                Ok(0)
            }
        },
        Command::Remember {
            text,
            category,
            namespace,
            doc_id,
            source,
            provenance,
            verified,
            confidence,
            tags,
            concepts,
            confirm,
            importance,
            pinned,
            ttl,
            last_reinforced_at,
            claim_key,
            valid_from,
            valid_until,
            supersedes,
        } => {
            let mut request = RememberRequest::new(text, category)
                .verified(verified)
                .confirm(confirm)
                .importance(importance)
                .pinned(pinned);
            if let Some(namespace) = namespace {
                request = request.namespace(namespace);
            }
            if let Some(doc_id) = doc_id {
                request = request.doc_id(doc_id);
            }
            if let Some(source) = source {
                request = request.source(source);
            }
            if let Some(provenance) = provenance {
                request = request.provenance(provenance);
            }
            if let Some(confidence) = confidence {
                request = request.confidence(confidence);
            }
            for tag in tags {
                request = request.tag(tag);
            }
            for concept in concepts {
                request = request.concept(concept);
            }
            if let Some(ttl) = ttl {
                request = request.ttl(ttl);
            }
            if let Some(last_reinforced_at) = last_reinforced_at {
                request = request.last_reinforced_at(last_reinforced_at);
            }
            if let Some(claim_key) = claim_key {
                request = request.claim_key(claim_key);
            }
            if let Some(valid_from) = valid_from {
                request = request.valid_from(valid_from);
            }
            if let Some(valid_until) = valid_until {
                request = request.valid_until(valid_until);
            }
            if let Some(supersedes) = supersedes {
                request = request.supersedes(supersedes);
            }
            let result = if let Some(token) = &token {
                let mut session = hub.session(token)?;
                session.remember(request)?
            } else {
                hub.remember(request)?
            };
            if as_json {
                println!("{}", serde_json::to_string_pretty(&result)?);
                return Ok(if result.status == RememberStatus::NeedsConfirmation {
                    EXIT_NEEDS_ACTION
                } else {
                    0
                });
            }
            let doc = result.doc.as_ref();
            match result.status {
                agfm_core::RememberStatus::Created => {
                    let doc = doc.expect("created 一定带 doc");
                    println!(
                        "已写入知识 {} [{}] revision={} {}",
                        doc.doc_id,
                        doc.category,
                        doc.revision,
                        trust_label(doc.verified, doc.provenance)
                    );
                }
                agfm_core::RememberStatus::Updated => {
                    let doc = doc.expect("updated 一定带 doc");
                    println!(
                        "已更新知识 {} [{}] revision={} {}",
                        doc.doc_id,
                        doc.category,
                        doc.revision,
                        trust_label(doc.verified, doc.provenance)
                    );
                }
                agfm_core::RememberStatus::Unchanged => {
                    let doc = doc.expect("unchanged 一定带 doc");
                    println!("内容已存在，未改动：{}", doc.doc_id);
                }
                agfm_core::RememberStatus::NeedsConfirmation => {
                    let doc = doc.expect("needs_confirmation 一定带已有 doc");
                    let reason = match result.conflict_reason {
                        Some(agfm_core::ConflictReason::ExistingDocId) => "doc_id 已存在且内容不同",
                        Some(agfm_core::ConflictReason::SimilarText) => "同分类存在高度相似的条目",
                        None => "冲突",
                    };
                    println!("需要确认：{}", reason);
                    println!("已有条目：{}", doc.doc_id);
                    println!("相似度：{:.4}", result.similarity.unwrap_or(0.0));
                    if !result.structured_conflicts.is_empty() {
                        println!("结构化取值差异：");
                        for conflict in &result.structured_conflicts {
                            let label = match conflict.kind {
                                agfm_core::StructuredConflictKind::Number => "数值",
                                agfm_core::StructuredConflictKind::Url => "URL",
                                agfm_core::StructuredConflictKind::Switch => "开关",
                                agfm_core::StructuredConflictKind::Attribute => "属性",
                            };
                            let before = if conflict.before.is_empty() {
                                "（无）".to_string()
                            } else {
                                conflict.before.join(", ")
                            };
                            let after = if conflict.after.is_empty() {
                                "（无）".to_string()
                            } else {
                                conflict.after.join(", ")
                            };
                            println!("- {label}: {before} → {after}");
                        }
                    }
                    println!("已有正文：{}", doc.text);
                    println!("本次未写入。确认覆盖 / 更新请加 --confirm 重试。");
                }
            }
            Ok(if result.status == RememberStatus::NeedsConfirmation {
                EXIT_NEEDS_ACTION
            } else {
                0
            })
        }
        Command::Recall {
            query,
            top_k,
            category,
            tags,
            namespace,
            mode,
            include_archived,
            passages,
            passage_chars,
            passage_overlap,
            as_of,
        } => {
            let mut options = SearchOptions::default().mode(mode);
            if let Some(at) = as_of {
                options = options.as_of(at);
            }
            if include_archived {
                options = options.include_archived(true);
            }
            if let Some(top_k) = top_k {
                options = options.top_k(top_k);
            }
            if let Some(category) = category {
                options = options.category(category);
            }
            if !tags.is_empty() {
                options = options.require_tags(tags);
            }
            if let Some(namespace) = namespace {
                options = options.namespace(namespace);
            }
            if passages {
                if options.mode != SearchMode::Bm25 {
                    return Err(Box::new(MemoryError::InvalidInput(
                        "recall --passages 只支持 --mode bm25".into(),
                    )));
                }
                let hits = if let Some(token) = &token {
                    let mut session = hub.session(token)?;
                    session.search_passages(
                        &query,
                        &options,
                        passage_chars.unwrap_or(400),
                        passage_overlap.unwrap_or(80),
                    )?
                } else {
                    hub.search_passages(
                        &query,
                        &options,
                        passage_chars.unwrap_or(400),
                        passage_overlap.unwrap_or(80),
                    )?
                };
                return report_passage_hits(&hits, as_json);
            }
            let (hits, hidden) = if let Some(token) = &token {
                let mut session = hub.session(token)?;
                let outcome = session.search(&query, &options)?;
                (outcome.hits, outcome.hidden)
            } else {
                (hub.search(&query, &options)?, 0usize)
            };
            if as_json {
                if token.is_some() {
                    // 受限检索额外报告“未授权命名空间里本应命中的数量”，只给数量不泄露正文。
                    return emit_json(&json!({"hits": hits, "hidden": hidden}));
                }
                return emit_json(&hits);
            }
            if hits.is_empty() {
                if hidden > 0 {
                    println!("可读范围内没有命中；另有 {hidden} 条命中在令牌未授权的命名空间内。");
                } else {
                    println!("没有命中。");
                }
                return Ok(0);
            }
            for (index, hit) in hits.iter().enumerate() {
                println!(
                    "{}. [{:.4}] {} · [{}] · [{}] · {}",
                    index + 1,
                    hit.score,
                    hit.doc_id,
                    hit.category,
                    hit.namespace,
                    trust_label(hit.verified, hit.provenance)
                );
                println!("   {}", hit.snippet.replace('\n', " ⏎ "));
            }
            if hidden > 0 {
                println!("另有 {hidden} 条命中在令牌未授权的命名空间内。");
            }
            Ok(0)
        }
        Command::Evidence {
            query,
            token_budget,
            top_k,
            candidate_limit,
            namespace,
            mode,
            include_archived,
            tags,
            no_passages,
            no_episodes,
            no_graph,
            graph_max_hops,
            passage_chars,
            passage_overlap,
            now,
            recency_half_life,
            as_of,
            min_trust,
            prompt,
            query_variants,
        } => {
            let mut options = EvidenceOptions::new(token_budget)
                .top_k(top_k)
                .mode(mode)
                .include_archived(include_archived)
                .include_passages(!no_passages)
                .include_episodes(!no_episodes)
                .include_graph(!no_graph)
                .graph_max_hops(graph_max_hops)
                .passage_window(passage_chars, passage_overlap);
            if let Some(candidate_limit) = candidate_limit {
                options = options.candidate_limit(candidate_limit);
            }
            if let Some(namespace) = namespace {
                options = options.namespace(namespace);
            }
            if !tags.is_empty() {
                options = options.require_tags(tags);
            }
            if let Some(now) = now {
                options = options.now(now);
            }
            if let Some(half_life) = recency_half_life {
                options = options.recency_half_life(half_life);
            }
            if let Some(at) = as_of {
                options = options.as_of(at);
            }
            if let Some(value) = min_trust {
                options = options.min_trust(value);
            }
            let pack = if let Some(token) = &token {
                let mut session = hub.session(token)?;
                if query_variants.is_empty() {
                    session.recall_evidence(&query, &options)?
                } else {
                    session.recall_evidence_with_query_variants(
                        &query,
                        &query_variants,
                        &options,
                    )?
                }
            } else {
                if query_variants.is_empty() {
                    hub.recall_evidence(&query, &options)?
                } else {
                    hub.recall_evidence_with_query_variants(&query, &query_variants, &options)?
                }
            };
            if prompt {
                if as_json {
                    return Err(Box::new(MemoryError::InvalidInput(
                        "--prompt 输出模型可读文本，不能与 --json 同时使用".into(),
                    )));
                }
                print!("{}", hub.render_evidence_for_model(&pack));
                return Ok(0);
            }
            report_evidence_pack(&pack, as_json)
        }
        Command::Timeline {
            claim_key,
            namespace,
        } => {
            let entries = hub.claim_timeline(&namespace, &claim_key)?;
            if as_json {
                return emit_json(&entries);
            }
            println!(
                "主张时间线 namespace={} claim_key={}：{} 个版本",
                namespace,
                claim_key,
                entries.len()
            );
            for entry in entries {
                let from = entry
                    .valid_from
                    .map_or_else(|| "-∞".to_string(), |value| value.to_string());
                let until = entry
                    .valid_until
                    .map_or_else(|| "+∞".to_string(), |value| value.to_string());
                println!(
                    "- {} [{}, {}) status={} verified={} supersedes={} superseded_by={}",
                    entry.doc_id,
                    from,
                    until,
                    lifecycle_status_label(entry.status),
                    entry.verified,
                    entry.supersedes.as_deref().unwrap_or("（无）"),
                    entry.superseded_by.as_deref().unwrap_or("（无）"),
                );
                println!("  {}", entry.text.replace('\n', " ⏎ "));
            }
            Ok(0)
        }
        Command::Maintain { policy } => {
            let raw = std::fs::read_to_string(&policy).map_err(|err| {
                MemoryError::Config(format!("读取维护策略文件 {} 失败: {err}", policy.display()))
            })?;
            let policy: agfm_core::MaintenancePolicy = serde_json::from_str(&raw)
                .map_err(|err| MemoryError::Config(format!("解析维护策略 JSON 失败: {err}")))?;
            let report = hub.run_maintenance(&policy)?;
            if as_json {
                return emit_json(&report);
            }
            println!("确定性维护完成：逻辑时钟 now={}", report.now);
            if let Some(derived) = &report.derived {
                println!(
                    "  派生知识隔离：新归档 {} 篇，审计影响 {} 篇",
                    derived.quarantined.len(),
                    derived.audit.affected.len()
                );
            } else {
                println!("  派生知识隔离：未启用");
            }
            if let Some(consolidation) = &report.consolidation {
                println!(
                    "  Episode 巩固：扫描 {}，新建 {}，关联既有 {}，需确认 {}",
                    consolidation.scanned_episodes,
                    consolidation.created,
                    consolidation.linked_existing,
                    consolidation.needs_confirmation
                );
            } else {
                println!("  Episode 巩固：未启用");
            }
            if let Some(lifecycle) = &report.lifecycle {
                println!(
                    "  生命周期软归档：本次归档 {} 篇，当前 Active {}，Archived {}",
                    lifecycle.archived.len(),
                    lifecycle.active,
                    lifecycle.archived_total
                );
            } else {
                println!("  生命周期软归档：未启用");
            }
            Ok(0)
        }
        Command::Erase { doc_id } => {
            let report = hub.erase_knowledge(&doc_id)?;
            let clean = report.verified_clean;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "定向硬擦除 {}：活文档删除={}，证据引用脱去={}，supersedes 引用清理={}",
                    report.doc_id,
                    report.doc_removed,
                    report.evidence_references_scrubbed,
                    report.supersedes_references_cleared
                );
                println!(
                    "  副本清除：staging {} 文件，archival {} 文件，访问审计 {} 条，上下文 {} 条，快照 {}，检查点历史清空={}（{} 个）",
                    report.staging_files_cleared,
                    report.archival_files_cleared,
                    report.access_audit_events_cleared,
                    report.context_entries_cleared,
                    report.snapshots_deleted.len(),
                    report.checkpoint_history_cleared,
                    report.checkpoints_deleted.len()
                );
                println!(
                    "  保护性整类清除：Episode={}（孤儿证据引用 {}），图={}，审查文件 {}，行为文件 {}",
                    report.episodes_history_cleared,
                    report.episode_evidence_references_scrubbed,
                    report.graph_history_cleared,
                    report.review_files_cleared,
                    report.behavior_files_cleared
                );
                println!(
                    "  统一残留复核：verified_clean={}，剩余 {} 个文件",
                    report.verified_clean,
                    report.residual_files.len()
                );
                for residual in &report.residual_files {
                    println!("    {residual}");
                }
                if !clean {
                    println!("仍有残留：这不是完整擦除成功；请清除列出的副本后重新运行确认。");
                }
            }
            Ok(if clean { 0 } else { EXIT_NEEDS_ACTION })
        }
        Command::Derived { command } => match command {
            DerivedCommand::Audit => {
                let audit = hub.audit_derived_memory();
                if as_json {
                    return emit_json(&audit);
                }
                println!(
                    "派生知识证据审计：扫描 {} 篇知识、{} 条 Episode 引用（有效 {}），{} 篇受影响。",
                    audit.scanned_documents,
                    audit.episode_references_checked,
                    audit.active_references,
                    audit.affected.len()
                );
                for impact in &audit.affected {
                    println!(
                        "{} [{}] [{}] status={}",
                        impact.doc_id,
                        impact.category,
                        impact.namespace,
                        lifecycle_status_label(impact.status)
                    );
                    for issue in &impact.evidence {
                        let state = match issue.state {
                            agfm_core::DerivedEvidenceState::Retracted => "retracted",
                            agfm_core::DerivedEvidenceState::Superseded => "superseded",
                            agfm_core::DerivedEvidenceState::Missing => "missing",
                        };
                        match &issue.superseded_by {
                            Some(replacement) => println!(
                                "  episode {} state={} superseded_by={}",
                                issue.episode_id, state, replacement
                            ),
                            None => println!("  episode {} state={}", issue.episode_id, state),
                        }
                    }
                }
                Ok(0)
            }
            DerivedCommand::Quarantine => {
                let report = hub.quarantine_invalid_derived_memory()?;
                if as_json {
                    return emit_json(&report);
                }
                println!(
                    "派生知识隔离：新归档 {} 篇，受影响且已归档 {} 篇，审计命中 {} 篇。",
                    report.quarantined.len(),
                    report.already_archived,
                    report.audit.affected.len()
                );
                for doc_id in &report.quarantined {
                    println!("  archived {}", doc_id);
                }
                Ok(0)
            }
        },
        Command::Passage {
            query,
            top_k,
            category,
            tags,
            namespace,
            include_archived,
            passage_chars,
            passage_overlap,
            as_of,
        } => {
            let mut options = SearchOptions::default().mode(SearchMode::Bm25);
            if let Some(at) = as_of {
                options = options.as_of(at);
            }
            if include_archived {
                options = options.include_archived(true);
            }
            if let Some(top_k) = top_k {
                options = options.top_k(top_k);
            }
            if let Some(category) = category {
                options = options.category(category);
            }
            if !tags.is_empty() {
                options = options.require_tags(tags);
            }
            if let Some(namespace) = namespace {
                options = options.namespace(namespace);
            }
            let hits = if let Some(token) = &token {
                let mut session = hub.session(token)?;
                session.search_passages(&query, &options, passage_chars, passage_overlap)?
            } else {
                hub.search_passages(&query, &options, passage_chars, passage_overlap)?
            };
            report_passage_hits(&hits, as_json)
        }
        Command::Knowledge { command } => match command {
            KnowledgeCommand::List {
                category,
                namespace,
            } => {
                let mut docs = if let Some(token) = &token {
                    let session = hub.session(token)?;
                    session.list(category.as_deref())
                } else {
                    hub.list_knowledge(category.as_deref())
                };
                if let Some(namespace) = namespace {
                    docs.retain(|doc| doc.namespace == namespace);
                }
                if as_json {
                    return emit_json(&docs);
                }
                if docs.is_empty() {
                    println!("（没有知识）");
                    return Ok(0);
                }
                for doc in docs {
                    println!(
                        "{} [{}] [{}] {} rev={} imp={}{} status={} :: {}",
                        doc.doc_id,
                        doc.category,
                        doc.namespace,
                        trust_label(doc.verified, doc.provenance),
                        doc.revision,
                        doc.importance,
                        if doc.pinned { " pinned" } else { "" },
                        lifecycle_status_label(doc.status),
                        doc.text.replace('\n', " ⏎ ")
                    );
                }
                Ok(0)
            }
            KnowledgeCommand::Get { doc_id } => {
                let doc = if let Some(token) = &token {
                    let mut session = hub.session(token)?;
                    session.get(&doc_id)?
                } else {
                    hub.get_knowledge(&doc_id).cloned()
                };
                match doc {
                    Some(doc) => {
                        if as_json {
                            return emit_json(&doc);
                        }
                        println!("{}", serde_json::to_string_pretty(&doc)?);
                        Ok(0)
                    }
                    None => Err(Box::new(MemoryError::NotFound(format!(
                        "知识条目不存在: {doc_id}"
                    )))),
                }
            }
            KnowledgeCommand::Confirm { doc_id } => {
                let doc = if let Some(token) = &token {
                    let mut session = hub.session(token)?;
                    session.confirm(&doc_id)?
                } else {
                    hub.confirm_knowledge(&doc_id)?
                };
                if as_json {
                    return emit_json(&doc);
                }
                println!(
                    "知识 {}：verified={}，provenance={}，source={}，revision={}",
                    doc.doc_id, doc.verified, doc.provenance, doc.source, doc.revision
                );
                Ok(0)
            }
            KnowledgeCommand::Reinforce { doc_id, now } => {
                let doc = if let Some(token) = &token {
                    let mut session = hub.session(token)?;
                    session.reinforce(&doc_id, now)?
                } else {
                    hub.reinforce_knowledge(&doc_id, now)?
                };
                if as_json {
                    return emit_json(&doc);
                }
                println!(
                    "已强化知识 {}：importance={}，reinforcement_count={}，last_reinforced_at={:?}，status={}，revision={}",
                    doc.doc_id,
                    doc.importance,
                    doc.reinforcement_count,
                    doc.last_reinforced_at,
                    lifecycle_status_label(doc.status),
                    doc.revision
                );
                Ok(0)
            }
            KnowledgeCommand::Update {
                doc_id,
                category,
                source,
                provenance,
                verified,
                confidence,
                clear_confidence,
                tags,
                clear_tags,
                concepts,
                clear_concepts,
                importance,
                pinned,
                archive,
                activate,
                ttl,
                clear_ttl,
            } => {
                let mut update = KnowledgeUpdate::new();
                if let Some(category) = category {
                    update = update.category(category);
                }
                if let Some(source) = source {
                    update = update.source(source);
                }
                if let Some(provenance) = provenance {
                    update = update.provenance(provenance);
                }
                if let Some(verified) = verified {
                    update = update.verified(verified);
                }
                if let Some(confidence) = confidence {
                    update = update.confidence(confidence);
                }
                if clear_confidence {
                    update = update.clear_confidence();
                }
                if clear_tags {
                    update = update.tags(Vec::<String>::new());
                } else if !tags.is_empty() {
                    update = update.tags(tags);
                }
                if clear_concepts {
                    update = update.clear_concepts();
                } else if !concepts.is_empty() {
                    update = update.concepts(concepts);
                }
                if let Some(importance) = importance {
                    update = update.importance(importance);
                }
                if let Some(pinned) = pinned {
                    update = update.pinned(pinned);
                }
                if archive {
                    update = update.archive();
                }
                if activate {
                    update = update.activate();
                }
                if let Some(ttl) = ttl {
                    update = update.ttl(ttl);
                }
                if clear_ttl {
                    update = update.clear_ttl();
                }
                let doc = if let Some(token) = &token {
                    let mut session = hub.session(token)?;
                    session.update_metadata(&doc_id, update)?
                } else {
                    hub.update_knowledge_metadata(&doc_id, update)?
                };
                if as_json {
                    return emit_json(&doc);
                }
                println!(
                    "已更新知识 {}：category={}，verified={}，provenance={}，revision={}",
                    doc.doc_id, doc.category, doc.verified, doc.provenance, doc.revision
                );
                Ok(0)
            }
            KnowledgeCommand::BuildPassageIndex {
                passage_chars,
                passage_overlap,
            } => {
                let report = hub.build_passage_index(passage_chars, passage_overlap)?;
                if as_json {
                    return emit_json(&report);
                }
                println!(
                    "passage 索引已持久化：documents={}，新写入={}，复用={}；每窗 {} 字符 / 重叠 {} 字符。",
                    report.documents,
                    report.built,
                    report.reused,
                    report.passage_chars,
                    report.overlap_chars
                );
                Ok(0)
            }
            KnowledgeCommand::Remove { doc_id } => {
                let removed = if let Some(token) = &token {
                    let mut session = hub.session(token)?;
                    session.remove(&doc_id)?
                } else {
                    hub.remove_knowledge(&doc_id)?
                };
                if !removed {
                    return Err(Box::new(MemoryError::NotFound(format!(
                        "知识条目不存在: {doc_id}"
                    ))));
                }
                if as_json {
                    return emit_json(&json!({"deleted": true, "doc_id": doc_id}));
                }
                println!("已删除知识 {doc_id}");
                Ok(0)
            }
        },
        Command::Decide {
            decision,
            risk,
            thesis,
            antithesis,
            irreversible,
            recoverable_via,
        } => {
            let mut request = DecisionRequest::new(decision, risk);
            if let Some(thesis) = thesis {
                request = request.thesis(thesis);
            }
            if let Some(antithesis) = antithesis {
                request = request.antithesis(antithesis);
            }
            if let Some(irreversible) = irreversible {
                request = request.irreversible(irreversible);
            }
            if let Some(recoverable_via) = recoverable_via {
                request = request.recoverable_via(recoverable_via);
            }
            let review = hub.review_decision(request)?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&review)?);
                return Ok(match review.outcome {
                    agfm_core::ReviewOutcome::Approved => 0,
                    agfm_core::ReviewOutcome::NeedsMoreInfo => EXIT_NEEDS_ACTION,
                    agfm_core::ReviewOutcome::Rejected => EXIT_REJECTED,
                });
            }
            println!(
                "结论: {}（{}）",
                review.outcome,
                outcome_label(review.outcome)
            );
            println!("decision_id: {}", review.decision_id);
            println!("是否进入审查: {}", review.reviewed);
            println!("是否批准: {}", review.approved);
            println!("说明: {}", review.reason);
            println!(
                "审计（不参与判定）: gate={} thesis_weight={:.4} antithesis_weight={:.4} risk_adjusted_score={:.4}",
                review.audit.gate.as_str(),
                review.audit.thesis_weight,
                review.audit.antithesis_weight,
                review.audit.risk_adjusted_score
            );
            Ok(match review.outcome {
                agfm_core::ReviewOutcome::Approved => 0,
                agfm_core::ReviewOutcome::NeedsMoreInfo => EXIT_NEEDS_ACTION,
                agfm_core::ReviewOutcome::Rejected => EXIT_REJECTED,
            })
        }
        Command::Behavior { command } => match command {
            BehaviorCommand::Register {
                behavior_id,
                pattern,
                description,
                status,
            } => {
                let behavior =
                    hub.register_behavior(&behavior_id, &pattern, &description, status)?;
                if as_json {
                    return emit_json(&behavior);
                }
                println!(
                    "已注册行为 {}，状态 {}",
                    behavior.behavior_id, behavior.status
                );
                Ok(0)
            }
            BehaviorCommand::List { status } => {
                let behaviors = hub.list_behaviors(status);
                if as_json {
                    return emit_json(&behaviors);
                }
                if behaviors.is_empty() {
                    println!("（没有行为模式）");
                    return Ok(0);
                }
                for behavior in behaviors {
                    println!(
                        "{} [{}] {} :: {}",
                        behavior.behavior_id,
                        behavior.status,
                        behavior.pattern,
                        behavior.description
                    );
                }
                Ok(0)
            }
            BehaviorCommand::Get { behavior_id } => match hub.get_behavior(&behavior_id) {
                Some(behavior) => {
                    if as_json {
                        return emit_json(behavior);
                    }
                    println!("{}", serde_json::to_string_pretty(behavior)?);
                    Ok(0)
                }
                None => Err(Box::new(MemoryError::NotFound(format!(
                    "行为模式不存在: {behavior_id}"
                )))),
            },
            BehaviorCommand::Activate { behavior_id } => {
                let ok = hub.activate_behavior(&behavior_id)?;
                report_behavior_status(&hub, as_json, &behavior_id, "已激活（in_progress）", ok)
            }
            BehaviorCommand::Complete { behavior_id } => {
                let ok = hub.complete_behavior(&behavior_id)?;
                report_behavior_status(&hub, as_json, &behavior_id, "已完成（done）", ok)
            }
            BehaviorCommand::Retire { behavior_id } => {
                let ok = hub.retire_behavior(&behavior_id)?;
                report_behavior_status(&hub, as_json, &behavior_id, "已退场（retired）", ok)
            }
        },
        Command::Context { command } => match command {
            ContextCommand::Add { text, source } => {
                let added = hub.add_to_context(&text, &source)?;
                if as_json {
                    return emit_json(&json!({"added": added, "context": hub.context_info()}));
                }
                if added {
                    println!("已加入上下文。");
                } else {
                    println!("文本为空，未写入。");
                }
                let info = hub.context_info();
                println!(
                    "上下文: {}/{} tokens（{} 条）",
                    info.current_tokens, info.max_tokens, info.entry_count
                );
                Ok(0)
            }
            ContextCommand::Info => {
                let info = hub.context_info();
                if as_json {
                    return emit_json(&info);
                }
                println!(
                    "上下文: {}/{} tokens（{:.2}%，{} 条）",
                    info.current_tokens,
                    info.max_tokens,
                    info.usage_ratio * 100.0,
                    info.entry_count
                );
                Ok(0)
            }
            ContextCommand::Show => {
                let text = hub.context_text();
                if as_json {
                    return emit_json(&json!({"text": text}));
                }
                print!("{text}");
                Ok(0)
            }
            ContextCommand::Clear { no_snapshot } => {
                let snapshot_created = !no_snapshot && hub.config().snapshot_on_context_clear;
                let cleared = hub.clear_context(if no_snapshot { Some(false) } else { None })?;
                if as_json {
                    return emit_json(&json!({
                        "tokens_cleared": cleared,
                        "snapshot_created": snapshot_created
                    }));
                }
                println!(
                    "已清空上下文（清除 {cleared} tokens，{}）",
                    if snapshot_created {
                        "已创建清除前快照"
                    } else {
                        "未创建快照"
                    }
                );
                Ok(0)
            }
        },
        Command::Cleanup => {
            let report = hub.full_cleanup()?;
            let code = if report.archival.failed > 0 {
                EXIT_ATTENTION
            } else {
                0
            };
            if as_json {
                println!("{}", serde_json::to_string_pretty(&report)?);
                return Ok(code);
            }
            println!(
                "归档: archived={} skipped={} failed={}",
                report.archival.archived, report.archival.skipped, report.archival.failed
            );
            println!("清理过期流水文件: {}", report.expired_staging_removed);
            println!("归档分类: {:?}", report.archival_categories);
            println!("知识分类统计: {:?}", report.knowledge_category_stats);
            println!(
                "上下文: {}/{} tokens；快照数: {}",
                report.context_info.current_tokens,
                report.context_info.max_tokens,
                report.snapshots
            );
            println!("全量记忆检查点: {}", report.memory_checkpoints);
            Ok(code)
        }
        Command::Stats => {
            let stats = hub.stats()?;
            if as_json {
                return emit_json(&stats);
            }
            println!("workspace: {}", stats.workspace);
            println!("临时流水: {}", stats.staging_records);
            println!("归档分类: {:?}", stats.archived_by_category);
            println!("快照: {}", stats.snapshots);
            println!(
                "全量记忆检查点: {}；分支: {}（当前 {}）",
                stats.memory_checkpoints, stats.memory_branches, stats.memory_branch
            );
            println!(
                "知识文档: {} {:?}",
                stats.knowledge_docs, stats.knowledge_by_category
            );
            println!(
                "Episode: {} {:?}",
                stats.episodes, stats.episodes_by_namespace
            );
            println!(
                "概念: {} {:?}；关系: {}",
                stats.concepts, stats.concepts_by_namespace, stats.relations
            );
            println!("行为模式: {}", stats.behaviors);
            println!(
                "上下文: {}/{} tokens（{} 条）",
                stats.context.current_tokens, stats.context.max_tokens, stats.context.entry_count
            );
            if let Some(file) = stats.active_staging_file {
                println!("当前流水文件: {file}");
            }
            println!(
                "命名空间: {}；有效能力令牌: {}",
                stats.namespaces, stats.active_capabilities
            );
            Ok(0)
        }
        Command::Usage => {
            let usage = hub.workspace_usage()?;
            if as_json {
                return emit_json(&usage);
            }
            println!("workspace 实际占用: {} 字节", usage.total_bytes);
            for (area, bytes) in &usage.by_area {
                println!("  {area}: {bytes} 字节");
            }
            Ok(0)
        }
        Command::Recover => {
            // MemoryHub::open 已在加载各 Store 前完成 restore / clear / batch 中断事务的恢复或清理。
            let recovered_transactions = recover_before
                .expect("recover 前已做只读体检")
                .issues
                .into_iter()
                .filter(|issue| issue.layer == "transactions")
                .collect::<Vec<_>>();
            drop(hub);
            let report = agfm_core::diagnose_workspace(&workspace);
            if as_json {
                let healthy = report.healthy;
                let wrapped = RecoverReport {
                    recovered_transactions,
                    report,
                };
                println!("{}", serde_json::to_string_pretty(&wrapped)?);
                return Ok(if healthy { 0 } else { EXIT_ATTENTION });
            }
            if recovered_transactions.is_empty() {
                println!("打开时未发现中断事务残留。");
            } else {
                println!(
                    "打开时发现 {} 个中断事务残留，已由本次正常打开完成恢复 / 清理：",
                    recovered_transactions.len()
                );
                for issue in &recovered_transactions {
                    println!("- {}", issue.path);
                }
            }
            health_report(&report, as_json)
        }
        Command::Doctor { .. } => unreachable!("doctor is handled before opening MemoryHub"),
        Command::ClearAll { yes } => {
            if !yes {
                if as_json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&json!({
                            "refused": true,
                            "error": "confirmation_required",
                            "message": "clear-all 会删除 workspace 里全部记忆数据；确认请加 --yes",
                            "required_flag": "--yes"
                        }))?
                    );
                } else {
                    eprintln!("clear-all 会删除 workspace 里全部记忆数据；确认请加 --yes");
                }
                return Ok(EXIT_ATTENTION);
            }
            let removed = hub.clear_all()?;
            if as_json {
                return emit_json(&json!({"deleted_files": removed}));
            }
            println!("已清空全部记忆数据（删除 {removed} 个文件）。");
            Ok(0)
        }
        Command::Namespace { command } => match command {
            NamespaceCommand::Create { name } => {
                let info = hub.create_namespace(&name)?;
                if as_json {
                    return emit_json(&info);
                }
                println!(
                    "已创建命名空间 {}（created_at={}）",
                    info.name, info.created_at
                );
                Ok(0)
            }
            NamespaceCommand::List => {
                let infos = hub.list_namespaces();
                if as_json {
                    return emit_json(&infos);
                }
                for info in infos {
                    println!(
                        "{}  docs={}  created_at={}",
                        info.name, info.docs, info.created_at
                    );
                }
                Ok(0)
            }
        },
        Command::Capability { command } => match command {
            CapabilityCommand::Grant {
                label,
                rights,
                namespaces,
                expires_at,
            } => {
                let mut request = GrantRequest::new(label)
                    .rights(rights)
                    .namespaces(namespaces);
                if let Some(expires_at) = expires_at {
                    request = request.expires_at(expires_at);
                }
                let granted = hub.grant_capability(request)?;
                if as_json {
                    return emit_json(&granted);
                }
                let capability = &granted.capability;
                println!("已签发能力令牌 {}", capability.token_id);
                println!("标签: {}", capability.label);
                println!(
                    "权利: {}",
                    capability
                        .rights
                        .iter()
                        .map(|right| right.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                println!("命名空间: {}", capability.namespaces.join(", "));
                if let Some(expires_at) = &capability.expires_at {
                    println!("过期时间: {expires_at}");
                }
                println!("令牌（只显示这一次，请安全保存）: {}", granted.token);
                Ok(0)
            }
            CapabilityCommand::List => {
                let capabilities = hub.list_capabilities();
                if as_json {
                    return emit_json(&capabilities);
                }
                if capabilities.is_empty() {
                    println!("（没有能力令牌）");
                    return Ok(0);
                }
                for capability in capabilities {
                    println!(
                        "{}  {}  rights=[{}]  namespaces=[{}]  active={}",
                        capability.token_id,
                        capability.label,
                        capability
                            .rights
                            .iter()
                            .map(|right| right.as_str())
                            .collect::<Vec<_>>()
                            .join(","),
                        capability.namespaces.join(","),
                        capability.active
                    );
                }
                Ok(0)
            }
            CapabilityCommand::Revoke { token_id } => {
                let revoked = hub.revoke_capability(&token_id)?;
                if !revoked {
                    return Err(Box::new(MemoryError::NotFound(format!(
                        "能力令牌不存在: {token_id}"
                    ))));
                }
                if as_json {
                    return emit_json(&json!({"revoked": true, "token_id": token_id}));
                }
                println!("已撤销能力令牌 {token_id}");
                Ok(0)
            }
            CapabilityCommand::Audit { limit } => {
                let events = hub.access_audit()?;
                let start = events.len().saturating_sub(limit);
                let slice = &events[start..];
                if as_json {
                    return emit_json(&slice);
                }
                if slice.is_empty() {
                    println!("（没有访问审计事件）");
                    return Ok(0);
                }
                for event in slice {
                    let mut line = format!("{} {:?}", event.at, event.kind);
                    if let Some(token_id) = &event.token_id {
                        line.push_str(&format!(" token={token_id}"));
                    }
                    if let Some(namespace) = &event.namespace {
                        line.push_str(&format!(" ns={namespace}"));
                    }
                    if let Some(detail) = &event.detail {
                        line.push_str(&format!(" detail={detail}"));
                    }
                    println!("{line}");
                }
                Ok(0)
            }
        },
        Command::Episode { command } => {
            match command {
                EpisodeCommand::Record {
                    episode_id,
                    namespace,
                    fields,
                } => {
                    let mut request = episode_request_from_fields(fields)?;
                    if let Some(episode_id) = episode_id {
                        request = request.episode_id(episode_id);
                    }
                    if let Some(namespace) = namespace {
                        request = request.namespace(namespace);
                    }
                    let episode = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.record_episode(request)?
                    } else {
                        hub.record_episode(request)?
                    };
                    if as_json {
                        return emit_json(&episode);
                    }
                    println!(
                        "已记录 Episode {} [{}] {} @{} importance={} status={} :: {}",
                        episode.episode_id,
                        episode.namespace,
                        episode.kind,
                        episode.occurred_at,
                        episode.importance,
                        episode_status_label(episode.status),
                        episode.summary
                    );
                    Ok(0)
                }
                EpisodeCommand::Get { episode_id } => {
                    let episode = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.get_episode(&episode_id)?
                    } else {
                        hub.get_episode(&episode_id).cloned()
                    };
                    match episode {
                        Some(episode) => {
                            if as_json {
                                return emit_json(&episode);
                            }
                            println!("{}", serde_json::to_string_pretty(&episode)?);
                            Ok(0)
                        }
                        None => Err(Box::new(MemoryError::NotFound(format!(
                            "Episode 不存在: {episode_id}"
                        )))),
                    }
                }
                EpisodeCommand::List { namespace } => {
                    let mut episodes = if let Some(token) = &token {
                        let session = hub.session(token)?;
                        session.list_episodes()
                    } else {
                        hub.list_episodes(None)
                    };
                    if let Some(namespace) = namespace {
                        episodes.retain(|episode| episode.namespace == namespace);
                    }
                    if as_json {
                        return emit_json(&episodes);
                    }
                    if episodes.is_empty() {
                        println!("（没有事件）");
                        return Ok(0);
                    }
                    for episode in episodes {
                        println!(
                            "{} [{}] {} @{} importance={} status={} :: {}",
                            episode.episode_id,
                            episode.namespace,
                            episode.kind,
                            episode.occurred_at,
                            episode.importance,
                            episode_status_label(episode.status),
                            episode.summary.replace('\n', " ⏎ ")
                        );
                    }
                    Ok(0)
                }
                EpisodeCommand::Search {
                    query,
                    top_k,
                    namespace,
                    kind,
                    participants,
                    tags,
                    roles,
                    location,
                    from,
                    to,
                    min_importance,
                    include_withdrawn,
                } => {
                    let mut options = EpisodeSearchOptions::default();
                    if let Some(top_k) = top_k {
                        options = options.top_k(top_k);
                    }
                    if let Some(namespace) = namespace {
                        options = options.namespace(namespace);
                    }
                    if let Some(kind) = kind {
                        options = options.kind(kind);
                    }
                    for participant in participants {
                        options = options.participant(participant);
                    }
                    if !tags.is_empty() {
                        options = options.require_tags(tags);
                    }
                    for role in parse_episode_roles(&roles)? {
                        options = options.role(role.participant, role.role);
                    }
                    if let Some(location) = location {
                        options = options.location(location);
                    }
                    options.from_occurred_at = from;
                    options.to_occurred_at = to;
                    if let Some(min_importance) = min_importance {
                        options = options.min_importance(min_importance);
                    }
                    if include_withdrawn {
                        options = options.include_withdrawn(true);
                    }
                    let (hits, hidden) = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        let outcome = session.search_episodes(&query, &options)?;
                        (outcome.hits, outcome.hidden)
                    } else {
                        (hub.search_episodes(&query, &options)?, 0usize)
                    };
                    if as_json {
                        if token.is_some() {
                            return emit_json(&json!({"hits": hits, "hidden": hidden}));
                        }
                        return emit_json(&hits);
                    }
                    if hits.is_empty() {
                        if hidden > 0 {
                            println!("可读范围内没有命中；另有 {hidden} 条命中在令牌未授权的命名空间内。");
                        } else {
                            println!("没有命中。");
                        }
                        return Ok(0);
                    }
                    for (index, hit) in hits.iter().enumerate() {
                        println!(
                            "{}. [{:.4}] {} [{}] {} @{} status={} importance={}",
                            index + 1,
                            hit.score,
                            hit.episode.episode_id,
                            hit.episode.namespace,
                            hit.episode.kind,
                            hit.episode.occurred_at,
                            episode_status_label(hit.episode.status),
                            hit.episode.importance
                        );
                        println!("   {}", hit.snippet.replace('\n', " ⏎ "));
                    }
                    if hidden > 0 {
                        println!("另有 {hidden} 条命中在令牌未授权的命名空间内。");
                    }
                    Ok(0)
                }
                EpisodeCommand::Retract {
                    episode_id,
                    reason,
                    at,
                } => {
                    let correction = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.retract_episode(&episode_id, &reason, at)?
                    } else {
                        hub.retract_episode(&episode_id, &reason, at)?
                    };
                    if as_json {
                        return emit_json(&correction);
                    }
                    println!(
                        "已撤回 Episode {}：{}（at={}）",
                        correction.episode_id, correction.reason, correction.at
                    );
                    Ok(0)
                }
                EpisodeCommand::Correct {
                    episode_id,
                    new_id,
                    reason,
                    at,
                    fields,
                } => {
                    let mut replacement = episode_request_from_fields(fields)?;
                    if let Some(new_id) = new_id {
                        replacement = replacement.episode_id(new_id);
                    }
                    let correction = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.correct_episode(&episode_id, replacement, &reason, at)?
                    } else {
                        hub.correct_episode(&episode_id, replacement, &reason, at)?
                    };
                    if as_json {
                        return emit_json(&correction);
                    }
                    println!(
                        "已更正 Episode {} → {}：{}（at={}）",
                        correction.episode_id,
                        correction.superseded_by.as_deref().unwrap_or("-"),
                        correction.reason,
                        correction.at
                    );
                    Ok(0)
                }
                EpisodeCommand::Remove { episode_id } => {
                    let removed = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.remove_episode(&episode_id)?
                    } else {
                        hub.remove_episode(&episode_id)?
                    };
                    if !removed {
                        return Err(Box::new(MemoryError::NotFound(format!(
                            "Episode 不存在: {episode_id}"
                        ))));
                    }
                    if as_json {
                        return emit_json(&json!({"deleted": true, "episode_id": episode_id}));
                    }
                    println!("已删除 Episode {episode_id}");
                    Ok(0)
                }
                EpisodeCommand::Consolidate {
                    category,
                    min_importance,
                    namespace,
                    kinds,
                    from,
                    to,
                    max_items,
                } => {
                    let mut policy = ConsolidationPolicy::new(category)
                        .min_importance(min_importance)
                        .max_items(max_items);
                    if let Some(namespace) = namespace {
                        policy = policy.namespace(namespace);
                    }
                    if !kinds.is_empty() {
                        policy = policy.episode_kinds(kinds);
                    }
                    policy.from_occurred_at = from;
                    policy.to_occurred_at = to;
                    let report = hub.consolidate_episodes(&policy)?;
                    if as_json {
                        return emit_json(&report);
                    }
                    println!(
                    "Episode 巩固完成：扫描 {} 条，新建 {}，关联既有 {}，需要确认 {}，跳过（撤回/更正）{}，跳过（策略）{}，已关联 {}，超出上限 {}。",
                    report.scanned_episodes,
                    report.created,
                    report.linked_existing,
                    report.needs_confirmation,
                    report.skipped_withdrawn,
                    report.skipped_by_policy,
                    report.already_linked,
                    report.deferred_by_limit
                );
                    for item in &report.items {
                        println!(
                            "- {} → {} {}",
                            item.episode_id,
                            item.outcome.as_str(),
                            item.doc_id.as_deref().unwrap_or("-")
                        );
                    }
                    Ok(0)
                }
            }
        }
        Command::Graph { command } => match command {
            GraphCommand::Concept { command } => match command {
                GraphConceptCommand::Upsert {
                    concept_id,
                    name,
                    namespace,
                    aliases,
                    description,
                } => {
                    let mut request = ConceptRequest::new(concept_id, name).aliases(aliases);
                    if let Some(namespace) = namespace {
                        request = request.namespace(namespace);
                    }
                    if let Some(description) = description {
                        request = request.description(description);
                    }
                    let concept = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.upsert_concept(request)?
                    } else {
                        hub.upsert_concept(request)?
                    };
                    if as_json {
                        return emit_json(&concept);
                    }
                    println!(
                        "已写入概念 {} [{}] {}（别名 {} 个）",
                        concept.concept_id,
                        concept.namespace,
                        concept.name,
                        concept.aliases.len()
                    );
                    Ok(0)
                }
                GraphConceptCommand::Get { concept_id } => {
                    let concept = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.get_concept(&concept_id)?
                    } else {
                        hub.get_concept(&concept_id).cloned()
                    };
                    match concept {
                        Some(concept) => {
                            if as_json {
                                return emit_json(&concept);
                            }
                            println!("{}", serde_json::to_string_pretty(&concept)?);
                            Ok(0)
                        }
                        None => Err(Box::new(MemoryError::NotFound(format!(
                            "概念不存在: {concept_id}"
                        )))),
                    }
                }
                GraphConceptCommand::List { namespace } => {
                    let mut concepts = if let Some(token) = &token {
                        let session = hub.session(token)?;
                        session.list_concepts()
                    } else {
                        hub.list_concepts(None)
                    };
                    if let Some(namespace) = namespace {
                        concepts.retain(|concept| concept.namespace == namespace);
                    }
                    if as_json {
                        return emit_json(&concepts);
                    }
                    if concepts.is_empty() {
                        println!("（没有概念）");
                        return Ok(0);
                    }
                    for concept in concepts {
                        let aliases = if concept.aliases.is_empty() {
                            String::new()
                        } else {
                            format!(" aliases=[{}]", concept.aliases.join(", "))
                        };
                        println!(
                            "{} [{}] {}{}",
                            concept.concept_id, concept.namespace, concept.name, aliases
                        );
                    }
                    Ok(0)
                }
                GraphConceptCommand::Remove { concept_id } => {
                    let removed = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.remove_concept(&concept_id)?
                    } else {
                        hub.remove_concept(&concept_id)?
                    };
                    if as_json {
                        return emit_json(&json!({
                            "deleted": removed,
                            "concept_id": concept_id,
                        }));
                    }
                    if removed {
                        println!("已删除概念 {concept_id}（及其关系）");
                    } else {
                        println!("概念不存在：{concept_id}");
                    }
                    Ok(0)
                }
            },
            GraphCommand::Relation { command } => match command {
                GraphRelationCommand::Add {
                    from,
                    to,
                    kind,
                    weight,
                    note,
                } => {
                    let mut request = RelationRequest::new(from, to, kind).weight(weight);
                    if let Some(note) = note {
                        request = request.note(note);
                    }
                    let relation = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.relate(request)?
                    } else {
                        hub.relate(request)?
                    };
                    if as_json {
                        return emit_json(&relation);
                    }
                    println!(
                        "已写入关系 {} [{}] {} -[{} {:.3}]-> {}",
                        relation.relation_id,
                        relation.namespace,
                        relation.from,
                        relation.kind,
                        relation.weight,
                        relation.to
                    );
                    Ok(0)
                }
                GraphRelationCommand::Get { relation_id } => {
                    let relation = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.get_relation(&relation_id)?
                    } else {
                        hub.get_relation(&relation_id).cloned()
                    };
                    match relation {
                        Some(relation) => {
                            if as_json {
                                return emit_json(&relation);
                            }
                            println!("{}", serde_json::to_string_pretty(&relation)?);
                            Ok(0)
                        }
                        None => Err(Box::new(MemoryError::NotFound(format!(
                            "关系不存在: {relation_id}"
                        )))),
                    }
                }
                GraphRelationCommand::List { namespace } => {
                    let mut relations = if let Some(token) = &token {
                        let session = hub.session(token)?;
                        session.list_relations()
                    } else {
                        hub.list_relations(None)
                    };
                    if let Some(namespace) = namespace {
                        relations.retain(|relation| relation.namespace == namespace);
                    }
                    if as_json {
                        return emit_json(&relations);
                    }
                    if relations.is_empty() {
                        println!("（没有关系）");
                        return Ok(0);
                    }
                    for relation in relations {
                        println!(
                            "{} [{}] {} -[{} {:.3}]-> {}",
                            relation.relation_id,
                            relation.namespace,
                            relation.from,
                            relation.kind,
                            relation.weight,
                            relation.to
                        );
                    }
                    Ok(0)
                }
                GraphRelationCommand::Remove { relation_id } => {
                    let removed = if let Some(token) = &token {
                        let mut session = hub.session(token)?;
                        session.unrelate(&relation_id)?
                    } else {
                        hub.unrelate(&relation_id)?
                    };
                    if as_json {
                        return emit_json(&json!({
                            "deleted": removed,
                            "relation_id": relation_id,
                        }));
                    }
                    if removed {
                        println!("已删除关系 {relation_id}");
                    } else {
                        println!("关系不存在：{relation_id}");
                    }
                    Ok(0)
                }
            },
            GraphCommand::Associate {
                query,
                top_k,
                max_hops,
                hop_decay,
                min_score,
                seeds,
                relation_kinds,
                namespace,
                include_archived,
            } => {
                let mut options = AssociationOptions::default();
                if let Some(top_k) = top_k {
                    options = options.top_k(top_k);
                }
                if let Some(max_hops) = max_hops {
                    options = options.max_hops(max_hops);
                }
                if let Some(hop_decay) = hop_decay {
                    options = options.hop_decay(hop_decay);
                }
                if let Some(min_score) = min_score {
                    options = options.min_score(min_score);
                }
                if !seeds.is_empty() {
                    options = options.seeds(seeds);
                }
                if !relation_kinds.is_empty() {
                    options = options.relation_kinds(relation_kinds);
                }
                if let Some(namespace) = namespace {
                    options = options.namespace(namespace);
                }
                if include_archived {
                    options = options.include_archived(true);
                }
                let result = if let Some(token) = &token {
                    let mut session = hub.session(token)?;
                    session.associate(&query, &options)?
                } else {
                    hub.associate(&query, &options)?
                };
                if as_json {
                    return emit_json(&result);
                }
                if result.seed_concepts.is_empty() {
                    println!("没有匹配的概念种子。");
                } else {
                    println!("种子概念: {}", result.seed_concepts.join(", "));
                }
                for hit in &result.concepts {
                    println!(
                        "- {} [{:.4}] hops={} path={} :: {}",
                        hit.concept.concept_id,
                        hit.score,
                        hit.hops,
                        hit.path.join(" -> "),
                        hit.concept.name
                    );
                }
                if result.knowledge.is_empty() {
                    println!("（没有关联知识）");
                } else {
                    for item in &result.knowledge {
                        println!(
                            "* {} [{:.4}] matched=[{}] :: {}",
                            item.doc.doc_id,
                            item.score,
                            item.matched_concepts.join(", "),
                            item.doc.text.replace('\n', " ⏎ ")
                        );
                    }
                }
                Ok(0)
            }
        },
        Command::Lifecycle {
            now,
            stale_after,
            archive_at_or_below,
            keep_expired,
            apply,
        } => {
            let policy = LifecyclePolicy::new(stale_after)
                .archive_at_or_below(archive_at_or_below)
                .archive_expired(!keep_expired);
            let report = hub.sweep_lifecycle(now, &policy, apply)?;
            if as_json {
                return emit_json(&report);
            }
            if report.applied {
                println!(
                    "生命周期清理已应用（now={}）：归档 {} 条；Active {} 条，Archived {} 条；pinned 跳过 {} 条。",
                    report.now,
                    report.archived.len(),
                    report.active,
                    report.archived_total,
                    report.skipped_pinned
                );
            } else {
                println!(
                    "生命周期清理预览（now={}，未改动；加 --apply 才写盘）：将归档 {} 条；Active {} 条，Archived {} 条；pinned 跳过 {} 条。",
                    report.now,
                    report.archived.len(),
                    report.active,
                    report.archived_total,
                    report.skipped_pinned
                );
            }
            for item in &report.archived {
                println!(
                    "- {} [{}] {} effective_importance={} decay_steps={}",
                    item.doc_id,
                    item.namespace,
                    archive_reason_label(item.reason),
                    item.effective_importance,
                    item.decay_steps
                );
            }
            Ok(0)
        }
    }
}
