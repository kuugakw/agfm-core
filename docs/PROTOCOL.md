# AGFM Core 协议参考（0.11.2 发布版 v10；0.10.0 为 v9）

> 面向宿主 / 语言桥的接入者。文档总索引见 [docs/README](README.md)；
> 功能语义见 [使用手册](USAGE.md)，CLI 见 [CLI 参考](CLI.md)。

**状态**：0.7.0 发布了协议 **v1**（18 个命令；源码在 `protocol/`，协议 crate 0.1.0，`publish = false`，不单独发布到 crates.io）。
0.8.0 随源码发布独立 opt-in crate [`agfm-core-protocol`](https://github.com/kuugakw/agfm-core/blob/main/protocol/Cargo.toml) 与线协议 v6；
**最新发布核心 0.11.2 的协议为 `protocol_version = 10`**，与 0.11.0 相同。协议 crate 与核心 Cargo 版本均为 **0.11.2**（协议仍 `publish = false`，随核心源码与 GitHub Release 标签提供，不单独进入 crates.io）。上一协议版本 0.10.0 使用 v9。
0.8.1 曾把确认字段权限收紧留在 v6，该选择已被 0.8.2 纠正：v7 不新增字段 / 命令，正式纳入 0.8.1 的确认字段语义和本版作用域错误边界。
0.7.0 引入协议 v1（18 个命令）；v2 增加 `write_batch` 与 `quota_exceeded`（19 个）；v3 增加
`get_quota` 与 `set_quota_policy`（21 个）；v4 增加 `get_workspace_usage`（共 22 个命令）；v5 为
`write_batch` 增加知识 / Episode 删除操作；v6 为 `write_batch` 增加概念图写入 / 删除操作，并为检索增加
`required_tags` 与可选 passage 参数 / 响应字段。
v7 保持同形并提高版本，纳入 0.8.1 的确认字段权限收紧与 0.8.2 的作用域错误边界；v8 新增只读 `recall_evidence`（第 23 个）；
v9 新增宿主管理命令 `audit_derived_memory` / `quarantine_invalid_derived_memory`（共 25 个）。v10 为知识写入与检索增加主张级
`claim_key / valid_from / valid_until / supersedes / as_of`，并新增宿主命令 `run_maintenance` / `erase_knowledge` / `claim_timeline`
（共 28 个）。v1–v9 请求与响应被明确拒绝。
0.8.0 的写侧配额（含知识 + Episode 合计字节）可通过 `open_with_config` 的 `Config.quotas` 设置，也可在 v10 中读取 /
替换；超限返回 `quota_exceeded`。poisoned 加固不改变命令集合。

## 定位与边界

`agfm-core-protocol` 让非 Rust 宿主通过 JSON 调用一个已打开的 `MemoryHub`，而不是重写一套业务规则：

```text
宿主 / 语言桥（任意语言，自己负责 JSON 编解码与线程）
   │  带 protocol_version 的 JSON 命令  /  类型化 EngineCommand
   ▼
EngineMemory（agfm-core-protocol，安全 Rust，单向依赖 core）
   ▼
MemoryHub（agfm-core）→ 原有 JSON / JSONL workspace
```

- 依赖方向只有 `agfm-core-protocol → agfm-core`；核心 crate 不依赖、也不导出本包。根包用
  `exclude = ["protocol"]` 把协议源码排除在核心发布物之外，workspace 的 `default-members` 含三个包（含 FFI 预览），
  根目录 `cargo test` / `cargo clippy` 会一起验证。
- 没有第二套存储、没有复制业务校验；检查点恢复、冲突闸门、命名空间保护、poisoned 等行为全部来自核心。
- **`EngineMemory` 本身不是 C ABI / cdylib / 异步消息泵**。宿主语言桥把 JSON 交给 [`EngineMemory::execute_json`]
  即可；需要直接链接时另有可选的 [`agfm-core-ffi`](https://github.com/kuugakw/agfm-core/blob/main/protocol/ffi/README.md) C ABI 预览（薄包装同一 JSON 协议），
  协议不提供线程安全保证，句柄方法要求 `&mut self`，互斥 / 线程调度由宿主负责。
- **`EngineMemory` 不是安全沙箱**。它持有宿主全权 `MemoryHub`，`hub()` 可只读访问全部数据；不要把整个句柄暴露给
  只应拿到某张令牌 / 某个命名空间的不可信模型。仅持能力令牌时改用下文 [`ScopedEngineMemory`](#受限令牌句柄-scopedenginememoryrust-api)：
  它在协议命令层经核心 `MemorySession` 校验每次操作；但仍是同进程 Rust API，不是操作系统沙箱。
- **不是完整 API 镜像**。当前 v10 覆盖“写入（含主张时间）→ 检索 / 时间点检索 / 预算证据回忆 → 派生证据管理 → 显式维护 / 定向擦除 / 主张时间线 → 保护检查点 / 批量写删（含概念图）/ 配额管理 / workspace 占用观测”的宿主闭环；高级能力仍用原生 Rust API。

## 快速开始

```rust,no_run
use agfm_core_protocol::EngineMemory;

fn main() -> Result<(), agfm_core_protocol::EngineError> {
    let mut engine = EngineMemory::open("project_memory")?;

// JSON 线协议：请求必须带当前的 protocol_version（0.11.2 为 10）
    let reply = engine.execute_json(r#"{
"protocol_version": 10,
        "op": "remember",
        "params": {"text": "项目默认端口是 8080", "category": "project_facts"}
    }"#);
    println!("{reply}");

    // 任何宿主都必须先检查 ok 与 protocol_version，再读 result / error；
    // parse_envelope 只接受严格合法的成功信封，错误信封返回 EngineError。
    let value: serde_json::Value =
        EngineMemory::parse_envelope(&reply).expect("unexpected protocol error");
    assert_eq!(value["kind"], "remembered");
    Ok(())
}
```

类型化 Rust 调用不需要 `protocol_version` 字段（版本由 crate 的当前协议常量固定）：

```rust,no_run
use agfm_core_protocol::{EngineCommand, EngineMemory, RecallParams};

fn recall(engine: &mut EngineMemory) -> Result<(), agfm_core_protocol::EngineError> {
    let wire = EngineMemory::encode_command(&EngineCommand::Recall {
        params: RecallParams {
            query: "默认端口".to_string(),
            top_k: Some(3),
            category: None,
            namespace: None,
            mode: None,
            query_vector: None,
            include_archived: false,
            required_tags: Vec::new(),
            passages: false,
            passage_chars: None,
            passage_overlap: None,
            as_of: None,
        },
    })?;
assert!(wire.contains(r#""protocol_version":10"#));
    let _reply = engine.execute_json(&wire);
    Ok(())
}
```

也可以用 `EngineMemory::open_with_config(Config)` 传入完整核心配置，`engine.hub()` 只读访问底层 `MemoryHub`。

### 受限令牌句柄 `ScopedEngineMemory`（Rust API）

只应拿到某张能力令牌的调用方，不要使用 `EngineMemory` / `MemoryHub`；打开并持有
`ScopedEngineMemory::open(path, token)`（或 `open_with_config(config, token)`）。`open` 先用核心
`MemoryHub::session(token)` 验证令牌可以创建会话，之后每条 `execute` / `execute_json` 都重新经核心
`MemorySession` 校验当前权利、命名空间与撤销状态；令牌撤销 / 过期后后续命令被拒绝。同一 workspace 仍只有一个持有者。

该句柄不暴露 `hub()`，只接受令牌可授权范围内的知识与 Episode 单条命令及 `write_batch`（v6 起包括概念图操作）：
`remember`、`recall`、`recall_evidence`、`get_knowledge`、`list_knowledge`、`confirm_knowledge`、`record_episode`、
`search_episodes`、`write_batch` 与已支持的概念图操作。会话过期或撤销后，`list_knowledge` 等读取命令也返回权限错误，不再伪装成空列表。
每次调用都会走核心的权限检查与访问审计：越权命名空间 / 文档返回 `permission_denied`；`recall`（含 `passages=true`
的窗口数组）/ `search_episodes` 只返回令牌可读的 `hits` / `passages`，协议结果不携带核心 `SearchOutcome.hidden`，
因此不会把未授权命中的数量回给调用方。
读写 / 确认仍取决于令牌的 `AccessRight`；缺少 `Write` / `Confirm` 时对应命令被核心拒绝。

宿主管理命令（`status`、配额读写、`get_workspace_usage`、`stage`、`archive`、`create_namespace`、`context_*`、
`checkpoint_*`）在此句柄下仍一律返回 `permission_denied`。

`write_batch` 在受限句柄下先由核心 `MemorySession` **逐项预检**后才调用同一个核心批事务：`remember` / `record_episode`
按目标命名空间与 ID 检查 `write` 并要求命名空间存在；删除一项时，若目标在批开始前存在则按其实际命名空间检查 `write`，
不存在则与单条删除一样是成功的 `removed:false`、不要求权限。图操作按批次顺序在虚拟视图上预检：`upsert_concept`
按目标命名空间检查 `write` 并要求命名空间存在；`relate` 按起点概念（批开始前或本批此前新增）所在命名空间检查 `write`；
`remove_concept` 对当时可见概念按其命名空间检查，不存在不要求权限；`unrelate` 对当前已存在关系按其命名空间检查，
缺失不要求权限（本批先前 `relate` 新建的关系已由该 `relate` 的预检授权）。任何一项越权都在写盘前整批返回
`permission_denied`，不会留下部分写入；全部预检通过后仍受核心的冲突闸门、因果校验、`max_batch_operations`、配额、
`.agfm-batch-tx` 回滚 / 恢复约束，outcome 与全权 `write_batch` 相同。`write` 权利包含删除，不需要 `confirm`；
批次覆盖知识、Episode 与概念图三个 Store。受限句柄不新增线字段或命令；v7 的图 batch 与全权句柄使用同一套 op / outcome。

0.8.1 起，`ScopedEngineMemory` 的 `remember`（含 `write_batch` 里的 `remember` 项）若要求 `verified=true`、
`provenance=user` 或 `source=user-confirmed`，令牌必须同时持有目标命名空间的 `write + confirm`；仅 `write` 的请求会返回
`permission_denied`，缺权的批次在写盘前整批拒绝。已有 `ScopedEngineMemory` 每条命令重新建立核心 `MemorySession`，因此
令牌在打开句柄后过期 / 撤销也会在下一业务命令返回 `permission_denied`。0.8.2 将这些可观察语义变化正式纳入 **v7**，v8 / v9 保留相同确认权与作用域边界。
范围外目标的拒绝正文不包含隐藏命名空间名；跨命名空间 ID / 因果 / 关系端点冲突若由隐藏命名空间占用，返回脱敏的
`permission_denied` 而不是泄露归属的 `invalid_input`；批次同样整批预检。`recall` / 写入 / 更新的外部向量维度错误只报告请求维度，不含已有文档 ID 或维度。
`execute_json` / `encode_command` 的版本、信封与错误规则和 `EngineMemory` 相同。该边界不阻止宿主的其它代码或
同一进程内其它 API 持有完整 `MemoryHub`，`ScopedEngineMemory` 本身也不提供操作系统沙箱 / 线程安全 / C ABI
（可选 C ABI 预览见下文）。

## 线协议信封

**请求**：JSON 对象，必须含整数 `protocol_version`、字符串 `op`（snake_case）。有数据的命令把参数放在 `params` 对象中；
无参数命令（`status`、`get_quota`、`get_workspace_usage`、`checkpoint_list`、`checkpoint_branches`）没有 `params` 字段。可选字段可以省略。

```json
{
    "protocol_version": 10,
  "op": "remember",
  "params": {
    "text": "项目默认端口是 8080",
    "category": "project_facts",
    "doc_id": "default_port"
  }
}
```

**响应**总是当前协议版本的统一信封：

```json
{
    "protocol_version": 10,
  "ok": true,
  "result": {"kind": "remembered", "result": {"status": "created", "doc": {}}}
}
```

失败时没有 `result`，错误在 `error`：

```json
{
    "protocol_version": 10,
  "ok": false,
  "error": {"code": "invalid_input", "message": "输入无效: top_k 必须大于 0"}
}
```

- `protocol_version` 缺失或不是无符号整数 → `invalid_command`；与当前版本不相等 → `unsupported_protocol_version`。
  版本检查在反序列化业务命令 / 执行前完成；错误响应也总回报当前 `PROTOCOL_VERSION`。
- 坏 JSON、非对象请求、未知 `op`、缺少 / 类型不正确的参数 → `invalid_command`。请求对象与各参数结构目前会忽略未知字段
  （未启用 `deny_unknown_fields`）；字段拼写错误可能被静默忽略并退回默认值，宿主应核对字段名，不能把“请求成功”当作未知字段已被校验。
- 合法命令的业务失败（例如空正文、`top_k=0`、找不到检查点）保留核心错误语义，字段级冲突结果
  （`RememberResult.status = "needs_confirmation"`）或 `checkpoint_delete.deleted = false` 是成功的业务结果，不是错误。
  `RememberResult` 在 `existing_doc_id` / `similar_text` 冲突时还可带可选的 `structured_conflicts`
  （`kind = number|url|switch|attribute` 与 `before / after`）；空列表省略，是附加差异提示，不改变确认闸门或线版本。
- 编码器在成功信封只写 `result`（非 null），失败信封只写 `error`。`parse_envelope` 检查整数 `protocol_version`、布尔 `ok`、
  成功时 `result` 非 null 且 `error` 不得为非 null、失败时 `result` 不得为非 null 且 `error` 可解析；伪造的 `ok:true`、
  缺 `result` 或错误 `code` 无法解析返回 `invalid_response`。它**不**拒绝相反载荷的显式 `null`、额外顶层字段，也不校验
  `result.kind`；若需完整响应类型校验，调用方应在 `parse_envelope` 之后按已声明的结果类型检查业务字段。

## 命令一览

下表是 `op` 的完整 v10 集合（28 个）。参数与结果字段名均为 JSON 的 snake_case；`?` 表示可选。
Rust 对应的参数类型都在 `agfm_core_protocol` 根模块中，字段注释就是线格式说明。

| `op` | `params` | 成功 `result.kind` 与字段 |
|---|---|---|
| `status` | 无 | `status { stats, poisoned_reason }`：核心 `HubStats` 与当前分支统计 |
| `get_quota`（v3） | 无 | `quota { policy, usage }`：当前写侧 `QuotaPolicy` 与 `QuotaUsage` 快照 |
| `set_quota_policy`（v3） | `{ policy: QuotaPolicy }` | `quota_policy_set { policy, usage }`：替换后的策略与当前用量 |
| `get_workspace_usage`（v4） | 无 | `workspace_usage { usage }`：整个 workspace 的只读 `WorkspaceUsage { total_bytes, by_area }` |
| `stage` | `StageParams` | `staged { record }`：追加临时流水（同时进入上下文） |
| `archive` | `ArchiveParams`（可省略） | `archived { stats }`：幂等归档 |
| `remember` | `RememberParams` | `remembered { result }`：核心 `RememberResult`（含冲突闸门状态） |
| `recall` | `RecallParams` | `recalled { hits, passages? }`：默认返回 `SearchHit` 数组；`passages=true` 时 `hits=[]`、`passages` 为 `PassageHit` 数组 |
| `recall_evidence`（v8） | `RecallEvidenceParams` | `evidence_recalled { pack }`：`EvidencePack`，含预算、四项计数、权重回显与按选择顺序排列的 `items` |
| `audit_derived_memory`（v9） | 无 | `derived_memory_audited { audit }`：只读审计所有知识的 Episode 证据；`audit` 为 `DerivedMemoryAudit`。仅全权句柄 |
| `quarantine_invalid_derived_memory`（v9） | 无 | `derived_memory_quarantined { report }`：显式软归档仍 Active 的受影响知识；`report` 为 `DerivedQuarantineReport`。仅全权句柄 |
| `run_maintenance`（v10） | `RunMaintenanceParams { now, consolidation?, lifecycle?, quarantine_invalid_derived? }` | `maintenance_run { report }`：`MaintenanceReport { now, derived?, consolidation?, lifecycle? }`；每步显式启用，未启用为 null。仅全权句柄 |
| `erase_knowledge`（v10） | `{ doc_id }` | `knowledge_erased { report }`：`ErasureReport`，含删除 / 脱引用 / 整类清除计数与 `residual_files` / `verified_clean`。不可逆，仅全权句柄 |
| `claim_timeline`（v10） | `{ claim_key, namespace? }` | `claim_timeline { namespace, claim_key, entries }`：命名空间缺省 `default`；`entries` 按取代链旧到新返回全部版本。仅全权句柄 |
| `get_knowledge` | `{ doc_id }` | `knowledge { doc }`：不存在时 `doc: null` |
| `list_knowledge` | `{ category? }`（可省略） | `knowledge_list { docs }`：`KnowledgeDoc` 数组 |
| `confirm_knowledge` | `{ doc_id }` | `knowledge_confirmed { doc }` |
| `create_namespace` | `{ name }` | `namespace_created { namespace }` |
| `record_episode` | `RecordEpisodeParams` | `episode_recorded { episode }` |
| `search_episodes` | `SearchEpisodesParams` | `episodes_searched { hits }`：`EpisodeHit` 数组 |
| `write_batch`（v2；v5 可删；v6 含概念图） | `{ writes: BatchWriteParams[] }` | `batch_written { report }`：`BatchReport { outcomes }`，与 `writes` 同序；outcome 可为知识 / Episode / 概念图的结果 |
| `context_add` | `{ text, source? }` | `context_added { added, info }` |
| `context_clear` | `{ snapshot?: bool }`（可省略） | `context_cleared { tokens_cleared, info }` |
| `checkpoint_create` | `{ name, message? }` | `checkpoint_created { checkpoint }` |
| `checkpoint_list` | 无 | `checkpoints_listed { checkpoints }`（按创建序号升序） |
| `checkpoint_restore` | `{ target, branch?, save_current? }` | `checkpoint_restored { report }`：`MemoryRestoreReport` |
| `checkpoint_branches` | 无 | `branches_listed { active_branch, branches }` |
| `checkpoint_delete` | `{ checkpoint_id }` | `checkpoint_deleted { checkpoint_id, deleted }` |

### 参数默认值与约束

- **`stage`**：`kind` 是核心 `CoarseType`（`action / screenshot / decision / error / reasoning / state / unknown`），
  `content` 必填；`source` 缺省空字符串；`risk` / `verify` / `metadata` 可覆盖核心默认值。
- **`archive`**：`params.category` 缺省按粗分类路由；省略整个 `params` 等价于空对象。
- **`remember`**：`text` 必填；`category` 缺省 `"general"`；其余默认保持核心语义（`provenance=model`、`verified=false`、
  `source=unknown`、未固定、无 TTL、`confirm=false`）。支持字段：`doc_id? / namespace? / source? / provenance? /
  verified? / confidence? / tags? / concepts? / evidence? / vector? / importance? / pinned? / ttl? /
  last_reinforced_at? / claim_key? / valid_from? / valid_until? / supersedes? / confirm?`。是否需确认由核心
  `RememberResult.status` 返回，协议不自动确认；显式 `supersedes` 是链尾替换确认，仍受核心链校验。时间逻辑值由宿主提供。
- **`recall`**：`query` 必填；`top_k?`、`category?`、`namespace?`、`mode?`（`hybrid` 默认 / `bm25` / `vector`）、
  `query_vector?`、`include_archived?`（默认 `false`）、`required_tags?`（默认空；AND，trim 后精确匹配，空标签
  `invalid_input`）、`passages?`（默认 `false`）、`passage_chars?`（默认 400）、`passage_overlap?`（默认 80）、
  `as_of?`（逻辑时间点；仅 v10 生效，按有效区间及已生效取代过滤）。v10 的知识写入 / 检索新增字段在 v9 请求中不存在，
  因此旧版本请求被版本闸门整体拒绝。
  `top_k=0` 是核心 `invalid_input`。`required_tags`、三个 passage 字段都是 v6 内新增的可选字段，旧请求省略
  等同原行为。`passages=true` 时只支持 `mode=bm25` 且无 `query_vector`，否则 `invalid_input`；`top_k` 限制窗口数，
  沿用其它过滤；成功返回 `recalled { hits: [], passages: PassageHit[] }`。`passages=false` 的旧响应没有 `passages` 字段。
- **`recall_evidence`（v8，只读）**：`query` 与非零 `token_budget` 必填；其余字段均可省略：
  `top_k?`（12）、`candidate_limit?`（每来源 32）、`namespace?`、`mode?`（hybrid）、`query_vector?`、`include_archived?`（false）、
  `required_tags?`（空）、`include_passages? / include_episodes? / include_graph?`（均 true）、`graph_max_hops?`（2，1..=8）、
  `passage_chars?`（400）、`passage_overlap?`（80）、`now?`、`recency_half_life?`（> 0）、`as_of?`（v10；Episode 不受影响）、`weights?`
  （`EvidenceWeights { relevance, importance, trust, confidence, recency }`，默认 `0.65 / 0.15 / 0.10 / 0.05 / 0.05`）。
  传入参数后值覆盖默认；受令牌限制时只能得到可读命名空间候选，显式指定范围外命名空间返回 `permission_denied`。
  评分公式、候选归一化、阈值理由、贪心 / 同文档去重与估算预算边界详见[使用手册的检索与证据回忆](USAGE.md#73-recall_evidence预算内的跨层证据包)。
- **`audit_derived_memory`（v9）**：无参数，只读扫描全部知识（含归档）的 `Evidence{kind:"episode"}`，区分
  `retracted / superseded / missing`；`superseded` 带 `superseded_by`。结果 `audit` 含 `scanned_documents /
  episode_references_checked / active_references / affected`；每个 affected 为 `{doc_id,namespace,category,status,evidence}`。
  不写盘、不修改状态。仅全权 `EngineMemory` 接受；`ScopedEngineMemory` 返回 `permission_denied`。
- **`quarantine_invalid_derived_memory`（v9）**：无参数。重新审计后只把仍 Active 的受影响知识软归档，保留正文、全部证据、
  verified / confidence / 来源 / 重要性，只 `revision + 1` 并追加 `derived_evidence_invalidated`。
  结果 `report { audit, quarantined, already_archived }`，`audit` 为动作前快照，`quarantined` 仅列本次实际修改项。
  重复调用幂等、可重试；不是跨文档事务。仅全权句柄，令牌作用域一律 `permission_denied`。详见[派生证据审计](USAGE.md#14-从-episode-到知识派生证据审计0100)。
- **`run_maintenance`（v10）**：`now` 必填。`consolidation?` 为完整 `ConsolidationPolicy`（`min_importance / category / namespace /
  episode_kinds / from_occurred_at / to_occurred_at / max_items` 均按核心 JSON 形状）；`lifecycle?` 为
  `{stale_after, archive_at_or_below, archive_expired}`；`quarantine_invalid_derived?` 默认 false。省略的步骤不执行。
  固定顺序隔离失效派生知识 → 显式 Episode 巩固 → 生命周期软归档；不读系统时钟 / 不调用模型 / 不启动后台线程。
  各步骤之间不是跨步骤事务，失败可重试；与核心 `MemoryHub::run_maintenance` 共享同一规则。
- **`erase_knowledge`（v10）**：`doc_id` 非空必填。删除活知识、脱去它其它知识中的证据引用并清空指向它的 `supersedes` 引用；
  含目标标识的快照 / 归档日志 / staging / 审计 / 上下文等整类清除，超集会在 `ErasureReport` 逐项报告。末尾扫描 workspace
  常规文件并用 `residual_files` 报告未处理的未知残留；只有为空时 `verified_clean=true`。这条命令**不可逆**，不能当软归档；
  workspace 外备份 / 导出 / 系统日志不受控制。仅全权句柄，作用域句柄返回 `permission_denied`。
- **`claim_timeline`（v10）**：`claim_key` 必填、`namespace?` 省略 `default`。返回该槽位全部版本（含归档、已取代），
  按取代链旧到新，每条含 `doc_id / text / category / valid_from / valid_until / supersedes / superseded_by / status / verified`。
  不按逻辑时钟隐藏版本、不读全部历史审计。槽位不存在返回空数组；仅全权句柄。
- **`record_episode`**：`occurred_at` 与 `summary` 必填；`kind` 缺省 `"event"`，`importance` 缺省 `3`；
  `episode_id? / namespace? / participants? / participant_roles?`（元素形如 `{"participant":"user","role":"actor"}`）`/
  caused_by? / location? / tags? / source? / details?`。逻辑时钟由宿主定义单位；不自动摘要 / 巩固。
- **`search_episodes`**：`query` 可省略（空串为按发生时间倒序浏览）；`top_k? / namespace? / participants? /
  participant_roles? / location? / kind? / from_occurred_at? / to_occurred_at? / min_importance? /
  include_withdrawn? / required_tags?`（默认空）。过滤条件全部 AND；`required_tags` 每个标签都必须出现在事件 tags 中
  （trim 后精确匹配，空标签 `invalid_input`）。检索是词面 BM25，不是语义检索；`required_tags` 是 v6 内新增的
  可选字段，旧请求省略等同空。
- **`write_batch`**（v2 新增，v5 扩展删除，v6 扩展概念图）：`params.writes` 必填，按顺序执行（可为空数组，成功返回空 `outcomes` 且不落盘）。
  每一项是内部标签 `op` 的对象：`{"op":"remember","params":{...}}`（参数同 `remember`）、
  `{"op":"record_episode","params":{...}}`（参数同 `record_episode`），以及 v5 新增的
  `{"op":"remove_knowledge","params":{"doc_id":"..."}}`、`{"op":"remove_episode","params":{"episode_id":"..."}}`，
  以及 v6 新增的概念图操作：
  - `{"op":"upsert_concept","params":{"concept_id":"...","name":"...","namespace?":"default","aliases?":[],"description?":"..."}}`；
  - `{"op":"relate","params":{"from":"...","to":"...","kind":"...","weight?":1.0,"note?":"..."}}`（`from` / `to` 为概念 ID）；
  - `{"op":"remove_concept","params":{"concept_id":"..."}}`（级联删除关系）；
  - `{"op":"unrelate","params":{"relation_id":"..."}}`。
  整批调用核心 `MemoryHub::write_batch`：每项仍走冲突闸门、命名空间、因果校验与配额；受当前配额策略的 `max_batch_operations`
  限制（删除与图操作也计数）。图操作用核心单条图语义；同批后面的 `relate` 可见前面新增的概念，删除概念级联其关系。
  任何一项失败（包括 `quota_exceeded` / `invalid_input` / 关系端点不存在）整批回滚并返回普通错误信封；
  全部成功才返回 `batch_written.report.outcomes`，元素 `kind` 为 `remembered`（含 `result`）、`episode_recorded`
  （含 `episode`）、`knowledge_removed`（含 `doc_id` 与 `removed`）、`episode_removed`（含 `episode_id` 与 `removed`）、
  `concept_upserted`（含 `concept`）、`relation_related`（含 `relation`）、`concept_removed`（含 `concept_id` 与 `removed`）
  或 `relation_unrelated`（含 `relation_id` 与 `removed`）。删除不存在的知识 / Episode / 概念 / 关系是成功的
  `removed:false`；`removed:true` 表示确实删除了已加载目标。它只覆盖知识、Episode 与概念关系图的写入 / 硬删除
（`.agfm-batch-tx` 有限批事务，备份三个目录），不是全 workspace 事务。令牌作用域句柄也开放图批次，
并逐项按上述规则检查权限。
- **`get_quota` / `set_quota_policy`**（v3 新增）：`policy` 字段为 `max_knowledge_docs_per_namespace` /
  `max_episodes_per_namespace` / `max_record_bytes` / `max_total_record_bytes` / `max_batch_operations`；缺省或 `null`
  表示不限制，`0` 是非法配置（`config` 错误）。`set_quota_policy` **整体替换**当前策略，不是局部补丁；先校验新策略，
  校验失败时当前策略不变；成功后立即作用于后续写与批长度检查，不重写已有记录、不会回写/删除历史数据。
  默认该策略只保存在当前 `EngineMemory` 句柄内（不写 `meta.json`），重新打开后以 `open_with_config` 的
  `Config.quotas` 为准。若宿主用 Rust API 打开时启用 `Config.persist_quota_policy = true`，则 `set_quota_policy`
  先原子写入 `<workspace>/quota_policy.json`，下次同样启用时加载该文件并优先于 `Config.quotas`；
  JSON 请求本身没有持久化开关，默认关闭，未启用时忽略该文件。
  `usage` 是当前快照：`knowledge_docs_by_namespace` / `episodes_by_namespace` 给各命名空间的已加载记录数，
  `knowledge_bytes` / `episode_bytes` 给两个 Store 的规范持久化 JSON（pretty + 换行）字节数，`total_record_bytes` 为二者合计
  （也是 `max_total_record_bytes` 的账本口径）。它不统计其他 Store、检查点副本、事务备份或整个 workspace 的磁盘占用。
  没有配置配额时也可以读取策略与用量。
- **`get_workspace_usage`**（v4 新增，无参数）：返回 `{ kind: "workspace_usage", usage: { total_bytes, by_area } }`；
  `by_area` 固定 13 个键（`knowledge` / `episodes` / `graph` / `staging` / `archival` / `snapshots` /
  `checkpoints` / `workflow` / `access` / `context` / `metadata` / `transactions` / `other`），总是给出（包括 0）。
  它实际递归扫描 workspace 常规文件，计入检查点副本、事务残留、日志和 `other`；符号链接等不跟随 / 不计入，
  数值是逻辑文件长度而非分配块占用，`total_bytes` 等于 `by_area` 之和。这是只读观测，不是全局磁盘配额，
  不会拒绝写入；与 v3 `get_quota` 的 `QuotaUsage`（只统计知识 + Episode 的规范 JSON 字节）是不同口径。
- **`context_add`**：`text` 必填；`source` 缺省空字符串；空文本是成功的 `added:false`。
- **`context_clear`**：`snapshot` 用于强制创建 / 不创建清空前快照；省略时遵循核心配置（默认创建）。
- **`checkpoint_create`**：`name` 必填；`message?`。名称可重复，按名称查找取最新序号。
- **`checkpoint_restore`**：`target` 必填（精确检查点 ID，或精确名称取最新）；`branch?` 指定一个**尚不存在**的新分支
  作为独立时间线起点；`save_current?` 默认 `true`，会在恢复前保存 `before-restore-<目标名>` 保护检查点。
  省略 `branch` 时回到目标所属分支并把分支头设回目标。检查点包含全部业务层，**不包含** `access/` 保护域、`meta.json` 与锁。
- **`checkpoint_delete`**：`checkpoint_id` 必填精确 ID；仍是分支头或被其它检查点父链引用时返回 `invalid_input`，
  不存在则成功返回 `deleted:false`。所有 `checkpoint_*` 都是宿主命令，没有令牌版本。

## 稳定错误码

`error.code` 是稳定字符串（Rust 中为 `ErrorCode` 枚举；`message` 只供日志 / 人读，不保证稳定）：

| `code` | 含义 |
|---|---|
| `invalid_command` | 请求结构不合法：坏 JSON、非法信封、缺 `protocol_version`、未知 `op`、缺少 / 类型错误的参数 |
| `unsupported_protocol_version` | 请求或响应信封的版本不是当前 `PROTOCOL_VERSION` |
| `serialization` | 响应或命令规范编码无法序列化 |
| `invalid_response` | 响应信封结构不合法（`parse_envelope` 专用） |
| `io` | 核心底层 I/O 失败 |
| `json` | 核心 JSON 错误 |
| `config` | 核心配置不合法 |
| `invalid_input` | 核心语义校验失败（空正文、非法权重、删除受保护检查点等） |
| `quota_exceeded` | 0.8.0 的核心写侧配额超限（v2 新增；知识 / Episode 每命名空间计数、单条 / 合计持久化状态字节或批量长度）；整批写时仍整批回滚 |
| `locked` | workspace 已被另一个 `EngineMemory` / `MemoryHub` 实例独占锁定 |
| `not_found` | 找不到目标对象、检查点或分支目标 |
| `permission_denied` | 核心权限不足；全权 `EngineMemory` 通常不返回，`ScopedEngineMemory` 与核心令牌会话会返回（含越权 / 未授权命名空间、过期或撤销令牌与管理命令） |
| `corrupt` | 磁盘数据损坏，或检查点完整性校验失败 |
| `unsupported_format` | workspace 的磁盘格式版本高于当前支持 |

格式或语义错误会返回可解析的错误信封，`execute_json` 不依赖 panic 控制失败流程。该入口没有 `catch_unwind`，
不把“任意内部 bug 或 panic 都不发生”作为保证（FFI 边界另行捕获 panic 兜底）。成功信封的 `result` 也可能表示“没有写入”
（`remembered.result.status = "needs_confirmation"` / `"unchanged"`），宿主必须检查业务状态，不能只看 `ok`。

## 可选 C ABI 预览 `agfm-core-ffi`

[`protocol/ffi`](https://github.com/kuugakw/agfm-core/tree/main/protocol/ffi) 是独立、`publish = false` 的 `agfm-core-ffi` 0.1.0 crate，
把同一套 JSON 请求 / 响应薄封为 C ABI（`rlib` / `cdylib` / `staticlib`）。它不新增命令、线字段或存储，
0.11.2 的协议版本仍是 v10（0.11.0 引入，0.10.0 为 v9）；C ABI 版本与协议版本分开。

六个导出函数：

- `agfm_protocol_version()`：0.11.2 返回协议版本 `10`。
- `agfm_engine_open(path, out_error)` / `agfm_scoped_engine_open(path, token, out_error)`：打开全权或
  令牌作用域句柄；失败返回 NULL 并用 `out_error` 给出分配的 UTF-8 错误（可传 NULL）。
- `agfm_engine_execute_json(engine, request, out_len)`：提交一个 JSON 请求，返回分配的 NUL 结尾 JSON；
  成功与协议失败都返回字符串，`out_len` 为不含 NUL 的字节数。FFI 误用（空句柄、`request == NULL` 或非法 UTF-8）返回
  简单 `{"ok":false,"error":"..."}`，不是协议信封。非 NULL 的空字符串会进入协议解析，返回带 `protocol_version` 的
  `invalid_command` 错误信封。
- `agfm_engine_free(engine)` / `agfm_string_free(text)`：释放；NULL 无操作。

错误字符串、响应字符串均由调用方释放一次；同一句柄不可并发使用。它不是新沙箱、不是独立进程隔离，也没有
ABI 版本协商 / 异步泵；升级 ABI 需重新对接。头文件与 C 示例在
[`protocol/ffi/include/agfm_core_ffi.h`](https://github.com/kuugakw/agfm-core/blob/main/protocol/ffi/include/agfm_core_ffi.h) 与
[`protocol/ffi/README.md`](https://github.com/kuugakw/agfm-core/blob/main/protocol/ffi/README.md)。

## 版本与兼容约定

- 当前 `PROTOCOL_VERSION = 10`。会改变线格式或命令语义的修改必须提升协议版本；旧版本请求 / 响应继续被拒绝，
  不会悄悄按新语义执行。v2 相对 v1 新增 `write_batch` 与 `quota_exceeded`（18 → 19 个命令）；
  v3 相对 v2 新增 `get_quota` 与 `set_quota_policy`（19 → 21 个命令）；v4 相对 v3 新增 `get_workspace_usage`
  （21 → 22 个命令）；v5 相对 v4 为 `write_batch` 增加 `remove_knowledge` / `remove_episode` 操作与对应 outcome；
  v6 相对 v5 为 `write_batch` 增加 `upsert_concept` / `relate` / `remove_concept` / `unrelate` 操作与对应 outcome，
  并为 `recall` / `search_episodes` 增加 `required_tags`、为 `recall` 增加可选 passage 参数与响应字段（命令数仍 22）；
  v7 不新增字段 / 命令，正式纳入 0.8.1 的确认字段权限收紧、隐藏命名空间错误脱敏与作用域错误映射（命令数仍 22）；
  v8 相对 v7 新增只读 `recall_evidence` 与 `evidence_recalled` 响应（22 → 23 个命令），保留 v7 的所有请求字段与结果语义。
  v9 相对 v8 新增宿主管理 `audit_derived_memory` / `quarantine_invalid_derived_memory` 与对应结果（23 → 25 个命令），
  保留 v8 的所有请求字段与结果语义。v10 为知识写入与检索新增主张时间字段 / `as_of`，并新增 `run_maintenance` /
  `erase_knowledge` / `claim_timeline` 与对应结果（25 → 28 个命令）；v1–v9 请求 / 响应现在因版本不匹配被拒绝，
  不提供多版本协商。响应的 `protocol_version` 和 `op` / `kind` / `params` / 结果字段名一起构成契约。
- 协议 crate 的包版本（当前 `0.11.2`，与核心同版本；`publish = false`）与 `protocol_version` 是两套独立版本：前者是代码发布节奏，后者是跨语言 ABI。
- 向现有命令集合新增命令、字段或枚举值都是线协议变更，需提升 `PROTOCOL_VERSION` 并同步更新本文件与测试；
  在发布前可调整实现细节，但不得悄悄改变已记录的字段 / 错误码含义。
- `encode_command` 是规范请求编码器（总会加入 `protocol_version`）；`parse_envelope` 只返回成功信封的 `result`，
  且拒绝版本不匹配或形状伪造的响应。二者都不取代调用方对原始响应的版本检查。

## v10 不覆盖（继续用原生 API）

概念图联想 / 其它管理（批量 upsert / relate / remove / unrelate 已通过 `write_batch` 暴露）、生命周期只读预览 /
显式知识元数据更新 / 单独软归档 / 普通 remove、Episode 撤回 / 更正 / 显式巩固、决策审查、行为三态、
普通快照 CRUD、能力令牌签发 / 撤销 / 审计、命名空间查询、doctor、完整维护策略独立 CLI 门禁等不在这 28 个命令内。这些能力继续使用
`agfm-core` 的 Rust API 或 `agfm` CLI；`QuotaPolicy` 可通过 v10 的 `get_quota` / `set_quota_policy` 读取 / 运行时替换
（默认仅当前句柄、不持久化；`EngineMemory::open_with_config` 可启用 `Config.persist_quota_policy` 写入
`quota_policy.json`；默认重开以 `Config.quotas` 为准；超限返回 `quota_exceeded`）。需要新的线协议能力时按上面的版本规则扩展，
而不是向现有命令塞未声明字段。
