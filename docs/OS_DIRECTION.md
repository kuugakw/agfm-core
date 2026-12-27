# AGFM Core 的 OS 方向：从插件线与游戏线反哺

> 面向维护者。用户文档见 [README](../README.md)，设计说明见 [DESIGN](DESIGN.md)。
>
> 本文回答两个问题：**另外两条线（DSH 插件、游戏）已经验证过什么，值得搬进通用的 agfm-core？**
> 以及 **“OS 方向”具体指什么、按什么顺序落地？** 0.2.0 落地的第一块是保护域：命名空间、能力令牌与访问审计；
> 0.3（`main` 上未发布）落地第二块：生命周期与回收；0.4（同样未发布）落地第三块：通用事件记忆 Episode 与显式巩固；
> 0.5（同样未发布）落地第四块：概念关系图与有界多跳联想。后续顺序见 §6。
>
> **本质上仍是通用记忆内核。** “OS 方向”是当前的**选题与排序方式**：按操作系统那层被长期验证的职责（隔离、回收、持久化、恢复、审计、稳定接口）来确定先做什么、把广度铺开；
> 它不是新的领域定位，也不表示只为某类“OS 宿主”服务。正因为 OS 的覆盖面足够宽，**OS 需要的，插件、游戏、Agent、本地服务同样需要**。
> 所以路线图上的每一项都必须用宿主无关的 API / 数据表达（例如逻辑时钟 `now: i64` 而不是“游戏回合数”），并默认对三条线通用。

## 1. 三条线怎么分工

| 项目 | 宿主形态 | 它验证了什么 | 对 core 的意义 |
|---|---|---|---|
| [`dsh-ai-for-memory`](https://github.com/kuugakw/dsh-ai-for-memory)（插件，0.9.0） | DSH 的项目级记忆插件：工具、面板、会话、自动注入 | 在**真实长期使用**中什么会坏：模型自述被当事实、跨对话串记忆、上下文清掉就丢、注入率与噪声、生命周期 | 产品与治理经验；通用机制要剥离 DSH 的会话 / 工具 / 面板形态 |
| [`ai-game-for-memory`](https://github.com/kuugakw/ai-game-for-memory)（游戏，0.8.x） | 单机游戏 / 游戏服务器的角色记忆与存档 | 在**有状态、多角色、长回合**的域里，记忆引擎需要哪些一等数据结构：Episode、关系图、检查点分支、生命周期、有界状态、恢复栅栏 | 通用引擎的结构经验：这些结构对任何长期运行的应用同样需要，游戏线只是先踩了坑。只有具体的 NPC 人设、阵营、地点模型与回合接入属于游戏领域层，不进内核 |
| **`agfm-core`**（本仓库，OS 方向） | 任意本地 / 离线应用的**记忆内核**：可嵌入的 Rust 库 + `agfm` CLI | 通用、可隔离、可回收、可恢复、可审计 | **宿主无关**：不假设 DSH，也不假设游戏循环 |

两条 Rust 线共用一套同源引擎模块。游戏线对这些通用模块做的加固回灌 core 的清单与约定见
[`SHARED_CORE.md`](SHARED_CORE.md)（0.2.1 为第一批）。

**“OS 方向”不是把 agfm-core 做成操作系统内核**。它不调度 CPU、不启动进程、不做系统调用陷阱。它对应操作系统里**内存管理**那一层被长期验证的职责，翻译到 AI 应用的记忆上：

| OS 概念 | agfm-core 的对应物 | 状态 |
|---|---|---|
| 地址空间（隔离） | 命名空间：同一个 workspace 里互不越权的知识分区 | **0.2.0 已落地** |
| 能力（capability）/ 保护域 | 宿主签发、可撤销、可过期的能力令牌；默认拒绝的受限会话 | **0.2.0 已落地** |
| 审计日志 | `access/audit.log`：签发、撤销、拒绝访问 | **0.2.0 已落地** |
| 页回收 / 生命周期 | 重要度、强化、衰减、TTL、软归档（不删除） | 0.3 已落地（`main`，未发布） |
| 进程记账 / 事件日志 | 通用 Episode：参与者、因果前置、更正与撤回、证据链巩固 | 0.4 已落地（`main`，未发布） |
| 对象命名空间 / 符号链接 | 概念关系图：有类型 / 权重关系、知识概念引用与有界多跳联想 | 0.5 已落地（`main`，未发布） |
| 休眠 / 检查点 / fork | 全量记忆检查点、恢复、时间线分支 | 路线图 0.6 |
| 系统调用 ABI | 引擎无关的**版本化 JSON 命令协议**（独立包，不进核心依赖） | 路线图 0.7 |
| 资源配额与内核 panic | 每命名空间配额、批事务、回滚失败后的 poisoned 状态 | 路线图 0.8 |

## 2. 反哺原则

1. **只搬机制与宿主无关的保障，不搬某个宿主的领域模型 / 接入形态。** 插件依赖 DSH 的会话日志、工具 schema、面板；游戏依赖具体 NPC 人设、阵营、地点、游戏内时钟值。这些宿主侧形态不进 core。
   判定标准是“机制是否依赖某个宿主的领域”，**不是“它最早在哪条线出现”**——先出现在游戏线的机制同样可以是通用能力。
2. **在一条线上被真实使用验证过的坑，优先于新发明。** 例如“模型自述默认未确认”“不能因为未授权就回答没有”“旧二进制不认识新字段时要拒绝写而不是静默丢字段”。
3. **OS 方向要求先补“保护与回收”，再谈“更多检索能力”。** 一个可被多个宿主进程共享的记忆层，先要回答“谁能读写什么、写坏了怎么办、旧记忆怎么退场”，而不是再加一个排序通道。
4. **不伪装成比自己更强的东西。** 能力令牌不是用户身份认证；生命周期不是后台 GC；决策审查不是安全边界。每条能力都要写清楚保证与不保证。

## 3. 本轮（0.2.0）从插件线吸收了什么

插件最成熟、也最贴近 OS 的部分是**对话隔离与授权**（README「对话隔离：默认不串门，需要时可以跨对话」）：

| 插件的真实经验 | 在 core 的通用化 | 0.2.0 落点 |
|---|---|---|
| 新对话默认不开放给别的对话读取；跨对话读取要明确授权 | 一个 workspace 默认只有一个 `default` 命名空间；跨命名空间访问必须显式授予 | `create_namespace` + 默认拒绝的 `GrantRequest` |
| 授权是单向了：A 开放给 B 只让 B 读 A，B 不需要反向开放 | 能力令牌只描述“持有者能做什么”，不自动互惠，也不从写入权推导到别的命名空间 | `AccessRight::{Read, Write, Confirm}` × `namespaces` 的显式集合 |
| 共享层是显式的公共记忆 | `default` 或任何一个被显式命名的命名空间都可以充当共享层；没有魔法名字 | 命名空间是普通一级对象 |
| 未授权的对话要在结果里提示数量，不能把“不可见”误判成“没有” | 受限检索返回 `SearchOutcome { hits, hidden }`：`hidden` 只给数量、不泄露正文 | `MemorySession::search` → `SearchOutcome` |
| 模型自述不是事实；只有独立的人类 / 宿主确认入口才升级为事实 | `confirm` 是**独立权利**，不随 `write` 下发；令牌由宿主签发，模型无法自报可信 | `AccessRight::Confirm`；`GrantRequest` 只由宿主调用 |
| 最近使用权重属于文档所在的对话，A 用 B 的文档不会给 B 的 doc 记账 | （同型不变量）使用反馈必须按文档所在命名空间记账，不跨令牌串门 | 0.3 已落地：`MemorySession::reinforce` 需要文档所在命名空间的 `write`，反馈记在文档自身 |
| 默认本地、JSON 是底座、可审查 | 令牌元数据、命名空间注册表都是人类可读 JSON；secret 只存 SHA-256 摘要 | `access/namespaces.json`、`access/capabilities.json`、`access/audit.log` |

**没有照搬的插件能力**：DSH 工具与 schema、面板、自动注入与续接包、用户画像、技能库、会话日志修复、SQLite 镜像、RAG / 本地模型、MCP / HTTP、Git / NAS 同步。这些仍然留在插件线。

## 4. 本轮从游戏线吸收了什么

游戏线把通用引擎推到了 0.8.x，很多结构经验是通用问题的答案。具体角色 / 世界 / 信念的**领域数据**留在宿主侧；它们背后的**机制**（生命周期、Episode、关系、检查点、有界状态、恢复栅栏）是通用的，要搬：

| 游戏线的经验 | 为什么对通用 core 也成立 | 0.2.0 如何落点 |
|---|---|---|
| `scope / holder / perspective` 只是宿主声明的标签，**不是身份、权限或安全边界**（游戏线 LIMITATIONS 第 7 条与“后续可做”把“真正的身份认证 / ACL 与所有权”列为未完成） | 通用内核若只靠“调用方说自己是谁”的标签，跨进程共享时没有保护 | 把“声明标签”升级为**真正被检查的能力**：命名空间 + 令牌 + `PermissionDenied`；仍然诚实声明“令牌是宿主签发的句柄，不是用户身份认证” |
| 可见性 fail-closed；不可见内容不能进入召回或证据 | 权限失败不能返回“空结果”让调用方误判 | 越权 `get / confirm / update / remove` 返回 `PermissionDenied`；检索只返回可读命中，数量到 `hidden` 为止 |
| 持久化格式有版本门槛：旧二进制遇到不认识的字段会静默丢弃，所以写入新字段要升 `SCHEMA_VERSION`，让旧二进制拒绝打开 | core 的 `KnowledgeDoc` 新增 `namespace` 后，0.1.0 二进制改写文档会把字段丢掉，等于把私有记忆降级成默认共享 | `SCHEMA_VERSION` 1 → **2**；打开 v1 workspace 时缺省归入 `default` 并原子升级 meta；0.1.0 会自动拒绝 v2 |
| 旧数据零迁移兼容：缺省字段用 `#[serde(default)]`，旧请求 / 旧文件照常读 | core 已经有一份 v1 数据 | 旧知识 JSON 无 `namespace` → `default`；已写回归测试 |
| 状态与审计不能只信内存；重启后不变量仍成立 | OS 的持久状态要经得起崩溃和重开 | 令牌、命名空间、审计全部落盘；重开仍校验；`doctor` 新增 `access` 层检查并 fail-closed |
| 资源有上限，失败要有隔离（32 MiB / pending 1024 / poisoned 状态） | 防止模型驱动的小写入打爆内存 / 半恢复状态被继续写 | **0.2.0 只吸收了“fail-closed 校验”的纪律**；配额、批事务、poisoned 状态在 0.8 路线图 |
| 引擎无关的版本化命令协议（独立包 `agfm-engine-bridge`） | 通用内核需要给非 Rust 宿主一个稳定的 ABI | 0.7 路线图：`agfm-core-protocol` 独立包，携带 `protocol_version`、稳定错误 `code` |

**没有进内核的是游戏领域接入，不是“因为来自游戏就不通用”**：具体角色卡、阵营声望、地点图数据、叙事摘要文本、回合提交与 `GameMemory` 存档包等是游戏宿主自己的领域层与整合方式；它们背后的通用机制（Episode、关系、检查点、生命周期、有界状态…）都在通用路线图上，其中生命周期已在 0.3 落地。

## 5. 0.2.0 实际新增的保护模型（一页说清）

- **命名空间**：名字 1–64 字节，小写字母 / 数字开头，可含 `_ - .`；`default` 总是存在。命名空间只增不删；`list_namespaces` 报告每个命名空间当前的知识条目数。
- **知识归属**：`KnowledgeDoc.namespace`、`RememberRequest::namespace(...)`、`SearchOptions::namespace(...)` 过滤、`SearchHit.namespace`。同一 `doc_id` 在整个 workspace 内唯一；冲突闸门只在同命名空间 + 同分类内生效。
- **能力令牌**：`MemoryHub::grant_capability(GrantRequest)` 用操作系统随机源生成；明文形如 `cap_<12hex>.<64hex>`，**只在签发返回值里出现一次**；`access/capabilities.json` 只保存 secret 的 SHA-256。可带 `expires_at`（RFC 3339），可 `revoke_capability(token_id)`。
- **受限会话**：`MemoryHub::session(&token) -> MemorySession<'_>`。`remember` 需 `write`，`search / get / list` 需 `read`，`confirm_knowledge` 需 `confirm`；`write` 与 `confirm` 蕴含 `read`。越权返回 `MemoryError::PermissionDenied`，磁盘不变。
- **审计**：`access/audit.log` 追加 JSONL：`namespace_created / capability_granted / capability_revoked / denied`；`MemoryHub::access_audit()` 返回全部事件。审计是旁路，失败不改变授权结果；**永不记录 secret 与知识正文**。
- **不清空保护配置**：`clear_all()` 仍然只清业务数据；命名空间与能力令牌保留，清空后旧令牌继续有效但读不到已删除的文档。
- **CLI**：`agfm namespace create|list`、`agfm capability grant|list|revoke|audit`；`--token`（或 `AGFM_TOKEN`）让 `remember / recall / knowledge` 以令牌身份运行，其它命令带令牌会被拒绝；`remember / recall / knowledge list` 新增 `--namespace`。
- **兼容**：schema 1 → 2；旧文档归 `default`；默认命名空间的自动 `doc_id` 派生方式不变。

**不保证**：令牌不能证明真实用户身份；宿主拿到 `MemoryHub`（而非 `MemorySession`）就是全权，必须自己守住；本版保护域只覆盖知识层，staging / 上下文 / 快照 / 决策 / 行为仍是宿主私有；没有加密、速率限制、每命名空间配额。

## 6. 路线图：接下来按 OS 职责落地

每一项都标了来源，避免“反哺”变成拍脑袋。

### 0.3 — 生命周期与回收（已落地于 `main`，未发布；来源：游戏线 `lifecycle`、插件的重要度 / TTL）

- `KnowledgeDoc` 增加 `importance: 1..=5`、`pinned`、`status: active|archived`、`reinforcement_count`、`last_reinforced_at` / `ttl` 一类显式字段；
- 宿主传入**逻辑时钟**（`now` 参数，不依赖墙钟以便测试）→ `sweep` 预览 / 应用：长期未强化衰减到阈值以下或 TTL 到期的条目**软归档**（保留全文，默认检索跳过）；
- `reinforce_knowledge` 可复活并强化；`pinned` 跳过自动归档；使用反馈按文档所在命名空间记账；
- 不跑后台线程、不自动删除；报告逐条可审计；I/O 失败重试幂等。
- 游戏线事实依据：`lifecycle.rs`、`apply_memory_lifecycle`、`reinforce_knowledge`；插件事实依据：重要度合成、TTL 按重要度缩放寿命、到期归档不删除。

**落地结果（0.3，`main` 上未发布）**：

- `KnowledgeDoc` 新增 `importance: 1..=5`、`pinned`、`status: active|archived`、`reinforcement_count`、`last_reinforced_at`、`ttl`（全部带缺省，旧文档直接可读）；
  `RememberRequest` / `KnowledgeUpdate` 可设置（`archive()` / `activate()` / `ttl()` / `clear_ttl()`），写前校验；
- `LifecyclePolicy { stale_after, archive_at_or_below, archive_expired }` + 逻辑时钟 `now: i64`：
  `sweep_lifecycle(now, &policy, apply)` 预览（`apply=false`，不改盘） / 应用（逐条原子写盘）：长期未强化衰减到阈值 → `decayed`；
  显式 `ttl` 到期（`now >= last_reinforced_at + ttl`）→ `ttl_expired`；只软归档（`status=archived`，保留正文 / 向量 / 原重要度 / 文件），不删除；
- `reinforce_knowledge(doc_id, now)`：重要度 +1（封顶 5）、次数 +1、锚点刷新（续 TTL）、已归档复活、拒绝时钟倒退；`pinned` 跳过自动归档；
- `MemorySession::reinforce` 需**文档所在命名空间**的 `write`，越权 `PermissionDenied` + 审计；报告 `LifecycleReport` / `LifecycleArchivedItem` 逐条带
  `doc_id / namespace / reason / effective_importance / decay_steps`；
- `SearchOptions::include_archived(bool)`（默认 false），`SearchHit` 带 `importance / pinned / status`；归档仍参与同命名空间 + 同分类冲突闸门；
- CLI：`agfm lifecycle <now> --stale-after N [--archive-at-or-below N] [--keep-expired] [--apply]`（默认预览）、
  `agfm knowledge reinforce <doc_id> --now N`、`recall --include-archived`、`remember --importance/--pinned/--ttl/--last-reinforced-at`；
- 磁盘 schema 升为 **3**；设计细节见 [`DESIGN.md`](DESIGN.md) §3.11、用户文档见 README §10。

**没有照搬的插件细节**：重要度自动合成（verified / provenance / evidence / churn / age 加权打分）、按重要度自动缩放 TTL、按模型来源 / 确认状态筛选 TTL 资格、
自动调度与面板——core 只提供显式字段 + 策略 + 逐条报告，合成与调度由宿主决定（也可以用显式 `importance(n)`、`ttl(n)` 自己表达）。

### 0.4 — 通用事件记忆（已落地于 `main`，未发布；来源：游戏线 Episode / `caused_by` / `participant_roles`）

- 通用 `Episode`：时间、作用域、参与者（可带角色）、重要性、直接因果、来源；撤回与更正保留历史；
- 显式 `consolidate`：把 Episode 摘要为知识，证据幂等、冲突不自动确认、不调用 LLM；
- 这层补的是 staging / archival 只有过程、knowledge 只有结论之间的空白。

**落地结果（0.4，`main` 上未发布）**：

- `Episode`（`src/episode.rs`）：`episode_id / namespace / occurred_at: i64 / recorded_at（RFC 3339）/ summary / kind /
  participants / participant_roles（EpisodeRole::{Actor, Patient, Target, Beneficiary, Witness}）/ caused_by / location /
  importance / tags / source / details`；`namespace` 就是 core 的命名空间（复用 0.2 保护域），时间改为宿主定义的逻辑时钟 `occurred_at`，
  不是 `game_time`；只追加，已存在 ID 不覆盖，事件原子写 `episodes/`；
- 撤回 / 更正保留历史：`EpisodeStatus::{Active, Retracted, Superseded}` + `status_reason / status_changed_at / superseded_by / supersedes / revision`；
  `retract_episode(id, reason, at)` / `correct_episode(id, replacement, reason, at)`，旧原文不覆盖、更正强制同命名空间、同参数重试幂等（含中断窗口）；
- 检索：`EpisodeSearchOptions`（namespace / participants / roles / location / kind / 发生时间闭区间 / min_importance / top_k）+
  词面 BM25；空查询为按发生时间倒序的浏览；默认只返回 Active，`include_withdrawn(true)` 可查旧事件；`EpisodeHit { episode, score, snippet }`；
- 保护域扩展到 Episode：`MemorySession::record_episode / get_episode / list_episodes / search_episodes / retract_episode / correct_episode / remove_episode`，
  按事件自身 namespace 检查 read / write；受限检索返回 `EpisodeSearchOutcome { hits, hidden }`；越权 PermissionDenied + denied 审计；
- 显式巩固（`src/consolidation.rs`）：`ConsolidationPolicy { min_importance, category, namespace, episode_kinds,
  from_occurred_at, to_occurred_at, max_items }` + `MemoryHub::consolidate_episodes` / `remember_from_episode`；
  Active Episode 的摘要原样成为知识正文，namespace 沿用事件，`source = "episode:<id>"`，证据 `kind=episode + reference=id` 幂等；
  相似冲突只报告 `needs_confirmation`，不自动确认；`ConsolidationReport` 逐条可审计；不调用 LLM；
- `episodes/` 纳入 `clear_all` 事务、`HubStats` 的 `episodes / episodes_by_namespace`、`doctor` 的 `episodes` 层（ID↔文件名、重复、越界 importance、非法 namespace）；
  磁盘 schema 升为 **4**；
- CLI：`agfm episode record|get|list|search|retract|correct|remove|consolidate`；带 `--token` 的读写走受限会话，`episode consolidate` 是宿主命令；
- 本次**没有做**：Episode 的知识式生命周期清扫（pinned / TTL / archived）、跨 Episode 因果闭包 / 图查询、自动巩固或 LLM 摘要、
  撤回 / 更正对已巩固知识的自动级联。设计见 [`DESIGN.md`](DESIGN.md) §3.12，用户文档见 README §11。

### 0.5 — 概念关系图（已落地于 `main`，未发布；来源：游戏线 `graph` 与插件关系图）

- 概念节点 + 有类型 / 权重关系 + 知识引用；有界多跳联想（带路径解释）；
- 按命名空间可见性与生命周期状态过滤最终知识；不自动抽实体 / 不 LLM 发现。

**落地结果（0.5，`main` 上未发布）**：

- `src/graph.rs`：`Concept { concept_id, namespace, name, aliases, description, created_at, updated_at }`、
  `ConceptRequest`（`.namespace / alias(es) / description`）；概念 ID 全 workspace 唯一、不能跨命名空间移动；
  `Relation { relation_id, namespace, from, to, kind, weight, note, created_at, updated_at }` + `RelationRequest`；
  有类型 / 权重 / 有向边，两端必须同命名空间、非自环、权重 `(0,1]`；同一 `(from, kind, to)` 更新、kind / 方向不同是另一条边；
  `relation_id = rel_<sha256(namespace\nfrom\nkind\nto)[..24]>`；删除概念级联删除关系；
- `graph/graph.json` 单文件原子写；`open` 对格式 / 版本 / 概念键 / 规范 relation_id / 端点 / 同命名空间校验 fail-closed（`Corrupt`）；
  `doctor` 的 `graph` 层；`clear_all` 纳入 `graph/`；`HubStats` 新增 `concepts / relations / concepts_by_namespace`；schema 升为 **5**；
- 知识引用概念：`KnowledgeDoc.concepts: Vec<String>`、`RememberRequest::{concept, concepts}`、`KnowledgeUpdate::{concepts, clear_concepts}`；
  确认覆盖按完整写入语义重置 concepts；未知 / 跨命名空间引用不参与联想；
- 有界多跳联想：`AssociationOptions { max_hops 默认 2（1..=8）, top_k 默认 10, hop_decay 默认 0.5, min_score 默认 0.05,
  relation_kinds, seeds, namespace, include_archived }` → `GraphAssociation` / `AssociationResult`（`ConceptHit { concept, score, hops, path }`、
  `AssociatedKnowledge { doc, score, matched_concepts }`）。文本种子按概念名 / ID / 别名 / 描述做词面匹配（1.0 / 0.9 / 0.75），显式种子 1.0；
  边双向遍历、分数 = 种子分 × Π(边权 × hop_decay)、低于 `min_score` 剪枝、最多 `max_hops` 跳，同节点保留最高分路径；
  最终知识只匹配与文档**同命名空间**且已到达的概念，按 `options.namespace`、`include_archived`（默认只要 Active）过滤，取最高分、`top_k` 截断；
- 保护域扩展到图：`MemorySession::{upsert_concept, get_concept, list_concepts, remove_concept, relate, unrelate,
  get_relation, list_relations, associate}`；概念 / 关系按自身 namespace 检查 read / write；受限 `associate` 只在令牌可读命名空间内播种 / 遍历 / 返回知识，
  范围外显式种子与不存在同为 `NotFound`；不提供 hidden 计数；跨命名空间关系被拒绝；
- CLI：`agfm graph concept upsert|get|list|remove`、`graph relation add|get|list|remove`、`graph associate <query>`（全部选项），
  `remember --concept`、`knowledge update --concept / --clear-concepts`；`--token` 同样适用于 graph 命令；
- 本次**没有做**：自动抽实体 / LLM 发现关系、通用图查询 / 最短路径 / 传递闭包、关系生命周期与历史、把 Episode 自动建成图。设计见 [`DESIGN.md`](DESIGN.md) §3.13，用户文档见 README §12。

### 0.6 — 全量检查点与分支（来源：游戏线 `checkpoint`）

- 一次保存全部业务层的完整副本 + 清单；恢复自动保护旧状态；可从旧检查点开独立时间线分支；
- 先做全量，增量 / 去重 / 合并 / rebase 明确不做。

### 0.7 — 版本化命令协议（来源：游戏线 `EngineEnvelope` / bridge）

- 独立 opt-in 包（不进核心依赖），请求与响应都带 `protocol_version`；错误有稳定 `code`；
- 像系统调用 ABI 一样，协议稳定后才有外部宿主集成。

### 0.8 — 配额、批事务与 poisoned 隔离（来源：游戏线有界状态 / 批量写 / 恢复隔离，插件 runtime scope 回收）

- 每命名空间 / 文档数 / 状态体积的显式上限，超限 `InvalidInput` 且不写入；
- 批量写一次原子落盘、失败整批回滚；回滚失败后内核拒绝后续写入直到重开。

## 7. 来源与阅读清单

阅读基线（2026-12-26）：插件 `b5ef568`（0.9.0 已发布），游戏 `df075b2`（0.8.1 之后、含未发布改动的工作树提交）。

- 插件：`README.md`「对话隔离」「三个重要原则」；`docs/features.md`、`docs/knowledge.md`、`docs/context-clearing.md`、`docs/security-architecture.md`、`docs/residual-risks.md`、`CHANGELOG.md` 0.9.0。
- 游戏：`docs/LIMITATIONS.md`（第 7、13–20 条与后续方向）、`docs/DESIGN.md`、`src/lifecycle.rs`、`src/checkpoint.rs`、`src/graph.rs`、`src/episode.rs`、`src/game/`、`CHANGELOG.md`（0.8.x 的恢复 / 资源边界 / 协议条目）。
- 本仓库：`DESIGN.md` §3.10、`access.rs`、`tests/access_control.rs`、`tests/cli_access.rs`。
