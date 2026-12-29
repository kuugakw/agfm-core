# AGFM Core 设计说明（Rust）

> 面向维护者。用户文档见 [使用手册](USAGE.md)、[CLI 参考](CLI.md) 与 [协议参考](PROTOCOL.md)，文档总索引见 [docs/README](README.md)。
> 版本约定：**最新发布 0.10.0**；§3.11–3.14 的 0.3.0–0.6.0 已发布，§3.15 的协议 v1 随 0.7.0 发布、v6 随 0.8.0 发布；§3.16 的 0.8.0 内容、§3.17–3.18 的 0.8.1–0.8.2 边界、§3.19 的 0.9.0 预算证据回忆与 §3.20 的 0.10.0 派生证据隔离均已发布。
>
> 分支约定：`main` 是 Rust 实现，是唯一的开发主线；`prototype` 是冻结的 Python 原型，只作参考、不再更新。

## 1. 背景

`agfm-core` 从 `ai-game-for-memory` 的通用引擎派生，与其并行开发。这条线最初是一个用 Python 标准库写成的**分层记忆原型**：临时流水、分类归档、
状态快照、本地 BM25 + 哈希向量检索、正反合决策审查、行为三态、有上界的上下文窗口。
它的设计方向被同作者的 DSH 插件 `dsh-ai-for-memory` 验证并大幅推进：插件在真实使用中补上了
来源治理、冲突闸门、结构化决策审查、RRF 检索、原子写入、锁、体检等大量工程与产品经验。

原型长期未更新。本次任务把它重构为**可发布、可嵌入、可维护的 Rust 记忆引擎**。

### 从 Python 原型到 Rust：保留什么，改了什么

原型（纯 Python 标准库、约 500 行 README 的原型）验证了分层记忆的方向，之后长期未动。
DSH 插件在真实使用中把不少设计打磨成熟。这次重写只吸收**对所有本地 AI 应用都通用**的经验，不照搬插件形态：

| 原型 | Rust 版 | 来自哪里的经验 |
|---|---|---|
| 单文件复制运行的 Python 包 | 带类型、`Result` 错误、配置校验的 Rust crate + `agfm` CLI + 完整测试集 + CI | 工程化 |
| 状态直接用 `open(..., "w")` 写 | 所有 JSON 状态**原子写**（临时文件 + `sync_all` + rename） | 崩溃安全 |
| 无并发保护 | 每个 workspace 打开时获取**操作系统级独占文件锁** | 单写者是硬约束 |
| 错误打印一行然后吞掉 | 库返回 [`MemoryError`](../src/error.rs)，读取坏行时跳过但 `doctor()` 可查 | 诚实报错 |
| 知识只有 `text / category / vector` | 知识有 `source`、`provenance`、`verified`、`tags`、`evidence`、`revision`、`changes` | 插件：模型自述不是事实 |
| 相同 `doc_id` 直接覆盖、相似文本随便写 | 改写已有 `doc_id` 或与同分类已有条目高度相似 → 返回 `needs_confirmation`，`confirm` 才覆盖，并记录旧正文 | 插件：冲突 / 更新闸门 |
| BM25 与 128 维哈希向量做 min-max 分数线性混合 | BM25 与向量各自排名后做 **RRF 排名融合**；token 加 NFKC + 中文单字/双字；标签与分类可检索；结果带摘要片段 | 插件：RRF、分词与召回经验 |
| 正反合按**理由文本长度**决定批准 / 拒绝 | 长度占比降级为**仅审计**；改为**结构闸门**：不可逆一律拒绝、可逆必须给出恢复路径、缺信息返回 `needs_more_info` | 插件：长度阈值会被“多写点理由”绕过，已废弃 |
| 纯文本上下文 / 恢复时按行切 | 结构化上下文条目；快照保存结构化 `ContextState`；仍兼容读取原型的旧纯文本 | 状态精确恢复 |
| 原型 `rag_index/documents` 目录 | `knowledge/<脱敏ID>_<哈希>.json`；**JSON 文档是唯一事实来源**，内存索引由文档构建 / 增量更新 | 派生视图可丢 |

### 目标

- 面向**本地 / 离线 AI 应用与 Agent**：离线 Agent、本地桌面 AI、本地服务与嵌入式应用；
- 核心单 crate 库 + `agfm` CLI，另有独立的 opt-in 协议 crate（0.7.0 引入，0.8.0 为 v6）；纯文件 JSON / JSONL，零网络依赖，无数据库 / 无外部服务；
- 把原型已经验证的“分层”做扎实：崩溃安全、幂等、可恢复、可审计；
- 吸收插件**跨场景通用**的成熟经验，而不是复制插件架构；
- 有类型、有测试、有文档、可持续演进。

0.2.0 起增加 **OS 方向**：agfm-core 仍是宿主无关的通用记忆内核（插件线面向 DSH、游戏线面向游戏）。
**本质上依旧是通用的**——OS 是当前的选题与排序方向（因为覆盖面最广：隔离、回收、恢复、审计、稳定接口都是所有长期运行的宿主需要的），不是领域限定。
第一块落地的是**保护域**（命名空间 + 能力令牌 + 访问审计）；来源与后续路线图见
[`OS_DIRECTION.md`](OS_DIRECTION.md)。
0.2.1 起把游戏线对与 core 共用的通用模块（staging / context / knowledge / snapshot / behavior / doctor / util / lock）
做的加固回灌过来；共享模块清单、回灌约定与未跟进差异见 [`SHARED_CORE.md`](SHARED_CORE.md)。
0.3.0–0.6.0 已发布：0.3 **生命周期与回收**（`src/lifecycle.rs` + 知识字段 + `sweep_lifecycle` / `reinforce_knowledge`）、
0.4 **通用事件记忆**（`src/episode.rs`、`src/consolidation.rs`）、0.5 **概念关系图**（`src/graph.rs`、知识 `concepts` 引用）
与 0.6 **全量记忆检查点与时间线分支**（`src/checkpoint.rs`、`checkpoints/`），设计见 §3.11 / §3.12 / §3.13 / §3.14。
0.7.0 发布独立 workspace 成员 `agfm-core-protocol` 的 v1（`protocol/`）；0.8.0 已扩展至 v6 并随源码发布；见 §3.15。
0.8.0 增加写侧资源配额、知识 / Episode / 概念关系图的批量写 / 删事务与 poisoned 加固；不改变磁盘 schema，见 §3.16。

### 非目标（v0.1）

- 不做 DSH 插件、面板、会话隔离 / 授权、用户画像、技能库、MCP / HTTP 服务、NAS / Git 同步、
  SQLite 镜像 / SQL 查询、本地模型启动、会话日志修复、自动注入……
  这些都由 DSH 的宿主模型驱动；独立 crate 面对的是不同的宿主（应用循环、离线 Agent、本地服务）。
- 不做分布式存储、多写者并发、加密、生产级向量数据库；
- 不追求百万级文档性能。

## 2. 架构

```text
                          ┌──────────────── MemoryHub ────────────────┐
  stage_action/error/...  │ StagingLog（JSONL，按小时滚动，dedup_id）  │
        │                 │        │ process_archival（幂等路由）       │
        ▼                 │        ▼                                  │
  ┌──────────┐            │ ArchivalStore（分类 JSONL + START_MARKER）  │
  │ 上下文窗口 │◄───────────┤ ContextWindow（entries + token 估算）      │
  └──────────┘ 自动加入    │        │ create_snapshot / restore       │
                          │        ▼                                  │
  remember / search ──────► KnowledgeStore（docs JSON + 内存索引）    │
  review_decision ────────► DecisionStore（reviews/<id>.json）       │
  behavior_* ─────────────► BehaviorStore（behaviors/ + transitions） │
  snapshot_* ─────────────► SnapshotStore（全量 JSON + 可选上下文）   │
                          └───────────────────────────────────────────┘
```

`MemoryHub` 打开 workspace 时按固定顺序做：校验配置 → 创建目录 → 取独占文件锁 → 检查 / 写入
`meta.json`（`schema_version`，旧 schema 自动迁移到当前 v6）→ 在加载 Store 前恢复中断的 checkpoint restore、clear 与
batch 事务 → 初始化各 Store（含 EpisodeStore / GraphStore / MemoryCheckpointStore）与保护域 `AccessStore`。
0.3.0–0.6.0 依次加入知识生命周期字段、EpisodeStore / 巩固、GraphStore、MemoryCheckpointStore；
保护域 `access/` 不随检查点恢复。
组件之间不互相引用，编排只在 `MemoryHub` 层发生
（快照包含上下文、清上下文前打快照、归档消耗 staging 等）。
0.7.0 引入、0.8.0 扩展至 v6 的 `protocol/` 是独立 workspace 成员 `agfm-core-protocol`：安全 Rust 的 `EngineMemory` 句柄、
类型化 `EngineCommand` / `EngineReply` 与 JSON envelope，只调用 `MemoryHub` 公开 API；核心 crate 不反向依赖它，
它也不直接拥有 Store、不新增磁盘格式。设计见 §3.15 与 [协议参考](PROTOCOL.md)。
0.8.0 的 `quota.rs` 为知识 / Episode Store 提供写侧上限，`batch.rs` 用 `.agfm-batch-tx` 为
`MemoryHub::write_batch` 提供知识 / Episode / 概念图三个 Store 的批前备份、提交 / 回滚与中断恢复；poisoned 保护仍只在 `MemoryHub` 层。

源码模块：

| 文件 | 职责 |
|---|---|
| `src/hub.rs` | `MemoryHub` 编排、`stats`、`full_cleanup`、`clear_all` |
| `src/staging.rs` | 第一层：流水记录、滚动文件、崩溃尾巴修复、扫描 |
| `src/archival.rs` | 第二层：路由、幂等、START_MARKER、计数 |
| `src/snapshot.rs` | 第三层：快照 CRUD、名称 / 前缀解析、安全 ID |
| `src/knowledge.rs` | 知识卡片、治理闸门、内存索引、BM25 / 向量 / RRF 检索 |
| `src/lifecycle.rs`（0.3.0） | 生命周期策略、逻辑时钟衰减、TTL 与软归档（不删除） |
| `src/episode.rs`、`src/consolidation.rs`（0.4.0） | 通用事件记忆、撤回 / 更正、显式巩固为知识 |
| `src/graph.rs`（0.5.0） | 概念 / 关系图、知识 `concepts` 引用、有界多跳联想 |
| `src/checkpoint.rs`（0.6.0） | 全量检查点、分支注册表、完整性 manifest、恢复事务与中毒保护 |
| `src/quota.rs`（0.8.0） | `QuotaPolicy`：每命名空间知识 / Episode 计数、单条与合计持久化字节上限及批量长度上限 |
| `src/batch.rs`（0.8.0） | `BatchWrite` / `BatchOutcome` / `BatchReport`、批前目录备份、提交与崩溃恢复事务 |
| `src/decision.rs` | 决策请求 / 审查记录 / 结构闸门 / 审计统计 |
| `src/behavior.rs` | 行为三态与切换日志 |
| `src/context.rs` | 上下文窗口、截断、淘汰、持久化、旧格式读取 |
| `src/access.rs` | 保护域：命名空间注册表、能力令牌、`MemorySession` 受限会话、访问审计 |
| `src/text.rs` | NFKC、CJK 单字 + bigram 分词、哈希向量、余弦、Jaccard、摘要 |
| `src/doctor.rs` | 只读扫描全部数据文件并报告损坏 |
| `src/lock.rs` | `fs4` 跨平台独占文件锁 |
| `src/util.rs` | 时间戳、去重哈希、文件名脱敏、原子写、JSONL 追加 / 尾部修复 |
| `src/config.rs` | 配置与校验 |
| `src/model.rs` | 公共枚举（serde 为 snake_case，`FromStr`/`Display` 与 CLI 共用） |
| `src/error.rs` | `MemoryError` |
| `src/main.rs` | `agfm` CLI（clap） |
| `protocol/src/lib.rs`（0.7.0 引入；0.8.0 发布 v6） | 独立协议包：类型化命令 / 回复、JSON envelope、稳定错误码、句柄与编解码校验 |

## 3. 关键设计决策

### 3.1 JSON 是底座，索引是派生视图

知识以 `knowledge/<hashed_stem>.json` 为唯一事实来源；内存 BM25 / 向量索引在启动时重建、写入时
增量更新。即使索引实现变化 / 损坏，也不会反向污染 JSON。归档、快照、行为、决策同理都是人类可读 JSON。

文件名使用 `hashed_stem = 脱敏的 ASCII 前缀 + 原始 ID 的 8 位 SHA-256`，**总是带哈希**：
- 处理了 Windows / macOS 默认大小写不敏感文件系统下 `Foo` / `foo` 互相覆盖的问题；
- 也处理了 `a/b`、`a:b` 等 ID 映射到同一文件名的问题；
- 文件名不用于还原逻辑 ID，`doc_id` 永远以文档内容为准。

### 3.2 单写者 + 原子写 + 可诊断的坏行

- **独占**：打开 workspace 时对 `.agfm.lock` 调用 `try_lock_exclusive`。第二个 hub（同进程或跨进程）
  得到 `MemoryError::Locked`。锁由 OS 在进程崩溃时释放，锁文件保留（删除它会引入 inode 竞态）。
- **整文件状态**（meta、context、知识文档、快照、行为、决策审查）用 `write_atomic`：
  写同目录临时文件 → `sync_all` → rename 覆盖 →（Unix）fsync 父目录。
- **只追加日志**（staging / archival / transitions）按行写并 flush。读取按字节切行：单行非法 UTF-8
  只记为该行损坏，不会让整个文件不可读；写入前 `repair_trailing_newline` 修复上一次崩溃留下的半行。
  重启后 staging 从已有文件字节行数恢复 `entry_index`，保证新 `dedup_id` 不撞旧 ID；写失败后关闭并
  丢弃行数缓存，下次重新修复尾部。`MemoryHub::stage` 随后写上下文失败时会截断回滚刚追加的 staging 行。
- 不把错误打印后吞掉：库返回 `Result`；读取时跳过坏行是可用性策略，`doctor()` 把跳过的每一处明确列出来。

边界：JSONL 追加没有逐条 fsync；一次归档跨多个分类文件不是全局原子事务，靠 per-category `dedup_id`
幂等重放收敛。状态与日志也不是数据库事务，而是在每个可恢复的 I/O 失败点做内存回滚或撤销刚写文件
（例如上下文、知识删除）。行为状态使用 `pending_transition` 写前意图：先原子写入“新状态 + pending”，
再追加带同一 `transition_id` 的日志，最后清除 pending；状态与日志之间任何位置中断，下一次打开都会
按日志中是否已有该 ID 来补写或清除，不重复、不静默丢失。`append_json_lines` 在写入 / flush 失败时
截断回原长度。这是“本地优先、进程崩溃安全”的务实取舍，而不是数据库级保证。

`MemoryHub::clear_all()` 是覆盖最广的跨 Store 多文件事务，利用同盘 `rename` 的原子性实现。它把
`staging/`、`archival/`、`snapshots/`、`knowledge/`、`episodes/`、`graph/`、`checkpoints/`、
`workflow/behaviors`、`workflow/reviews`、`workflow/transitions.log` 与 `context_state.json` 共 11 个目标
依次移入 workspace 根下的 `.agfm-clear-tx/<tx>/backup`，清单先写 `preparing`，全部移走后再写
`committed`。提交前任一 rename 或清单写入失败都会把已移走的路径逆序移回；提交后清空内存视图、
重建空目录并删除备份。进程中途退出时，打开 workspace 会读取清单：`preparing` 全部回滚，
`committed` 则丢弃备份完成清理。`meta.json`、锁、保护域 `access/`、事务目录外的文件不动。`clear_all` 不是唯一的
跨 Store 事务：`write_batch` 另有只覆盖知识 / Episode / 概念图三个 Store 的写入与删除事务（§3.16）。
二者都不是全 workspace WAL；跨分类归档仍是上述按 `dedup_id` 幂等收敛的追加模型。

### 3.3 Staging → Archival：幂等靠 dedup_id，不靠 marker

`dedup_id = sha256(相对 workspace 的来源文件路径 + "\n" + entry_index + "\n")[:40]`。
相对路径让整个目录搬家后 ID 不变。归档前加载目标分类已出现的所有 `dedup_id`（跳过 `START_MARKER`
与坏行）；整理时对每个目标分类只打开一次文件追加“marker + 本批条目”。`START_MARKER` 仅用于人 / 审计
观察批次范围，**不**参与去重判断。I/O 失败会清除该分类的内存缓存，下次从磁盘重读。

同一记录允许被显式归档到多个分类（各分类独立去重）；自动路由按 `CoarseType` 唯一映射到
`ArchiveCategory`；`unknown → action_logs`。`ui_maps`、`snapshots` 保留给显式归档。
`ArchivalStats.failed` 同时统计无法解析的坏行与缺少 `dedup_id` 的记录；任一 `failed > 0` 时
`full_cleanup` 不删除任何过期 staging 文件，避免把尚未归档或可人工抢救的坏行连同源文件一起删掉。

### 3.4 状态与知识分开

- **状态**：任意 JSON 对象 + 上下文，进快照，要的是**精确**恢复；不进入语义检索；
- **知识**：一条一句的文本卡片，可检索、可改写、有来源与确认状态；
- **过程**：staging / archival 是流水与档案，不是“事实”。

这条界线来自原型，也被插件继续证明：清理上下文前存快照、需要旧细节时按问题检索上下文；知识库只收
可审查的稳定结论。

### 3.5 知识治理：默认不信任模型自述，冲突先确认

原型的知识只是 `text/category/vector`，谁写进去都一样。插件暴露的真实问题是：**模型自述不是事实**，
而且模型很容易用新说法悄悄覆盖旧事实。Rust 版因此：

- `RememberRequest::new(text, category)` 默认 `provenance=model, verified=false, source=unknown`；
  trust 权重 `verified=1.0`，未确认时 `user=0.95 > authored=0.85 > model=0.70`，作为最终得分乘数；
- 确认动作独立：`confirm_knowledge(doc_id)` 升为 `verified=true, provenance=user, source=user-confirmed`，
  `revision+1` 并写 `changes`。再次确认是幂等的；
- `remember` 对相同正文返回 `unchanged` 时不改元数据；显式更新走 `update_metadata(doc_id, KnowledgeUpdate)`：
  可设置分类、来源、provenance、verified、confidence、tags、evidence、外部向量，`None` 保持原值，
  `clear_confidence / clear_vector / tags([]) / evidence(vec![])` 清空可选值；有变化才 `revision+1`、
  记 `metadata_updated` 并重建分类 / 标签 / 向量索引，输入校验失败不改盘也不改内存。把条目移入已有规范化
  同文条目的分类会被拒绝，维持“同分类 canonical 文本唯一”的不变量。CLI 为 `knowledge update`；
- **冲突闸门**（同分类，token 集合 Jaccard ≥ `conflict_threshold`，默认 0.6）：
  - 显式 `doc_id` 已存在且文本不同 → 未 `confirm` 返回 `needs_confirmation`，不改盘；`confirm` 覆盖，
    旧正文进 `changes`，`revision+1`；
  - 文本规范化（NFKC + 小写 + 压缩空白）后完全相同 → `unchanged`；
  - 相似但不同 → 未 `confirm` 返回 `needs_confirmation`；`confirm` 时若无显式新 `doc_id` 则更新那条相似条目，
    若显式给了新的 `doc_id` 则按调用方意图新建独立条目（避免“换个 ID 就绕过闸门”与“显式 ID 被悄悄改写”两个极端）；
  - 跨分类相同文本不算冲突；
- 被拦下的写入不留任何痕迹（不写待处理队列）；调用方根据返回的 `similarity / conflict_reason / doc` 决定；
- 冲突结果附带尽力而为的 `structured_conflicts`：对规范化新旧正文提取 Number（ASCII 数字 / 小数点 /
  负数 / 尾随 `%`）、Url（http(s) / www. token）、Switch（显式 key=value 布尔赋值并统一 true/false）、
  Attribute（非布尔 `key=value` / `key:value` 命名属性，统一小写 `key=value`，值保留内部 `. - _ % /` 并去掉
  外围标点；布尔值只归 Switch，纯数字左值与 URL 赋值不算，带空格 / 引号的多词值不解析），
  仅值集合变化时给出排序去重的 before / after。只在 `ExistingDocId` / `SimilarText` 结果上填充；它不是语义核验，
  不影响 Jaccard 阈值或确认闸门，阈值 0 时不会额外做全量结构比较。CLI human 输出一并展示，JSON / 协议透传。
- `needs_confirmation` 是正常返回而非 `Err`：它需要宿主的交互决策，不是技术失败。

完全相同判断位于阈值开关之外：`conflict_threshold = 0` 只关闭“相似但不相同”的拦截，不关闭重复写入的
幂等去重。`unchanged` 只比较正文，不会应用本次请求里的 `verified / source / tags / evidence` 等元数据
修改；升级确认状态可用 `confirm_knowledge`，其它元数据用 `update_metadata` / `KnowledgeUpdate`。

局限：Jaccard 是词面集合相似度，可能把“A 杀了 B”和“B 杀了 A”当成相似（bag-of-words 的经典盲点），
也可能漏掉完全改写措辞的冲突。它的定位是提示人工确认，不是自动事实核验。`0` 可关闭相似文本拦截
（显式 `doc_id` 覆盖确认仍然生效）。

**冲突检查索引**：`KnowledgeStore` 用 `(namespace, category, canonical 正文) → doc_id 集合` 加速“同文”判断，
随加载、upsert / 覆盖、删除 / 清空同步维护；`DocIndex.body_tokens` 缓存仅正文的 token 集合，相似检测直接复用，
不再为每个候选重新规范化 / 分词。集合为多值以容忍旧 / 手工重复数据。Jaccard 的候选范围（同 namespace + category，
含归档）、正文 token 口径、阈值和 `confirm` 语义不变。阈值 > 0 时先按 `(postings 数量, token 文本)` 排新正文
token，令 a 为新集合大小、required=ceil(threshold*a)，只并集前 `a-required+1` 个 token 的 postings 作候选；
若候选 Jaccard ≥ threshold，则交集至少 required，故候选必含至少一个该前缀 token，候选仍是完整超集
（tag / category 的 posting 只影响排序和超集大小，不参与 Jaccard）。随后才逐候选比较 `body_tokens`；
未共享正文 token 的文档相似度为 0，不可能达到正阈值。阈值 0 时仍完全跳过相似检测。每条写入仍可能比较多篇
候选，建库成本继续随语料增长。

### 3.6 决策审查：从“理由长度”改为结构闸门

原型按 `len(thesis) / (len(thesis) + len(antithesis))` 与风险阈值决定批准与否；这等于奖励把理由写长。
DSH 插件已经因此把决策逻辑改成：**声称不可逆就拒绝；声称可逆必须说明恢复路径；信息不足就要求补信息**，
理由长度只留在审计里。Rust 版直接采用这个成熟结论：

| 顺序 | 条件 | 结论 | gate |
|---|---|---|---|
| 1 | `irreversible == Some(true)` | rejected（即使 low） | `irreversible` |
| 2 | `low`，或 `medium` 且 `review_high_risk_only` | approved, `reviewed=false` | `auto` |
| 3 | 缺正面或反面理由 | needs_more_info | `missing_sides` |
| 4 | `irreversible == None` | needs_more_info | `missing_irreversible` |
| 5 | 可逆但没给 `recoverable_via` | needs_more_info | `missing_recovery` |
| 6 | 可逆且有恢复路径 | approved, `reviewed=true` | `recoverable` |

审计里的 `thesis_weight / antithesis_weight / risk_adjusted_score / risk_multiplier` 保留（权重字段
`advisory_only=true`），可读但不再参与任何比较。测试专门验证“理由长短不改变结论”。

这仍不是安全边界：`risk_level` / `irreversible` 都是调用方声明。设计文档与用户文档都明确写了这一点；
后续可做的是把“可逆且有快照”与实际快照存在性关联，而不是再发明一套可被写理由操纵的评分。

### 3.7 检索：BM25 + 哈希向量，用 RRF 融合

- **分词**：NFKC + 小写。ASCII / 其他字母文字按 alnum（内部可含 `.`）切词；CJK 片段产出全部单字 +
  相邻 bigram；标点切断片段。单字保证“猫”这类单字查询可命中，bigram 提升词组精度。索引
  正文 + tags + category。
- **BM25**：`idf = ln(max(1, N/(df+1))) + 1`，`k1=1.5, b=0.75`；N / df 用全语料统计，分类过滤只作用于候选，
  让同一查询在不同过滤下排序稳定。
- **语料统计缓存**：`KnowledgeStore` 维护 `document_frequency`（token → 含该 token 的文档数）与 `total_index_len`
  （全语料索引长度之和），在加载、写入 / 替换、删除、清空与事务后重建时随 `index` 同步：
  替换同一 doc_id 先减旧索引统计再加新索引，删除 / 清空释放对应计数。检索直接用缓存的 df 与 avgdl，
  不再为每个 query token 扫描全部 `DocIndex`，BM25 分值与排序口径不变。
- **倒排候选表**：`KnowledgeStore` 另维护 `postings: token → BTreeSet<doc_id>`，与 `index` 同步增删（替换时先移除旧
  token 的 posting 再插入新 token）。BM25 与哈希向量检索只对查询 token postings 并集的文档应用 category /
  namespace / required_tags / include_archived 过滤后评分，不再遍历全部文档；`BTreeSet` 保持 doc_id 稳定顺序。
  另维护 `external_vector_postings: dimension → [(slot, value)]`，只列外部向量的非零值；紧凑 slot 指向
  `external_vector_doc_ids` 并为已删除文档保留可复用空位，避免每个非零维度重复分配 doc_id 字符串。倒排随
  `DocIndex` 的加载、写入 / 替换、删除、清空同步增删。外部 `query_vector` 在 Vector / Hybrid 模式下按查询维度
  升序，只遍历查询非零维度对应的 posting，把 `q[i] * v[i]` 累加到文档点积；零贡献文档不进入候选。Hybrid
  再并上 BM25 的 token postings，所以没有外部向量的 BM25-only 命中不会丢。查询向量维度仍由公共
  `validate_vector_dimension` 在任何模式下统一校验，错误文本 / 顺序语义不变。`DocIndex.vector_norm_sq` 按原
  维度顺序预计算 f64 平方范数，查询范数只算一次；共享维度按原升序累加，
  与原 `text::cosine` 的 f64 点积和除数顺序一致，余弦分数 bit 级不变（`-0.0` / 零值贡献不改变结果）。
  稠密外部向量仍随非零维度数 × 文档数增长，不是近似最近邻；候选评分仍读取每篇 `DocIndex`；需要窗口级定位时
  另用固定窗口 passage 检索（见下）。
- **哈希向量**：128 维，`crc32(token) % 128` 累加 TF，L2 归一化。确定、跨进程稳定，**不是语义 embedding**。
  向量通道只给与查询共享至少一个 token 的哈希文档非零分，避免哈希碰撞把零共享词的文档拉进来。
- **hybrid**：不再对分数做 min-max 线性混合（对分数量纲 / 离群值敏感），改为 RRF：
  `score = Σ weight / (10 + rank)`，BM25 权重 1.0，向量权重 `hybrid_vector_weight`（默认 0.5）。
  只有进入某通道正分排名才拿该通道的贡献；权重为 0 时不建立向量排名，不返回零分向量命中。
- **top-k 命中物化**：三种模式都先对候选完成通道名次 / RRF 融合 / trust 加权重排与 `top_k` 截断，
  再只为最终保留的命中构造 `SearchHit`（snippet 与正文克隆）；`bm25_rank / vector_rank` 仍是截断前的
  通道名次，同分 `doc_id` 决胜与 `hidden` 计数不变。2000 文档冒烟基准中 BM25 平均延迟从约 10ms 降到约 3ms。
- **检索结果 LRU**：`Config.search_cache_entries`（默认 32，`0` 关闭）在 `KnowledgeStore` 内保留最近使用的
  `(SearchCacheKey, SearchOutcome)`；命中移到队尾，超容量淘汰最旧。键含原始 query、解析后 top_k、category、
  namespace、规范化后的 required_tags、mode、query_vector 的 f32 bits、include_archived 与可读命名空间集合，
  所以 hidden 与权限 / 标签过滤不会串用。required_tags 在评分前以 AND 精确匹配文档 tags（请求 trim、去重，
  空白请求标签 InvalidInput）。
  `upsert_doc` / `remove` / `clear_index` 全部清空。`EpisodeStore` 另有同容量的独立 LRU（键含完整
  `EpisodeSearchOptions`、query、top_k 与可读集合），`search` 也经 `search_scoped(None)` 使用它；
  `upsert_episode`（record / retract / correct）/ `remove` / `load_inner` / `reset_after_clear` 清空。
  `KnowledgeStore` 还持有独立的 `PassageSearchCache`（同容量），键为 query、top_k、category、namespace、规范化
  required_tags、include_archived、readable、passage_chars、overlap_chars；`invalidate_search_cache` 同时清空整篇 /
  passage 两个结果队列以及 `passage_index`。`passage_index: RefCell<HashMap<String, PassageDocIndex>>` 只在结果
  LRU 容量 >0 时懒构建，按 doc_id 保存当前 `passage_chars / overlap_chars` 的窗口 `{byte_start, byte_end, tf, len}`
  与 total_len；第一遍平均长度直接取 total_len，第二遍用缓存的 tf / len 做 BM25，窗口参数变化则重建对应文档，
  结果 LRU 容量为 0 时不保留。内存索引只缓存过滤后实际访问的文档；结果缓存、窗口词频、Episode 与图关联各自
  独立，都不改变评分或排序。
  - **持久词频与自动维护**：`MemoryHub::build_passage_index` / CLI `knowledge build-passage-index` 显式把全部知识
    （含软归档）写到 `knowledge/.agfm-passage-index/<hashed_stem>.json`，全部写完后最后原子写
    `manifest.json { format, version, passage_chars, overlap_chars }` 作为活动参数清单。每篇一份、单文件原子写，
    保存 `format / version / doc_id / text_sha256 / index_sha256 / index`。`index.tf` 用有序 `BTreeMap` 以便稳定
    计算校验和；回读必须同时匹配格式与版本、`doc_id`、正文 SHA-256、参数、索引自身 SHA-256，并核对每窗字节区间
    等于 `passage_ranges`、`len == Σtf`、`total_len == Σlen` / 非零频次。任一不符就当未命中，检索按正文在内存
    重建；普通检索永远不写盘。显式构建复用有效文件或重新分词覆盖，报告
    `PassageIndexReport { passage_chars, overlap_chars, documents, built, reused }`。
    清单有效时，`upsert_doc` 在知识文件写成功后，对新增 doc 或正文变化按清单参数重建并原子刷新该篇索引；仅改元数据
    （正文相同）保留原文件，删除清理对应文件，知识清空删整个隐藏目录。自动刷新是 best-effort 派生写入，失败不回滚
    已成功的知识写；损坏清单只关闭自动维护。批事务的 `knowledge/` 备份 / 恢复包含清单与索引，因此失败回滚不会留下
    未提交文档的缓存。显式换参数重写全部索引并切清单，之后自动写入跟新参数；每篇仍只保留最近一套参数。
    `search_cache_entries=0` 时检索不驻留内存索引，但显式预构建及已激活的自动维护仍写盘。显式预构建是宿主增长性
    写操作，受 poisoned / `workspace_admission_bytes` 约束；之后自动刷新发生在已准入的知识写成功之后，缓存写失败
    不影响知识结果。派生文件不计入 `QuotaPolicy` 记录字节，但计入 `workspace_usage` 的 knowledge 区域。分词算法或
    载荷 / 清单形状变化必须提升 `PASSAGE_INDEX_VERSION`。它是固定窗口词频索引，不是语义分块，也不是向量索引。
- **trust**：最终得分乘文档 trust 权重；`bm25_rank / vector_rank` 仍报告通道内原始名次。
- **外部向量**：文档带 `vector` 则标记为 external；只有调用方提供 `query_vector` 时才参与向量通道。
  没有 `query_vector` 时外部向量文档不参与向量通道（避免把哈希查询向量和外部空间混算）。
  两套向量可以共存：一次查询只走其中一种空间。`query_vector` 必须非空且全部有限，并与每个参与比较的
  外部文档向量严格同维；`text::cosine` 不再截断比较不同长度向量，维度不一致返回 `InvalidInput`。
  写入端还要求整个知识库只使用一种外部向量维度，之后的 `remember` 若维度不同直接返回 `InvalidInput`。
  向量检索的点积使用上述维度倒排和预计算范数精确累加；不近似、不改变正分门槛、通道排名、RRF、trust 加权或
  `hidden` 计数。查询向量全零 / 与外部文档正交时没有向量候选。
- **摘要**：`snippet` 对整串做与索引相同的 NFKC + 小写来定位最长命中 token，再用原文前缀规范化后
  的字符数二分映射回原文位置（处理 `İ` 扩张、`e + ◌́ → é` 之类跨字符规范化），向前 1/3 窗口、
  向后取满 max 160 字符，两端加 `…`；
  完整正文照旧在 `text`。
- **固定窗口 passage 检索（0.8.0，Rust API / CLI）**：`KnowledgeStore::search_passages` / Hub / 受限 session
  显式调用，不改变默认检索。只允许 `mode=Bm25`、`query_vector=None`；`passage_chars>0`、
  `overlap_chars<passage_chars`。按 Unicode 字符边界切窗、重叠 `overlap_chars`，返回原文 UTF-8 字节区间与
  `PassageHit { doc_id, namespace, category, bm25_score, score, passage, byte_start, byte_end }`。
  两遍扫描：先对过滤后文档的窗口计算平均长度，再逐窗 BM25（窗口词频、文档语料 df / N、trust 加权）；同一查询选择
  在结果 LRU 未命中时复用 `passage_index` 的进程内窗口分词，不再两遍重新 tokenize；候选与 scoring
  都复用 category / namespace / required_tags / include_archived 过滤，session 再排除不可读命名空间且不报告 hidden。
  `top_k` 是窗口条数，同文档可多窗口，按 score、doc_id、byte_start 排序。窗口正文只覆盖 `text`（不含 tags/category），
  使用独立 `PassageSearchCache` 与 `PassageDocIndex`（键和失效规则见检索结果 LRU）；固定窗口词频可显式预构建为
  持久缓存，检索按需只读加载；不做向量通道，也不做语义分块 / 向量索引。
  CLI 既可用 `recall --passages --mode bm25 [--passage-chars 400] [--passage-overlap 80]`，也可用独立的
  `passage <query> [--top-k N] [--category C] [--namespace NS] [--tag TAG]... [--include-archived]
  [--passage-chars 400] [--passage-overlap 80]`；均输出 `PassageHit` 数组（`--json`）或窗口文本，`--top-k`
  取窗口数，`--token` 经受限 session。独立命令无需 `--mode` 且固定 BM25；`recall --passages` 传其它模式仍报错。
  协议 v6 `RecallParams.passages`（默认 false）
  加 `passage_chars?` / `passage_overlap?` 走同一核心调用，`EngineReply::Recalled` 的 `passages` 仅在请求时序列化、
  此时 `hits=[]`；C ABI 的通用 `execute_json` 无需新签名。默认整篇 BM25 / hybrid 与 snippet 不变。

### 3.8 上下文窗口

- 条目结构化：`{timestamp, source, text, tokens}`；`text` 是已经格式化的 `[source] 原文`，所以快照恢复
  不需要重新拼装；
- `current_tokens` 严格定义为各条目 `estimate_tokens(entry.text + "\n")` 之和；`add` 的淘汰循环保证
  `current_tokens <= max_tokens`；单条超过整个窗口时先二分找最长可容纳前缀再加 `…[truncated]`；
- 淘汰按 `keep = max(1, floor(len * (1 - eviction_ratio)))`，一次淘汰最旧若干条，再重算 tokens；
- 每个变更都 `write_json_atomic`，写盘失败会把内存状态恢复到调用前（`add / clear / restore_*`）；
  `clear_context` 的快照逻辑在 Hub 层（组件不互相调用）：
  默认先 `create_snapshot("before_context_clear", …, include_context=true)` 再清空；
- 恢复快照的上下文是原样替换（包括空 → 清空）；它可能超过当前更小的 `max_tokens`，下一次 `add` 时按新上限淘汰。
  极小但合法的 `context_eviction_ratio` 被浮点舍入成“一条都不淘汰”时，`evict_once` 会在多条时强制至少淘汰一条。
- `context_state.json` 兼容原型扁平文本：`{context_window, context_tokens}` → 按非空行转为条目、重算 tokens。

### 3.9 错误与体检

- `MemoryError`：`Io / Json / Config / InvalidInput / Locked / NotFound / PermissionDenied / Corrupt / UnsupportedFormat`；
- 读路径对坏行宽容（可用性），体检对坏行严格（可诊断性）；两者配合而不是互相替代；
- `meta.json` 必须匹配 `format`（当前为 `agfm-core`，并兼容旧包的 `ai-game-for-memory`）且含合法整数
  `schema_version`；大于当前支持值直接拒绝打开（不拿旧规则写新格式），缺失或类型错误按 `Corrupt` 拒绝；
  打开旧 workspace 时不改写其 `format`，但会把低于当前的 `schema_version` 升级并写回 6。保留旧 `format` 只是读取兼容，
  不保证旧二进制可回退读取已升级的 workspace；回退须恢复升级前备份；
- `diagnose_workspace(path)` 是独立只读的体检入口：不构造 `MemoryHub`、不取独占锁、不创建目录或文件。
  它会对已存在的 `.agfm.lock` 取共享锁并持有到扫描结束，因此活跃写者不能同时追加；若独占锁已被写者持有，
  返回 `DoctorReport { healthy:false, busy:true, checked_files:0, issues:[workspace/请稍后重试] }`，
  不会把正在写入的尾行误报为损坏。没有锁文件（未初始化或旧 workspace）时无需锁，仍可扫描。
  `MemoryHub::doctor()` 已持有独占锁，直接执行同一个扫描函数，不会与自己的锁冲突。
  因此 `meta.json` / `context_state.json` 损坏时 CLI 仍能得到报告并以 2 退出；目录或目录项读取失败也进入
  issues，不会被当成空目录。`busy=true` 不是数据损坏，写者关闭后重试即可。
- 0.8.0 起 `DoctorReport` 增加 `workspace_usage: Option<WorkspaceUsage>`：成功扫描的最终报告带与
  `workspace_usage()` 同口径的只读占用快照（在已持有共享锁 / hub 独占锁下统计）；`busy`、锁探测失败、
  workspace 不是目录或不可读时为 `None`。若统计占用本身失败，报告增加 `usage` 层 issue 且字段为 `None`，
  不会静默报健康。体检仍不构造 Hub、不写文件，额外成本只是一次文件元数据遍历。

### 3.10 保护域：命名空间、能力令牌、受限会话与审计（0.2.0）

来源与取舍见 [`OS_DIRECTION.md`](OS_DIRECTION.md)。这一节的定位是 OS 里的**地址空间 + 能力（capability）**：
一个 workspace 的知识可以有多个互不越权的命名空间，宿主签发令牌来把“某张令牌能对哪些命名空间做什么”显式写下来。

- **命名空间**（`access/namespaces.json`，`{version:1, namespaces:{name:{created_at}}}`）：
  `default` 总是存在；`create_namespace` 只增不删，重复返回 `InvalidInput`；名字 1–64 字节、小写字母 / 数字开头、
  仅含 `a-z0-9_-.`；`clear_all` 不清 `access/`。`list_namespaces` 用知识层统计各命名空间的 `docs`。
- **知识归属**：`KnowledgeDoc.namespace` 用 `#[serde(default = "default")]`；旧 v1 文档读为 `default`。
  `RememberRequest::namespace` 缺省也是 `default`；写入前 `MemoryHub::remember` 与 `MemorySession::remember`
  都要求命名空间已注册。`SearchOptions::namespace` 只过滤候选。`SearchHit.namespace` 回显。
  `doc_id` 全 workspace 唯一：显式 `doc_id` 命中其它命名空间的条目时返回 `InvalidInput`（不泄露正文）；
  同文 / 相似文本冲突与自动 ID 只按“同命名空间 + 同分类”判定。默认命名空间的自动 ID 种子保持 0.1.0 原样
  （`category\\ncanonical_text`）；其它命名空间的种子额外包含命名空间。
- **能力令牌**（`access/capabilities.json`，`{version:1, capabilities:{token_id:{...}}}`）：
  `token_id = cap_<12hex>`（6 字节随机）；`secret` 为 32 字节随机数的 64 位十六进制；调用方拿到的令牌明文是
  `token_id.secret`。磁盘只存 `secret_hash = SHA-256(secret)`，核验时用常量时间比较。`getrandom` 是唯一随机源；
  `util::unique_hex` 明确不可用于安全令牌。记录字段：`label`、`rights: BTreeSet<AccessRight>`、
  `namespaces: BTreeSet<String>`、`created_at`、`expires_at`（RFC 3339，可选）、`revoked_at`（可选）。
  `grant` 校验标签非空（≤128 字符）、权利 / 命名空间非空、命名空间已注册、过期时间合法且晚于当前时间；
  `revoke` 幂等；`list_capabilities` 只给 `CapabilityInfo`（含 `active` 计算值），永远不含 secret / hash。
- **核验顺序**（失败全部 `PermissionDenied`，并记 `denied` 审计）：格式 → token_id 存在 → secret 摘要匹配 →
  未撤销 → 未过期。`validate()` 在加载 / doctor 时拒绝空权利、空命名空间、非法命名空间名、非法过期时间、
  长度不是 64 的十六进制 hash、map key 与内嵌 `token_id` 不一致——损坏的访问状态在 `open` 时 **fail-closed**。
- **权利**：`read` = search / get / list；`write` = remember / update_metadata / reinforce / remove 等普通写入；`confirm` = 专用 `confirm_knowledge` 与受保护的确认字段。
  `write` 与 `confirm` 的权利值都蕴含 `read`，权利值本身互不蕴含，`confirm` 不随 `write` 自动授予。
- **确认字段边界（0.8.1）**：`remember` 与 `update_metadata`（以及 `write_batch` 的 Remember 预检）请求设置
  `verified=true`、`provenance=user` 或 `source=user-confirmed` 时，需要目标命名空间同时具备 `write` 与 `confirm`。
  只有 `write` 的会话仍可写普通未确认 / authored 模型记录及标签等元数据；可写入的确认字段与 `confirm_knowledge` 使用同一权利。
- **受限会话** `MemorySession<'a>`：由 `MemoryHub::session(&token)` 创建，借用 `&mut MemoryHub`，内部持
  `VerifiedCapability` 权利 / 命名空间快照与 token_id；`AccessStore` 仍保存当前撤销 / 过期记录。每个读取与写入操作都先
  重新检查当前记录，再按会话命名空间 / 权利授权并调用 Store；过期 / 撤销后返回 `PermissionDenied` 并记相应审计。
  无 `Result` 返回值的列表在失效后返回空；`token_id / label / rights / namespaces` 只是公开元数据快照：
  `remember` 先 `require_namespace` 再检查目标命名空间的 `write`；
  `search` 若传 `SearchOptions::namespace` 先检查该命名空间 `read`，否则把令牌的命名空间集合交给
  `KnowledgeStore::search_scoped(query, options, Some(&readable))`；
  `get / confirm / update_metadata / reinforce / remove` 先从已存文档的 `namespace` 得目标再检查对应权利
  （`reinforce` 需要 `write`；使用反馈只记在文档自身，即它所在的命名空间）。
  `list` 静默过滤不可读命名空间（不是错误，也不给 hidden）。越权不改写任何业务文件。
- **受限检索** `SearchOutcome { hits, hidden }`：`search_scoped` 仍对整个语料（按 category / namespace / required_tags 过滤后）计算
  BM25 / 向量分量与语料级 IDF；排名只在可见候选里算（`bm25_rank / vector_rank` 不因隐藏文档而位移）；
  `hidden` = 不可见候选中按**本次模式启用的通道**本应命中的条数（`row_would_match`：bm25>0；vector>0；
  hybrid 时 bm25>0 或（权重>0 且 vector>0）），在 `top_k` 截断前统计，只给数量。宿主全权检索 `readable=None`
  时 `hidden` 恒 0，`search` 仍返回 `Vec<SearchHit>` 以保持兼容。
- **审计** `access/audit.log`：`AccessAuditEvent { at, kind, token_id?, label?, namespaces, rights, namespace?, doc_id?, detail? }`，
  `AccessAuditKind::{NamespaceCreated, CapabilityGranted, CapabilityRevoked, Denied}`。
  用 `util::append_json_lines` 追加，**尽力而为**：审计 I/O 失败不改变授权结果；永不写 secret 或知识正文。
  `access_audit()` 按行跳过坏行返回；`doctor` 用严格 JSONL 检查报告坏行。
- **schema v2**：`SCHEMA_VERSION = 2`。打开 v1 时把 `meta.json` 的 `schema_version` 原子改为 2（保留 format 等字段），
  旧知识缺省归 `default`，并补建 `access/`。这是为了挡住 0.1.0 二进制：它不认识 `namespace`，改写知识时会丢掉字段。
  `clear_all` 的 `CLEAR_TARGETS` 不包含 `access/`，`reset_after_clear_commit` 也不动 `AccessStore`。
- **schema v3（0.3.0）**：`SCHEMA_VERSION = 3`。知识新增生命周期字段（见 §3.11），旧文档全部按缺省值读取；
  打开 v2 workspace 会把 `meta.json` 的 `schema_version` 升到 3；0.2.x 二进制拒绝打开 v3，避免读入后写回丢掉生命周期字段。
- **schema v4（0.4.0）**：`SCHEMA_VERSION = 4`，workspace 新增 `episodes/`（见 §3.12）；打开 v3 自动升 meta 到 4，
  0.4 之前的二进制（0.2.x / 0.3.x）拒绝打开 v4，避免忽略事件目录 / 字段。
- **schema v5（0.5.0）**：`SCHEMA_VERSION = 5`，workspace 新增 `graph/graph.json`，`KnowledgeDoc` 新增
  默认空的 `concepts: Vec<String>`（见 §3.13）；打开 v4 自动升 meta 到 5，0.5 之前的二进制拒绝 v5。
- **schema v6（0.6.0）**：`SCHEMA_VERSION = 6`，workspace 新增 `checkpoints/` 全量检查点与分支注册表（见 §3.14）；
  业务文件形状不变。打开 v5 自动升 meta 到 6，0.6 之前的二进制拒绝 v6（避免旧 `clear_all` / 恢复流程忽略该目录）。
  `checkpoints/` 纳入 `clear_all`，但 `access/`、`meta.json` 与锁不在检查点内，恢复不会回滚保护域。
- **CLI 边界**：0.2.0 的全局 `--token` / `AGFM_TOKEN` 只让 `remember / recall / knowledge ...` 走 `MemorySession`；
  0.4.0 / 0.5.0 把令牌扩到 Episode 与概念图命令，`checkpoint`、`lifecycle`、`episode consolidate` 仍是宿主命令。
  其它命令带令牌直接 `PermissionDenied`，`doctor` 同理。`recall --json` 带令牌输出 `{hits, hidden}`，不带令牌保持原数组。

### 3.11 生命周期与回收（0.3.0）

来源：游戏线 `lifecycle`（重要度、衰减、`pinned`、强化、逐条报告）+ 插件的重要度 / TTL 经验；取舍见 [`OS_DIRECTION.md`](OS_DIRECTION.md)。
这一节对应 OS 的**页回收**：旧记忆要能退场，但不是删除。**不跑后台线程 / 不按墙钟自动调度**：宿主把逻辑时钟 `now: i64`
传给 API；内核不解释它的物理单位。

- **`KnowledgeDoc` 新字段**（全部有 serde 缺省，旧文档读为 `importance=3 / pinned=false / status=active /
  reinforcement_count=0 / last_reinforced_at=None / ttl=None`）：
  `importance: u8`（`1..=5`，不改变 BM25 / RRF 排名与 trust 权重）、`pinned: bool`（跳过**自动**归档，手动 archive / remove 不受影响）、
  `status: LifecycleStatus::{Active, Archived}`、`reinforcement_count: u32`、`last_reinforced_at: Option<i64>`（衰减与 TTL 的唯一锚点）、
  `ttl: Option<i64>`（逻辑时钟单位的相对寿命，必须 > 0）。
- **写入 / 更新**：`RememberRequest::importance/pinned/ttl/last_reinforced_at`，校验失败 `InvalidInput`（不写盘）。
  `remember` 是完整写入请求：确认覆盖按本次请求写回生命周期字段、`reinforcement_count=0`、`status=Active`；证据仍按 0.2.1 语义合并保留。
  同文 `Unchanged` 不应用元数据、不复活归档文档。`KnowledgeUpdate::importance/pinned/archive/activate/ttl/clear_ttl` 走同一元数据更新路径
  （`archive()` 对 pinned 也生效：它是显式操作）。
- **衰减** `lifecycle::decay_steps(anchor, now, stale_after)`：`now <= anchor` 或无锚点或无正 `stale_after` → 0；否则
  `floor((now-anchor)/stale_after)`（i128 相减，clamp 到 u32）。`decayed_importance = max(1, importance - steps)`（不回写原字段）。
  `LifecyclePolicy { stale_after > 0, archive_at_or_below 0..=5, archive_expired: bool }`，`new(stale_after)` 默认 `archive_at_or_below=1`、
  `archive_expired=true`。归档条件：先看 `archive_expired && ttl_expired` → `TtlExpired`；否则 `archive_at_or_below>0 && steps>0 && effective<=阈值` → `Decayed`。
- **TTL** `ttl_expired(ttl, anchor, now)`：仅当 `ttl>0` 且有锚点，`now >= anchor + ttl`（i128 比较防溢出；等于即到期）。
  每次 `reinforce` 刷新锚点 → 同时续期；无锚点（创建时没传 `last_reinforced_at` 且从未强化）TTL 不生效。TTL 不按重要度自动缩放。
- **`sweep_lifecycle(now, &policy, apply)`**（`KnowledgeStore` 与 `MemoryHub` 同名；CLI `lifecycle now --stale-after N [--apply]`）：
  只考虑 Active 且非 pinned；`pinned` 的 Active 计入 `skipped_pinned`。候选按 BTreeMap 的 `doc_id` 升序收集成
  `LifecycleArchivedItem { doc_id, namespace, reason, effective_importance, decay_steps }`。
  `apply=false` 只返回 `LifecycleReport { now, applied:false, archived, skipped_pinned, active, archived_total }`（均为“若应用”的预计值），不写盘不改内存。
  `apply=true` 逐条 `status=Archived; revision+=1; updated_at; changes.push(lifecycle_decayed|lifecycle_expired)` 并 `upsert_doc` 原子写盘；
  不删除文件、不改正文 / 向量 / 原 `importance`。中途失败立即返回错误：已完成者保持归档，重试只处理剩余候选（幂等）。
  已是 Archived 的文档后续 sweep 不重复处理。
- **`reinforce(doc_id, now)`**：不存在 `NotFound`；`now < 原锚点` → `InvalidInput` 且不改状态；否则 `importance=min(5, importance+1)`、
  `reinforcement_count+=1`、`last_reinforced_at=Some(now)`、`status=Active`、`revision+=1`、`changes.push("reinforced")`，原子写盘。
  `MemoryHub::reinforce_knowledge` 直接转调；`MemorySession::reinforce` 先按**文档的 namespace** 检查 `write`（read / confirm 不够），
  越权 `PermissionDenied` + denied 审计，反馈落在文档自身而非调用者别的命名空间。
- **检索与可见性**：`SearchOptions.include_archived` 默认 false → candidate 过滤 `status == Active`；`include_archived(true)` 可查；
  `SearchHit` 新增 `importance / pinned / status`。`get/list/knowledge_stats/list_namespaces` 仍包含归档。归档仍参与同命名空间 + 同分类的冲突闸门。
- **体检**：`doctor` 报告越界 `importance`（不在 1..=5）与非正 `ttl`（不会生效）；只读、不自动改写。
- **schema v3**：`SCHEMA_VERSION=3`（生命周期字段是新持久字段）。打开 v2 时把 meta 升到 3；0.2.x 二进制拒绝 v3，避免旧二进制丢掉生命周期字段。
- **不保证**：不是后台 GC；不按真实时间自动运行；不自动删除；本章的生命周期清扫不参与 0.8.0 的配额 / 批量事务。

### 3.12 通用事件记忆 Episode 与显式巩固（0.4.0）

来源：游戏线 `episode.rs`（Episode / `caused_by` / `participant_roles`）与 `consolidation.rs`。通用化：`game_time` → 宿主定义的
逻辑时钟 `occurred_at: i64`，`scope` → core 已有的 `namespace`（复用保护域，不再是无法强制执行的标签），去掉 `game/*` 领域语义。
它补的是 staging / archival（只有原始过程）与 knowledge（只有结论）之间：“宿主明确记录的可检索事件”。游戏、Agent、本地服务用的是同一套结构。

- **存储** `episodes/<hashed_stem(episode_id, "episode")>.json`，一条事件一个 JSON、原子写；`EpisodeStore` 内存态是
  `BTreeMap<id, Episode>` + 词面索引。加载与知识同构：JSON 损坏、`episode_id` / 文件名不匹配、重复 ID 的路径进入
  `protected_paths` 并跳过，写入（`upsert_episode`）与删除都拒绝覆盖受保护 / 被其它 ID 占用 / 未加载却已存在的路径（`Corrupt`）。
  `record` 只追加：显式 ID 已存在 → `InvalidInput`；自动 ID `ep_<16hex>`（避开已存在 ID 与已占用路径）；写盘成功后才更新索引与内存。
- **`Episode` 字段**：`episode_id / namespace / occurred_at: i64 / recorded_at: String（RFC 3339 实际保存时间） / summary /
  kind（默认 event） / participants / participant_roles {participant, role} / caused_by / location? / importance（1..=5，默认 3） /
  tags / source? / details?: Value`，以及审计字段 `status: EpisodeStatus::{Active, Retracted, Superseded} / status_reason? /
  status_changed_at? (i64) / superseded_by? / supersedes? / revision: u32`。`EpisodeRole::{Actor, Patient, Target, Beneficiary, Witness}`
  有 `as_str` / `Display` / `FromStr`；`Episode::evidence()` → `Evidence { kind: "episode", reference: episode_id, at: Some(recorded_at) }`。
- **`EpisodeRequest::new(occurred_at, summary)`** 的默认值与 builder（`episode_id / namespace / kind / participant(s) / role /
  caused_by / location / importance / tag(s) / source / details`）。`normalized_request`：namespace 名合法、importance 合法、summary /
  kind trim 后非空、参与者 / 标签 / 因果引用不得为空（trim）；参与者与标签按规范化文本去重，角色按 (participant, role) 去重并自动并入
  participants；`caused_by` 去重后逐条要求**同命名空间里已存在**、不是自己。
- **撤回** `EpisodeStore::retract(id, reason, at)` / `MemoryHub::retract_episode`：要求事件存在、reason 非空。Active →
  `status=Retracted, status_reason=reason, status_changed_at=at, revision+=1` 原子写回；summary 等原字段不变。
  已 Retracted：同一 reason 幂等（返回第一次的 `at`，不改 revision），不同 reason → `InvalidInput`；已 Superseded → `InvalidInput`。
- **更正** `EpisodeStore::correct(old_id, replacement: EpisodeRequest, reason, at)`：`replacement.namespace` 被强制为旧事件的
  namespace（忽略请求里的 namespace）；校验 / 规范化后新 ID 不得等于旧 ID；新事件 `supersedes=Some(old_id)`、`revision=1`，
  旧事件 `status=Superseded, superseded_by=Some(new_id), status_reason, status_changed_at=at, revision+=1`，旧 summary 等原样保留。
  旧事件必须是 Active（Retracted → `InvalidInput`；Superseded 只能用相同参数重试）。相同参数重试：如果旧事件已 Superseded，只需
  `reason` 相同、目标替代事件存在且内容（除去 ID 与审计字段）等于请求、指针一致 → 返回原 correction 与原 `at`；否则 `InvalidInput`。
  旧事件仍 Active 时先查“上次已写替代但旧还没标记”的窗口：显式新 ID 命中内容相同的 Active 替代事件（`supersedes=old_id`）或
  自动 ID 时枚举 `supersedes=old_id` 且内容相同的 Active 事件 → 复用，不重复写；然后完成旧事件标记。写旧事件失败后重试因此幂等。
  允许继续对替代事件做更正，形成有向历史链。`EpisodeCorrection { episode_id, superseded_by: Option<String>, reason, at }`。
- **检索** `EpisodeSearchOptions`（全部 AND，derive Default）：`top_k: Option<usize>`（缺省 10，0 → InvalidInput）、
  `namespace`（精确；校验名字）、`participants: Vec<String>`（全部出席，canonical 等值）、`participant_roles`（全部匹配）、
  `location`、`kind`、`from_occurred_at / to_occurred_at`（闭区间，from>to → InvalidInput）、`min_importance`（1..=5）、
  `include_withdrawn`（默认 false → 仅 `status == Active`；true 纳入 Retracted / Superseded）、`required_tags`（全部精确匹配，
  请求 trim / 排序去重，空白 InvalidInput）。空查询是浏览（按 occurred_at 倒序、
  importance 降序、recorded_at、ID）；非空查询词面 BM25（k1=1.2, b=0.2；索引 summary / kind / participants / location / tags；
  语料 = 过滤后的候选；没有共同 token 不返回）；纯标点 / 空 token 返回空。`EpisodeHit { episode, score, snippet }`。
  `search` 截断到 top_k；`search_scoped(query, options, readable: Option<&BTreeSet<String>>)` 是受限版本：先把
  required_tags 规范化（作为过滤与缓存键）再 rank 全量候选，
  `hidden` = 不可读命名空间里本应命中的条数（截断前），`hits` 只含可读命名空间并截断到 top_k，返回 `EpisodeSearchOutcome { hits, hidden }`。
- **访问控制**：`MemorySession::{record_episode, get_episode, list_episodes, search_episodes, retract_episode, correct_episode, remove_episode}`。
  `record_episode` 检查目标 namespace 的 `write` + 命名空间已存在；`get / retract / correct / remove` 先取已存事件再按其 `namespace`
  检查 `read` / `write`；`list_episodes` 静默过滤到令牌可读命名空间；`search_episodes` 若 options.namespace 有值先检查其 `read`，
  否则把令牌命名空间集合交给 `search_scoped`。越权 `PermissionDenied` + denied 审计且不改磁盘；反馈 / 审计都不泄露另一命名空间正文。
  `consolidate_episodes`、`remember_from_episode` 与 `lifecycle` 一样只由宿主 `MemoryHub` 提供（不在 `MemorySession` 暴露）。
- **显式巩固** `consolidation.rs`：`ConsolidationPolicy { min_importance（默认 4）, category, namespace: Option<String>, episode_kinds,
  from_occurred_at, to_occurred_at, max_items（默认 20） }`，`new(category)` / builders / `validate()`（category 非空、importance 合法、
  namespace 合法、kind 非空、from<=to、max_items>0）。
  `ConsolidationOutcome::{Created, LinkedExisting, Updated, NeedsConfirmation}`、`ConsolidationItem { episode_id, outcome, doc_id?,
  similarity?, conflict_reason? }`、`ConsolidationReport { scanned_episodes, skipped_withdrawn, skipped_by_policy, already_linked,
  deferred_by_limit, created, linked_existing, updated, needs_confirmation, items }`。
  `MemoryHub::consolidate_episodes`：按 `episodes.list(None)`（occurred_at、recorded_at、id）遍历；非 Active → skipped_withdrawn；
  namespace / importance / kind / 时间不匹配 → skipped_by_policy；已有任意知识证据 `kind=episode, reference=id` → already_linked；
  已尝试满 `max_items` → deferred_by_limit；否则构造 `RememberRequest::new(episode.summary, policy.category.trim())
  .namespace(episode.namespace).importance(episode.importance).source("episode:<id>")` + 原 tags，不设 `last_reinforced_at`，
  调 `remember_from_episode`，`Updated` 仅在显式 confirm 语义下可能出现（本路径不传 confirm）。成功（非 NeedsConfirmation）必须能在结果文档
  证据里找到本事件（否则 `Corrupt`）；按结果状态映射 outcome 并累计计数。
  `remember_from_episode(episode_id, request)`：事件存在、Active、`request.namespace == episode.namespace`（否则 `InvalidInput`）；
  若请求证据里还没有 `kind=episode/reference=episode_id` 就 push `episode.evidence()`；`remember(request)`；`Unchanged` 且已有知识
  缺该证据时克隆 evidence + push 后 `update_knowledge_metadata(KnowledgeUpdate::new().evidence(...))`（可能 revision +1）；
  证据按 `kind + reference` 判重（`at` 不影响幂等）。知识 `verified=false / provenance=model`，冲突只返回 `NeedsConfirmation`。
  **不调用 LLM、不生成摘要、不自动确认**；证据链是幂等账本（无额外账本文件）。
- **统计 / 清空 / 体检 / schema**：`HubStats` 新增 `episodes / episodes_by_namespace`；`CLEAR_TARGETS` 加入 `"episodes"`（事务 rename
  回滚 / 提交语义不变），提交后 `EpisodeStore::reset_after_clear` 并重建空目录；`doctor` 新增 `episodes` 层
  `check_bound_json_files::<Episode>` + `check_episode_fields`（越界 importance、非法 namespace）。`SCHEMA_VERSION=4`：
  打开 v3 写回 v4，0.4 之前二进制拒绝 v4（避免忽略 `episodes/` 或新字段）。
- **CLI**：`episode record|get|list|search|retract|correct|remove|consolidate`，字段见 [使用手册 §11](USAGE.md)；`--role P:ROLE` 与 `EpisodeRole::from_str`；
  带 `--token` 的 `episode get|list|search|record|retract|correct|remove` 走 `MemorySession` 并按事件命名空间授权；
  `episode consolidate` 与 `lifecycle` 是宿主命令、带令牌拒绝；带令牌 `episode search --json` 输出 `{hits, hidden}`。
- **不保证 / 未做**：Episode 暂无知识式的 `pinned / status=Archived / ttl` 生命周期清扫（`importance` 只用于排序与巩固阈值）；
  撤回 / 更正不自动改写已经巩固的知识（知识仍带指向旧事件的证据，由宿主复核 / 归档）；无跨 Episode 因果闭包或自动建图查询（0.5 的概念关系图是独立概念层，不从 Episode 自动建边）；
  无自动巩固 / 摘要 / 实体抽取 / LLM；事件检索是词面的；单篇 JSON、全量内存索引，无百万级事件流性能保证。

### 3.13 概念关系图与有界多跳联想（0.5.0）

来源：游戏线 `graph.rs`（概念 / 有类型权重边 / 路径解释）与插件关系图经验。core 的通用化：概念与关系都有 `namespace`
（复用保护域），去掉视角 / 有效期 / 游戏时间；知识引用 `concepts` 是通用字段。只保存宿主显式给出的图，不自动抽实体、不调用 LLM。
模型是“概念节点 + 有类型 / 权重 / 有向的边 + 知识文档对概念的引用”，提供有界多跳联想与可解释路径；
最终知识按命名空间可见性与生命周期状态过滤。

- **存储** `graph/graph.json`（`format = "agfm-concept-graph"`, `version = 1`）：
  `{ format, version, concepts: BTreeMap<concept_id, Concept>, relations: BTreeMap<relation_id, Relation> }`，单文件 `write_json_atomic`。
  `GraphStore` 构造时读取并做完整校验；格式 / 版本不对、概念键 / 内嵌 `concept_id` / 名称不一致或为空、namespace 非法、
  关系键 / 内嵌 `relation_id` 不是规范派生值、端点非规范 trim、权重 / kind / 自环非法、端点不存在或命名空间不一致 → `Corrupt`（open fail-closed）。
  所有写操作先克隆 maps → 写盘成功 → 才替换内存（写失败不改内存）；`remove_concept` 同步级联删除其关系。
  `crate::graph::diagnose(root)` 供 `doctor` 只读报告同一套问题（`layer = "graph"`）。
- **`Concept { concept_id, namespace, name, aliases, description, created_at, updated_at }`**（`namespace` 缺省 `default`）。
  `ConceptRequest::new(concept_id, name)` + `.namespace / .alias / .aliases / .description`。`upsert_concept`：
  `validate_namespace_name`、`concept_id` / `name` trim 后非空、别名 trim 后按 `text::canonical_text` 去重并丢弃空串、description trim 后空→None；
  同 `concept_id` 已存在时必须同 namespace（否则 `InvalidInput`，不允许移动 / 跨命名空间复用），保留原 `created_at`，完整替换其余字段。
  `concept_id` 全 workspace 唯一。`list_concepts(Option<&str>)` 按 ID 升序；`get_concept` trim 查；`remove_concept` 返回 bool；
  知识文档的 `concepts` 字符串不随概念删除而改写（变不可达）。
- **`Relation { relation_id, namespace, from, to, kind, weight, note, created_at, updated_at }`**。
  `RelationRequest::new(from, to, kind)` + `.weight`（默认 1.0）/ `.note`。校验：from/to/kind trim 后非空、from != to、
  weight 有限且 `(0, 1]`（否则 `InvalidInput`）；两个端点概念必须存在（`NotFound`）且同命名空间（`InvalidInput`）。
  `relation_id = format!("rel_{}", &sha256("{namespace}\n{from}\n{kind}\n{to}")[..24])`；同一 `(from, kind, to)` 再次 relate 更新
  weight / note（保留 relation_id / created_at）；不同 kind 或反向是不同边。`unrelate` 按精确 ID；`list_relations(Option<&str>)` 按 ID 升序。
  关系存**方向**（from → to），但联想遍历把它当无向边（否则无法从种子向两边扩散）；返回的 Relation 字段保留原方向。
- **知识引用概念**：`KnowledgeDoc.concepts: Vec<String>`（`#[serde(default, skip_serializing_if = "Vec::is_empty")]`，旧文档读为空）；
  `RememberRequest` 新增 `concepts: Vec<String>` 与 `.concept / .concepts`；`RememberRequest::new` 初始化为空；
  `KnowledgeUpdate` 新增 `concepts: Option<Vec<String>>` 与 `.concepts / .clear_concepts`。新文档 / 确认覆盖的 `updated_doc` 用 `clean_tags(req.concepts)`
  （trim、去空、精确去重）；`update_metadata` 的 `Some(concepts)` 同样 `clean_tags` 后与实际不同才改 `changed` / revision / `metadata_updated`。
  引用不要求此刻存在、不校验命名空间（可后建概念）；未知 / 跨命名空间的引用在联想时忽略。
  （与 tags 一样，`remember` 返回 `unchanged` 不会应用请求元数据；要用 `update_metadata(KnowledgeUpdate::concepts(...))` 补引用。）
- **`AssociationOptions`**：`max_hops` 默认 2（1..=8）、`top_k` 默认 10（>0）、`hop_decay` 默认 0.5（有限，(0,1]）、
  `min_score` 默认 0.05（有限，[0,1]）、`relation_kinds`（空=所有；非空不能有空串，比较用 canonical kind）、
  `seeds`（显式概念 ID，不能有空串）、`namespace: Option<String>`（限定单个命名空间）、`include_archived: bool`。
  `validate()` 做全部检查；失败 `InvalidInput` 且不遍历。
- **种子**：`associate_scoped(query, options, readable)` 先按 `scope_contains(ns)`（options.namespace 等于且 readable 含）过滤概念。
  文本种子：对每个候选概念的 name / concept_id / aliases / description，`text::canonical_text(term)` 与 query canonical：
  完全相等 1.0；term 字符数 ≥2 且 `query.contains(term)` 0.9；query token 非空且是 term token 集合的子集 0.75；取最高。空 query 无文本种子。
  显式 seeds trim；不存在或不在当前 scope → `NotFound("种子概念不存在或不在当前范围内")`（与不存在不区分，防泄露）；否则种子分强制 1.0。
  seed_concepts 排序输出。
- **遍历**：`neighbor_relations` 只取 scope 内命名空间且 kind 允许的关系；frontier 初始是全部 0 跳 seed（按 ID 排序）；
  最多 `max_hops` 轮：对 frontier 的每个节点，找其中 from/to 等于它的边（双向），邻点分数 = 当前分 × weight × hop_decay；
  `score + 1e-12 < min_score` 或 `<= 0` 剪枝；只有分数比已有 reached 高（+1e-12）才更新并进入下一轮 frontier；
  `hops = path.len()`（种子 path 长度 1 → 一跳的 hops=1），path 为最佳前缀 + 邻点；结果含种子。
  `ConceptHit { concept, score: round4, hops, path }`，按分数降序、concept_id 升序；`GraphAssociation { query, seed_concepts, concepts }`。
  `max_hops` 限制轮数（因此路径最长 max_hops 跳）；没有全局概念数上限（top_k 只截断知识）。
- **最终知识**（`MemoryHub::associate_scoped`）：遍历 `knowledge.list(None)`，过滤为
  `(include_archived || status == Active)` 且（options.namespace 若设置）namespace 等于它 且（readable 若 Some）包含它。
  对每篇文档，取其 `concepts` 在 `graph.concepts`（已到达概念）中且 `hit.concept.namespace == doc.namespace` 的交集，记录（id, score）；
  交集空 → 不关联（这是“按命名空间可见性过滤最终知识”，也防止跨命名空间概念引用借用匹配）。`matched_concepts` 按分数降序、ID 升序，
  doc score = 其中最高分；知识结果按 score 降序、doc_id 升序，`truncate(top_k)`。
  `AssociatedKnowledge { doc, score, matched_concepts }`，`AssociationResult { query, seed_concepts, concepts, knowledge }`。
- **Hub 关联结果 LRU**：`MemoryHub::associate_scoped` 在 `options.validate()` 后用同一 `search_cache_entries` 上限
  缓存完整 `AssociationResult`，键含 query、`AssociationOptions`（现 derive `PartialEq`）、readable 集合与
  graph / knowledge 的实例内 generation。图成功的 upsert / remove / relate / unrelate / reset 与知识成功的
  upsert / remove / clear 都会 bump generation，所以不依赖逐写入口清缓存；检查点恢复 / 批回滚替换 Store 后 Hub
  显式清空缓存，避免新 Store 的 generation 从 0 重号。缓存不持久化、不改变遍历 / 权限 / 返回结果。
- **保护域**：`MemorySession::{upsert_concept, get_concept, list_concepts, remove_concept, relate, unrelate, get_relation,
  list_relations, associate}`。`upsert_concept` 检查目标 namespace `write` + `require_namespace`；`get_concept` / `remove_concept` 先按存的
  concept.namespace 检查 `read` / `write`；`list_concepts` 静默过滤 readable。`relate` 先查 from 并检查其 namespace `write`、确认 to 存在后交给
  `GraphStore::relate`（跨命名空间端点 → `InvalidInput`，不越权写）；`unrelate` / `get_relation` 按 relation.namespace 检查；`list_relations` 过滤。
  `associate`：options.namespace 若指定需其 `read`；把令牌 capability 的 `namespaces` 作为 readable 传给 `GraphStore::associate_scoped` 与最终知识过滤。
  隐藏命名空间的概念不会成为种子 / 路径节点，也不会出现在最终知识；**不返回 hidden 计数**（与 search / search_episodes 的 hidden 不同）。
- **Hub / stats / clear / schema / CLI**：`MemoryHub::{upsert_concept, get_concept, list_concepts, remove_concept, relate, unrelate,
  get_relation, list_relations, concept_count, relation_count, concept_stats, associate}`；`HubStats` 新增 `concepts / relations / concepts_by_namespace`；
  `CLEAR_TARGETS` 加入 `"graph"`（now 10 个）并在 `reset_after_clear_commit` 调 `GraphStore::reset_after_clear`（清 maps、重建空目录）；
  `SCHEMA_VERSION = 5`。CLI `graph concept upsert|get|list|remove`、`graph relation add|get|list|remove`、
  `graph associate <query>`（builder 选项 + `--seed` / `--relation-kind` / `--namespace` / `--include-archived`）；
  `remember ... --concept ID`、`knowledge update ... --concept ID... / --clear-concepts`；`--token` 也适用于 graph 命令（走 MemorySession）；`stats` 人类输出列出概念 / 关系数量。
- **不保证**：不自动抽实体 / LLM 发现关系；不是图数据库，没有通用图查询 / 最短路径 / 传递闭包，只有 ≤8 跳加权联想；
  `top_k` 只限制最终知识，不限制到达概念数量；删除概念不清理知识引用；关系无生命周期 / 版本历史（删除不保留旧边）；
  图整图载入内存与单个 JSON，规模目标是中小知识图，不是百万节点；文本种子是词面匹配；会话 `associate` 不提供 hidden 计数。

### 3.14 全量记忆检查点与时间线分支（0.6.0）

- **为什么另建一层**：`SnapshotStore` 只保存调用方 JSON state 与可选上下文，恢复时不会还原知识、事件、归档、
  行为与决策。真正读档需要覆盖全部业务文件；为避免破坏已发布的普通快照 API / `snapshots/` 目录，新层用
  `checkpoints/`、`create_memory_checkpoint` / `restore_memory_checkpoint` 等独立名称，旧快照语义不变。
- **完整边界**：`MEMORY_DATA_TARGETS`（`src/checkpoint.rs`）包括 staging、archival、snapshots、knowledge、episodes、graph、
  workflow/behaviors、workflow/reviews、workflow/transitions.log、context_state.json。排除 `checkpoints/` 自己、`access/` 保护域、
  `meta.json`、锁与 clear / restore 事务目录。每个检查点是一个不可变完整副本，不做增量去重或压缩。
  恢复不会回滚命名空间、能力令牌或审计。
- **manifest 与诊断**：`manifest.json` 写 `format/version/checkpoint/files`，每个文件记录相对路径、大小、SHA-256；
  非 UTF-8 路径另存原生 bytes / UTF-16 以无损往返。复制只允许固定业务路径之下的普通相对路径，拒绝符号链接逃逸；
  正式目录由隐藏 `.creating-*` 临时目录 rename 产生。`doctor` 的 `memory_checkpoints` 层核对注册表、manifest 与每个副本摘要；
  损坏恢复在移动 live 前报 `Corrupt`。损坏 manifest 可被跳过而不阻塞 workspace 打开，后续检查点仍可创建。
- **分支注册表**：`checkpoints/registry.json` 保存 `active_branch`、`next_sequence`、各分支头与分叉起点，默认 `main`。
  检查点记创建时分支、上一头 `parent_checkpoint_id`（首点为 `None`）、全局 `sequence`；创建更新该分支头。
  恢复 `branch=None` 把目标所属分支头设回目标并切到该分支；`branch=Some(new)` 只接受尚未存在的名字，
  以目标为分叉起点创建新头。其它分支的检查点保持不动；没有合并 / rebase / cherry-pick。
  删除拒绝仍是分支头或其它检查点父节点的 ID。名称可重复，按名称查找取最新序号。
- **自动保护**：默认 `save_current=true` 先在当前分支创建 `before-restore-<目标名>` 检查点，再恢复目标。
  自动保护检查点保留为非头节点（恢复同分支旧点时分支头回退到目标）；`.save_current(false)` 可关闭，
  但库不再为当前状态保留这次回退副本。无效目标 / 分支计划在创建保护点之前就返回错误。
- **恢复事务**（`RestoreTransaction` / `.agfm-restore-tx`）：`prepare` 备份当前分支注册表原始字节、记录每个目标原有 /
  不存在，按 manifest 校验大小与 SHA-256 并复制到 `incoming`；`install` 先把 live 业务路径 rename 到 `backup/`，
  再把 incoming rename 到 live；`LoadedStores::load` 在局部变量中构建全部新 Store（不先破坏旧内存），
  写计划好的注册表、写事务 `committed`，最后才替换 `MemoryHub` 字段并清备份。普通失败 drop 新 Store 后回滚文件与注册表；
  旧 Store 仍可用（staging 虽然曾 close，会按需重开）。回滚也失败时 hub 进入 `poisoned`：`MemoryHub` 的变更 API 与
  已建立的原生 `MemorySession` 变更方法都由 `ensure_usable` 拒绝直到 drop 后重新 open；`poisoned_reason()` 给出原因。
- **中断恢复**：打开 workspace 在建 Store 前扫描 `.agfm-restore-tx`。`preparing` 按 manifest 的 `had_original`
  删除可能已安装的新文件并移回备份，恢复旧注册表；`committed` 只清备份并保留已安装的新状态。
  两类事务目录先用可失败的 `file_type()` 明确分类型，类型 / 权限 / 查询错误直接拒绝 open；
  清单读取只有确认 `NotFound` 才可按无清单处理。旧的 `.agfm-clear-tx` 恢复仍独立生效。
- **清空 / 统计 / CLI**：`CLEAR_TARGETS` 加入 `"checkpoints"`（11 个），提交后 `MemoryCheckpointStore::reset_after_clear`
  回到空 `main` 并重建空目录。`HubStats` 新增 `memory_checkpoints / memory_branches / memory_branch`，`CleanupReport` 新增
  `memory_checkpoints`；CLI `checkpoint` 提供 `create / list / restore / branches / delete`，并作为宿主命令拒绝能力令牌。
  磁盘 schema 升为 **6**（0.6 之前的二进制拒绝 v6）。
- **边界**：单 workspace 内使用，不是迁移包或备份压缩格式；副本与源数据同样明文，包含完整副本空间成本；
  恢复替换全部业务层，没有选择性层回滚、跨分支合并或真实并发写入；检查点不包含 `access/`，不是安全配置的备份。

### 3.15 版本化宿主命令协议（0.7.0 发布 v1；0.8.0 发布 v6；0.10.0 为 v9）

- **为什么独立包**：非 Rust 宿主需要一个稳定 ABI，但核心不应为适配层增加依赖。新 workspace 成员
  `protocol/`（`agfm-core-protocol` 0.10.0，`publish = false`）只单向依赖 `agfm-core`；根 `Cargo.toml` 用
`exclude = ["protocol"]` 隔离发布物，workspace 默认成员包含三个包（核心、协议、可选 FFI 预览）以便一起测试。没有第二套存储或业务校验。
- **句柄**：`EngineMemory` 拥有 `MemoryHub` 与 workspace 独占锁；`open` / `open_with_config` 建立句柄，`hub()` 只读访问底层
  Hub。`execute(EngineCommand) -> Result<EngineReply, EngineError>` 是类型化入口；`execute_json` / `encode_command`
  是 JSON 线入口，`parse_envelope` 校验版本、布尔 `ok` 与 `result/error` 的非 null 约束并解析错误，但不是完整响应 schema 验证器：
  它容忍相反载荷的显式 null、额外顶层字段且不校验 `result.kind`。`execute` 需要 `&mut self`，没有内部锁 / 异步 / 线程安全承诺。
- **令牌作用域句柄**：`ScopedEngineMemory::open(path, token)` / `open_with_config(config, token)` 是另设的受限包装，
  不暴露 `hub()`。`open` 用 `MemoryHub::session(token)` 验证令牌可创建会话；之后每条 `execute` / `execute_json`
  重新借用核心 `MemorySession`，因此当前权利、命名空间、撤销 / 过期状态与访问审计都由核心逐条判定；
  `ScopedEngineMemory` 每条命令重建会话；原生 `MemorySession` 从 0.8.1 起同样对每个业务操作复查当前撤销 / 过期状态，
  权利 / 命名空间仍是创建时快照（见 §3.17）。
  它只接受 `remember` / `recall` / `recall_evidence` / `get_knowledge` / `list_knowledge` / `confirm_knowledge` / `record_episode` /
  `search_episodes` / `write_batch`；越权命名空间或文档返回 `permission_denied`，`recall` / `search_episodes` 的
  协议结果只含可读 `hits`、不携带核心的 `hidden` 计数。`status`、配额 / workspace 观测、`stage` / `archive`、
  命名空间、上下文、检查点等宿主管理命令仍一律 `permission_denied`。
  `MemorySession::write_batch` 先对批内每项做 `write` 预检：知识 / Episode 写入按目标命名空间与 ID，删除按批开始前已存在
  目标的实际命名空间（不存在与单条删除同为成功 `removed:false`、不要求权限）；图操作按批次顺序维护虚拟可见性：
  `UpsertConcept` 按目标命名空间、`Relate` 按起点概念（批前或本批此前新增）、`RemoveConcept` 按当时可见概念命名空间、
  `Unrelate` 对当前已存在关系按关系命名空间检查 `write`，并要求命名空间存在；图批内的新增 / 删除对后续项可见。
  任何一项失败在写盘前整批返回
  `permission_denied`，无部分写入。全部通过后调用同一个核心 `MemoryHub::write_batch` 事务，仍受冲突、因果、配额、
  `max_batch_operations` 与回滚 / 恢复约束，outcome 与全权批次一致。协议 v6 的图 batch 也经该句柄逐项预检后执行；
  协议包 0.10.0 使用 v9（v8 于 0.9.0 发布），共 25 个命令；v8 新增只读 `recall_evidence`，v9 新增宿主管理派生证据审计 / 隔离。
  同一 v6 还为 `recall` / `search_episodes` 增加 `required_tags`，为 `recall` 增加可选 passage 参数与响应字段。
- **线模型**：请求对象显式包含 `protocol_version`、`op`（snake_case）和按需的 `params` 对象；无参数命令省略 `params`。
  响应是 `EngineEnvelope { protocol_version, ok, result?, error? }`；成功 `result` 用内部 `kind` 区分，参数与结果字段均为
  snake_case。线格式与字段契约统一在 [协议参考](PROTOCOL.md) 记录；Rust 类型是 `EngineCommand`、`EngineReply`、
  `EngineError`、`ErrorCode` 及 `*Params`。
- **版本边界**：`PROTOCOL_VERSION = 9` 与核心磁盘 `SCHEMA_VERSION = 6`、核心包版本 `0.10.0`、协议包版本 `0.10.0` 各自独立。
  在反序列化业务命令 / 执行前先检查请求版本：缺失 / 非整数是 `invalid_command`，不同版本是
  `unsupported_protocol_version`；响应（包括错误响应）总回报当前版本。任何线格式或语义变化都提升协议版本；
  不允许在同一版本下悄悄改字段含义。v2 相对 v1 新增 `write_batch` 命令与 `quota_exceeded` 错误码；
  v3 相对 v2 新增 `get_quota` 与 `set_quota_policy` 命令；v4 相对 v3 新增 `get_workspace_usage` 命令；
  v5 相对 v4 为 `write_batch` 增加 `remove_knowledge` / `remove_episode` 操作与对应 outcome；
  v6 相对 v5 为 `write_batch` 增加 `upsert_concept` / `relate` / `remove_concept` / `unrelate` 操作与对应 outcome，
  并为 `recall` / `search_episodes` 增加 `required_tags`、为 `recall` 增加可选 passage 字段与响应。
  v7 不再新增字段 / 命令，而是把 0.8.1 确认字段权限收紧、隐藏命名空间错误脱敏与作用域错误映射纳入新语义版本；
  v8 新增只读 `recall_evidence` / `evidence_recalled`（23 个命令）；v9 新增 `audit_derived_memory` / `quarantine_invalid_derived_memory`
  与对应结果（25 个命令）。旧 v1–v8 请求 / 响应被明确拒绝（不是静默兼容），当前没有多版本协商。
- **稳定错误**：`ErrorCode` 是扁平的 snake_case 枚举；`MemoryError` 的每个变体映射到稳定 code（`io` / `json` /
  `config` / `invalid_input` / `quota_exceeded` / `locked` / `not_found` / `permission_denied` / `corrupt` / `unsupported_format`），
  协议自身增加 `invalid_command` / `unsupported_protocol_version` / `serialization` / `invalid_response`。
  `message` 仅供人读。`RememberResult.status = needs_confirmation` 或 `checkpoint_delete.deleted = false` 是成功业务结果，
  不是协议错误；调用方仍须检查业务字段。`execute_json` 对所有坏输入返回错误信封，不 panic、不退出进程。
- **信封校验（不是完整响应 schema 校验）**：`parse_envelope` 校验版本、`ok` 类型、相反载荷必须为 null 与错误对象形状；
  错误信封返回其 `EngineError`，伪造的 `ok:true`、版本不匹配、坏 JSON 等返回协议错误；容忍显式 `error:null` / `result:null`、
  额外顶层字段且不校验 `result.kind`。编码器给类型化命令加入顶层
  `protocol_version`；类型化调用不读取该字段（编译器已固定当前协议版本）。
- **范围与边界**：v9 覆盖 25 个“写入 → 检索 / 预算证据回忆 / 派生证据管理 → 保护检查点 / 批量写删（含概念图）/ 配额管理 / workspace 占用观测”命令：v1 的 18 个——临时流水 / 归档、知识写入与检索 /
  读取 / 列表 / 确认、创建命名空间、Episode 记录与检索、上下文追加 / 清空、检查点创建 / 列表 / 恢复 / 分支 / 删除。
  v2 新增 `write_batch`，调用同一个核心事务（最初 `BatchWriteParams` 的 `writes` 只包含 `remember` / `record_episode`）；
  v5 增加 `remove_knowledge { params: { doc_id } }` 与 `remove_episode { params: { episode_id } }`，对应 outcome 的
  `kind` 为 `knowledge_removed` / `episode_removed`（`removed:false` 是成功的“不存在”）。
  v6 为 `write_batch` 增加四种图操作与参数类型：`UpsertConceptParams { concept_id, name, namespace?, aliases?, description? }`、
  `RelateParams { from, to, kind, weight?, note? }`、`RemoveConceptParams { concept_id }`、`UnrelateParams { relation_id }`；
  outcome 为 `concept_upserted` / `relation_related` / `concept_removed` / `relation_unrelated`。同批后面的 `relate` 可见前面
  新增概念；缺失概念 / 关系删除为 `removed:false`；核心图批次与三目录回滚见 §3.16。
  v3 新增 `get_quota`（返回 `QuotaPolicy` + `QuotaUsage`）与 `set_quota_policy`（整体替换当前句柄策略并返回新策略与用量）；
  默认运行时策略只存在内存、不写 `meta.json`，重开以 `Config.quotas` 为准；宿主用 `open_with_config` 启用
  `Config.persist_quota_policy` 时 `set_quota_policy` 会原子写 `quota_policy.json`，下次启用时优先加载（JSON 请求本身无此开关）；
  非法策略先校验失败且不改变现状。v4 新增 `get_workspace_usage`：无参数，返回 `WorkspaceUsage { total_bytes, by_area }`，
  是只读的整个 workspace 实际占用快照（13 个固定区域、逻辑长度、不跟随符号链接），不是全局配额、不拒绝写入；
  v3 的 `get_quota` 仍只返回知识 + Episode 的 `QuotaUsage`。
  概念图联想 / 单条管理、生命周期、决策、行为、普通快照、Episode 更正 / 撤回 / 巩固、能力令牌签发 / 撤销、doctor 等留给原生 Rust API；
后续扩协议按版本规则做新版本。`EngineMemory` 本身不是 C ABI / cdylib / 进程隔离，也不是安全沙箱：它有宿主全权、
  没有令牌作用域，不应直接暴露给只持有某个命名空间令牌的不可信调用方；仅持令牌时用 `ScopedEngineMemory`，
  它仍只是同进程内的协议命令边界，不能阻止宿主的其它代码直接访问 `MemoryHub`。
- **测试**：协议 crate 的 10 个集成测试覆盖类型化与 JSON 两条入口、全链路（写入 / 检索 / 上下文 / 检查点分支恢复 /
  重开）、稳定错误码与无部分写入、信封校验 / 伪造响应拒绝、规范编码与 workspace 锁归属，v2 `write_batch`（成功 / 失败回滚）
  与 `quota_exceeded`，v3 `get_quota` / `set_quota_policy` 的策略回读、用量、运行时限制与非法策略不生效，
  v4 `get_workspace_usage` 的初始总占用、13 个区域、写入 / 检查点后字节增长与旧版本拒绝，以及
  v5 `write_batch` 的 `remove_knowledge` / `remove_episode`、缺失 ID `removed:false`、先删后失败整批恢复与 v4 拒绝，
  v6 `write_batch` 的概念图 upsert / relate / 级联删除、缺失目标 `removed:false` 与同批依赖关系，
  以及 `ScopedEngineMemory` 的读写权利、命名空间隔离、隐藏命中不泄露、权限内知识 / Episode 与概念图 `write_batch`、越权批次预检
  不产生部分写入、管理命令拒绝与版本错误。

### 3.16 写侧配额、批量写 / 删事务与 poisoned 加固（0.8.0）

- **显式配额**：`QuotaPolicy`（`Config.quotas`，`with_quota_policy`）默认五个字段全为 `None`（不限制），
  `Some(0)` 被 `Config::validate` 拒绝。`max_knowledge_docs_per_namespace` / `max_episodes_per_namespace` 在**新建**
  知识 / Episode 时统计同命名空间已保存记录数（含软归档 / 已撤回 / 已被更正的旧事件）；更新已有记录不增加计数。
  `max_record_bytes` 限制单条知识或 Episode 的持久化 JSON 文件字节数（pretty JSON + 换行，与 `write_json_atomic`
  写出内容一致），新建与更新都检查；`max_total_record_bytes` 限制**知识 Store + Episode Store 的合计**持久化 JSON 字节数
  （两个 Store 共享账本，不是其他 store 或整个磁盘的配额）；`max_batch_operations` 限制一次 `write_batch` 的输入数。超限在该次 Store upsert 前返回
  `MemoryError::QuotaExceeded`，被拒的那条写入不改盘。复合的 `correct_episode` 从 0.8.1 起先按两份最终记录预检配额（见 §3.17）；
  其它磁盘 I/O 失败仍按幂等重试契约，不宣称跨文件数据库事务。
  已有超限状态仍可打开、读取、检索、导出 / 删除；配额是写边界，
  不是全局 workspace 磁盘 / 速率 / 租户配额，也不覆盖 staging、archival、snapshots、graph、workflow、上下文、checkpoint 或访问日志。
- **执行位置**：`KnowledgeStore::upsert_doc` 与 `EpisodeStore::upsert_episode` 在 `write_json_atomic` 前检查单条
  字节上限；新记录另检查命名空间计数。所有知识 / Episode 写（包括确认更新、元数据更新、更正产生的替代事件）都
  经过这两个 upsert；Store 在加载时从 `Config.quotas` 获得限额，已有文件不因新限额被迁移或拒绝加载。
  单条记录是“先检查后写”。`correct_episode` 的两份最终记录在首写前共同预检单条 / 合计配额；预检不通过不写任一条。
- **聚合字节账本**：`max_total_record_bytes` 对应 `quota::RecordBudget`，两个 Store 共用一个内部原子计数；
  加载时按所有已加载记录重新序列化的规范字节求和（损坏 / 受保护文件不计入），upsert 前以“旧记录大小 → 新记录大小”
  检查、写盘成功后才提交差值；`remove` 释放对应字节。`clear_all` 成功后把共享账本归零；检查点恢复重建 `LoadedStores`
  以及 `write_batch` 失败回滚后重建两个 Store 时，都按重建后的知识 + Episode 重新计算。`load` 在内部重载时也按
  旧 / 新内存状态校正账本。账本只由这两个 Store 修改，仍受 `&mut self` 单写者约束；它不覆盖其他 Store、检查点副本、
  `.agfm-batch-tx` 备份、访问日志或整个 workspace 的磁盘占用。
- **运行时策略与用量观测**：`MemoryHub::quota_policy()` 返回当前 `QuotaPolicy`；`quota_usage()` 聚合
  `QuotaUsage { knowledge_docs_by_namespace, episodes_by_namespace, knowledge_bytes, episode_bytes, total_record_bytes }`
  （计数来自两个 Store 的内存视图，字节用与写侧相同的规范持久化 JSON 口径）。`set_quota_policy(QuotaPolicy)` 先
  `ensure_usable` 与 `validate`，再计算当前合计字节、整体替换两个 Store 的限额与共享 `RecordBudget`、最后才更新
  `config.quotas`；校验失败不改变任何限额或账本。该调用不写记录、不迁移旧数据、不写 `meta.json`；
  默认策略只属于当前句柄且不写盘，重新 `open` 以 `Config.quotas` 为准。超限旧状态可继续读取 / 删除，
  后续写入立即按新限额检查。
- **可选配额策略持久化**：`Config.persist_quota_policy`（默认 `false`，builder
  `with_quota_policy_persistence(bool)`）开启后，`with_config` 在取得 workspace 锁后、加载 Store 前读取
  `<workspace>/quota_policy.json`（若存在）：JSON 语法损坏返回 `Corrupt`，策略校验失败返回 `Config`，合法则覆盖
  `Config.quotas`；文件不存在则用 `Config.quotas`。`set_quota_policy` 在启用时**先原子写文件、成功后才更新内存**
  限额 / 账本 / 配置，写失败时内存保持旧策略；非法策略在写文件前就被拒绝。未启用时完全忽略并从不创建 / 改写该文件。
  该文件不是 `meta.json` 字段、不进入检查点、不随 `clear_all` 删除，`workspace_usage` 将其归入 `metadata`。
  持久化不改变 v3 / v4 的配额线格式与命令；宿主用原生 `EngineMemory::open_with_config` 传该配置即可让
  `set_quota_policy` 持久化，JSON 请求本身没有持久化开关。
- **workspace 实际占用观测**：`usage::measure` 由 `MemoryHub::workspace_usage()` 调用，递归遍历 workspace 的常规文件，
  汇总 `WorkspaceUsage { total_bytes, by_area }`。`by_area` 固定 13 个键（`knowledge` / `episodes` / `graph` /
  `staging` / `archival` / `snapshots` / `checkpoints` / `workflow` / `access` / `context` / `metadata` /
  `transactions` / `other`）；`transactions` 归 `.agfm-batch-tx` / `.agfm-restore-tx` / `.agfm-clear-tx` 残留，
  `metadata` 归根 `meta.json` / `.agfm.lock` / 可选 `quota_policy.json`，`other` 兜底未归类文件。只遍历 `file_type().is_dir()` 的目录，
  符号链接等非普通条目不跟随 / 不计入；字节用 `metadata().len()` 之和（逻辑长度，不是分配块）。该函数本身只读、
  不修改任何 store，不改变 `get_quota`（仍只返回知识 + Episode 的 `QuotaUsage`）；v4 的 `get_workspace_usage`
  返回同一快照。可选写入门槛会调用同一测量，但不改变本函数 / 协议的只读语义。
- **workspace 高水位准入门槛**：`Config.workspace_admission_bytes`（默认 `None`，`Some(0)` 非法）由
  `MemoryHub::ensure_workspace_admission` 在可能增长的公共写方法开头重新 `workspace_usage()`；`total_bytes >= limit`
  返回 `QuotaExceeded`，不进入 Store / 事务。覆盖 `MemoryHub` 的 stage、create_snapshot / create_memory_checkpoint、知识更新与
  reinforce / `lifecycle(apply=true)`、概念图 upsert / relate、Episode record / retract / correct / 巩固、可能增长的 batch、
  namespace / capability 签发、决策审查、行为 register / activate / complete、add_to_context。纯删除型 batch 与
  remove* / unrelate / delete* / revoke / retire / clear_all / restore_* / set_quota_policy 不走门；纯删除型清理仍可用，
  但 `full_cleanup` 先执行归档，因此在归档受检并超限时整体返回 `QuotaExceeded`，不会继续执行后面的过期文件清理。
  `process_archival` / `archive_to_category` 与经由归档步骤的 `full_cleanup` 从 0.8.1 起受检，超限不会增长 `archival/`。
  `MemorySession` 的增长性单条方法（remember / confirm / update_metadata / reinforce / record_episode / retract_episode /
  correct_episode / upsert_concept / relate）在授权后调用同一 `ensure_usable` / `ensure_workspace_admission`；删除仍可用，
  其 `write_batch` 经 `MemoryHub` 门禁。`clear_context` 在需要自动快照时先检查高水位，超限不写快照也不清上下文；
  `clear_context(Some(false))` 不增长，仍可执行。门槛是**高水位准入**：一次从线下开始的写入 / 事务复制副本 /
  快照可能跨线，后续增长写入在受检入口被拒绝；它不冒充硬上限、磁盘配额保留量或速率限制，也不改变 `QuotaPolicy` 的精确账本。
  CLI 用 `AGFM_WORKSPACE_ADMISSION_BYTES` 设置。`MemoryHub::set_workspace_admission_bytes(Option<u64>)` 在当前句柄
  运行时替换（`ensure_usable`，拒绝 `Some(0)` 且保持旧值，`None` 关闭），只改 `self.config` 字段、不写盘、不重算账本，
  后续检查立即读新值；协议仍无运行时设置命令，重开以 `Config` / 环境变量为准。
- **批量写 / 删**：`MemoryHub::write_batch(Vec<BatchWrite>) -> Result<BatchReport>`；
  `BatchWrite::{Remember, RecordEpisode, RemoveKnowledge { doc_id }, RemoveEpisode { episode_id }, UpsertConcept(ConceptRequest),
  Relate(RelationRequest), RemoveConcept { concept_id }, Unrelate { relation_id }}`。知识与 Episode 逐条调用同一核心语义
  （命名空间、冲突闸门、因果校验、配额；删除走单条删除，成功结果为 `KnowledgeRemoved { doc_id, removed }` /
  `EpisodeRemoved { episode_id, removed }`，不存在 `removed:false`）；图操作依次调用同一个 `upsert_concept` / `relate` /
  `remove_concept` / `unrelate`，outcome 为 `ConceptUpserted { concept }` / `RelationRelated { relation }` /
  `ConceptRemoved { concept_id, removed }` / `RelationUnrelated { relation_id, removed }`。同批后面的 `Relate` 可见前面新增的
  概念，删除概念级联其关系，缺失图对象删除为 `removed:false`。`BatchOutcome` 与输入同序。`max_batch_operations`
  按输入条数在准备事务前检查（含删除与图操作）；空批返回空报告且不落盘；`needs_confirmation` / `unchanged` 等业务状态是成功结果。
  令牌作用域的 `MemorySession::write_batch` 同样开放图 batch，逐项按目标 / 起点概念 / 关系命名空间检查 `write`，
  并让后续图操作看到批内此前的新增 / 删除；越权项在写盘前整批拒绝，预检放行后若核心图语义失败也整批回滚。
  协议 v6 通过 `write_batch` 暴露同一套图操作，受限与全权句柄共享 core op / outcome。
- **批事务与崩溃恢复**：`BatchTransaction::prepare` 把 `knowledge/`、`episodes/` 与 `graph/` 完整复制到
  `.agfm-batch-tx/<id>/backup`（事务清单 v2），全部备份完成后才原子写 `preparing` 清单；之后才允许改 live。任一条失败
   （包括批内后续触发的配额超限或关系端点不存在）会尝试恢复三个目录并重建这三个 Store。回滚与重建成功时返回原错误，
   调用方观察不到部分写入；任一步失败则进入 poisoned，live 可能暂时保留部分 live 变更或事务残留，必须 drop 后重开继续恢复。
  全部成功后写 `committed` 清单再清备份。下次 `open` 在加载 Store 前扫描 `.agfm-batch-tx`：`preparing` 恢复旧目录，
  `committed` 保留批后结果并清理备份；没有清单的目录可视为备份尚未完成（live 未改）并删除。旧 v1 清单仍按其两个旧目标
  （knowledge / episodes）恢复 / 清理，不触碰 graph。`doctor` 把该目录残留报告为 `transactions`。回滚 / 重建 Store
  失败时 `MemoryHub` 进入 poisoned；`write_batch` 的备份是目录级完整副本，不是增量 WAL，只覆盖这三个 Store 的写入与删除。
- **poisoned 加固**：`close()` 现在也经过 `ensure_usable`；连同 0.6 已加的所有公开变更入口，poisoned hub 的 stage、
  remember、更新 / 删除、上下文、批写、检查点、clear_all 与 close 都返回错误。只读查询 / `stats` / `doctor` 仍可诊断；
  必须 drop 当前句柄后重新 `open`（打开时恢复未完成事务）。这是 0.8.0 对“回滚失败后核内拒绝继续写入”的补齐，
  不把 poisoned 扩展成跨进程锁或自动恢复服务。
- **与 0.7.0 协议的关系**：0.8.0 的新增能力通过协议 v2 / v3 / v4 / v5 / v6 暴露：v2 的 `write_batch` 命令调用同一个核心批事务、
  `QuotaExceeded` 映射为独立 `quota_exceeded`；v3 再增加 `get_quota` / `set_quota_policy`；v4 再增加
  `get_workspace_usage`（0.8.0 的只读全 workspace 占用观测）；v5 为 `write_batch` 增加
  `remove_knowledge` / `remove_episode`，对应 outcome 为 `knowledge_removed` / `episode_removed`；v6 再把
  `upsert_concept` / `relate` / `remove_concept` / `unrelate` 暴露为图 batch，对应 outcome 为
  `concept_upserted` / `relation_related` / `concept_removed` / `relation_unrelated`；同一 v6 还增加
  `recall` / `search_episodes` 的 `required_tags` 与 `recall` 的可选 passage 参数 / 响应字段。
  该节描述 v6 新增的图及检索字段；当前版本已由 §3.20 提升为 **v9**（协议包 0.10.0）。v1–v8 请求被拒绝
  （`unsupported_protocol_version`）；v7 不改变这些命令 / 字段，v8 / v9 只新增各自命令与响应。
  `EngineMemory::open_with_config` 仍把传入的 `Config.quotas` 原样交给核心；v6 的运行时替换默认只作用于当前句柄、
  不写磁盘，重新打开以 `Config.quotas` 为准。若该原生配置启用 `Config.persist_quota_policy`，则运行时策略按上述
  `quota_policy.json` 规则持久化；持久化没有新增或改变配额命令的 JSON 字段。
- **测试**：配额 / 批事务新增 11 项——`quota` 单元 1、`batch` 单元 3（preparing / committed 中断恢复、v1 旧清单只恢复
  两个旧目标且保留 graph）、`tests/quota_batch.rs` 6 项
  （命名空间计数与隔离、超限旧数据可读可删、单条字节上限与更新拒绝、批成功与失败回滚、批长度 / 配额回滚与继续使用、
  doctor 批事务报告）、`tests/batch_graph.rs` 1 项（图概念 / 关系的批量创建、更新、级联删除、缺失目标与关系，
  依赖前面新增概念的关系在批内生效；批内后续关系失败时整个图与 Store 回滚；令牌作用域权限内图 batch 成功、越权整批拒绝且不落盘；
  重开后图状态与成功批一致）。`hub::poison_tests` 同时扩展到 `close` / `clear_all` / `write_batch`。
  后续补齐聚合字节上限时追加 `tests/quota_aggregate.rs` 4 项：跨知识 / Episode 共享计数与删除释放、更新在超限时拒绝
  并在释放额度后成功、检查点恢复与 `clear_all` 后重算、批内超限整体回滚并重载共享账本。
  再补齐运行时配额管理与观测时追加 `tests/quota_runtime.rs` 2 项（`set_quota_policy` 立即生效 / 用量与文件一致 /
  重新打开前不外写策略；非法 `Some(0)` 不改变当前策略），协议 crate 增加 1 项 v3 用例。

### 3.17 确认权、会话时效与门禁的补丁收口（0.8.1）

- **为什么是补丁**：0.8.0 的 `write` / `confirm` 权利模型与存储格式不变，但审计发现权利表只约束了专用
  `confirm_knowledge` 入口，请求字段、已建会话的生命周期与快照状态存在绕过。0.8.1 收紧行为而不改公开函数签名、
  JSON 字段、schema 或线协议版本；只依赖文档承诺却实际利用缺口的调用方需要按发布说明调整。
- **确认字段路径**：`MemorySession::remember` / `update_metadata` 在 `write` 授权之后，若
  `verified == true`、`provenance == user` 或归一前 `source.trim() == "user-confirmed"`，再调用
  `check(Confirm, 目标命名空间)`；`update_metadata` 根据更新请求的选项判断。`write_batch` 在原有逐项 `write` 预检中复用同一判断，
  因此缺 `confirm` 时在进核心事务前整批拒绝。普通未确认模型写入、标签 / 分类更新与仅把 `verified` 设为 `false` 不要求 Confirm；
  若同一请求仍声明 `provenance=user` 或 `source=user-confirmed`，确认字段检查照常生效。
- **会话时效**：`AccessStore::ensure_active` 以 token_id 读取当前能力记录；每次会话读取 / 写入先检查未撤销且未过期。
  失败使用既有 `PermissionDenied` 与 `denied` 审计（detail `revoked` / `expired`）。会话仍保存权利 / 命名空间快照供展示与过滤，
  但业务查询不再只信快照：`list*` 这类无 `Result` 的读取在失效后返回空，其余返回错误。
- **门禁位置**：`MemoryHub::ensure_usable` / `ensure_workspace_admission` 设为 crate 内可复用的同一检查；`MemorySession`
  的授权检查之后、调用 Store 之前执行。增长性方法额外检查高水位；删除只检查 usable。原有 `MemoryHub` 路径的门禁不变。
  `process_archival` / `archive_to_category` 先检查高水位；`full_cleanup` 的归档步骤继承该检查。`clear_context` 只在需要快照时
  在创建快照之前检查高水位；不需要快照的清空没有增长，不进入门槛。
- **更正的两记录预算**：`EpisodeStore::correct` 先在内存构造替代事件与更新后的旧事件，尚未写任一条时由
  `preflight_correction_quota` 检查两份记录各自的 `max_record_bytes`，并把共享账本从“原始旧记录字节”换算到
  “替代事件 + 更新后旧记录字节”；超限直接返回且不触碰文件、内存、账本。成功后第一次 upsert 只把替代事件计入账本，
  第二次更新旧事件时再次核算；测试覆盖合计上限恰好等于最终两份记录。旧版中断重试若已存在替代事件，只走第二条更新，
  保持原来的幂等恢复路径。
- **回归**：新增 `tests/session_boundaries.rs` 5 项覆盖确认字段与批次、真实时钟跨过截止时间、超限时受限会话各增长入口与删除、
  `clear_context` / 归档增长拒绝、单个 / 合计配额与恰好上限成功；`access::tests::existing_session_cannot_bypass_poisoned_hub`
  在单元测试中注入 poisoned 验证旧会话所有变更被拒、读取保留、重开恢复。测试总数从 261 增至 267。

### 3.18 协议 v7、作用域错误脱敏与门禁早退（0.8.2）

- **协议版本纠偏**：0.8.1 的确认字段权限使 0.8.0 下部分成功请求变为 `permission_denied`，属于可观察的语义变化。
  0.8.2 将 `PROTOCOL_VERSION` 提升为 7；命令 / 字段集合不变，v6 及更旧请求在业务执行前明确拒绝。
  这遵守 §3.15 “语义变化不能留在同一协议版本”的约定；核心包版本 0.8.2 与协议包 0.8.2 独立，schema 不变。
- **隐藏命名空间的作用域边界**：`MemorySession::check` 对范围外命名空间只返回通用 `PermissionDenied`，不把真实 namespace 拼入调用方
  可见正文；`AccessStore` 审计是宿主侧旁路，仍记录真实目标用于追责。`list*` 继续按授权集合过滤，`hidden` 仍只给计数。
- **全局 ID 归属预检**：知识 / Episode 的 ID、Episode `caused_by`、概念 ID / 关系端点在核心写前检查是否由另一命名空间占用；
  其中 Episode / `caused_by` 使用核心相同的 `trim` 规范化，空白不能绕过预检。
  若该所有者不在令牌命名空间集合内，`MemorySession` 通过 `check` 返回脱敏 `PermissionDenied`（并记 `namespace_not_granted` 审计），
  而不是把核心的 `InvalidInput`（概念 / 关系文本甚至会含隐藏 namespace）冒泡。范围外 `remove*` / `unrelate` 对已存在目标同样走通用拒绝；
  `remember`、`update_metadata`、Episode 记录 / 更正、图写入 / 关系与 `write_batch` 的 Remember / RecordEpisode / UpsertConcept / Relate
  预检均覆盖。另一命名空间若已在授权集合内，调用方本就可读，仍保留正常 `InvalidInput` 诊断；批次在写盘前整批拒绝。
- **向量维度错误去标识化**：`validate_vector_dimension_except` 仍扫描全局已加载文档并要求同一向量空间，但错误只含**请求向量维度**，
  不再拼接已有 `doc_id` 或已有维度。该统一错误文本用于检索、写入与更新，避免错误正文直接泄露身份；全局维度是否被接受仍可观察，
  调用方仍可能推断存在某个维度的向量，本版不宣称消除该共享空间的侧信道。
- **poisoned 先于目标查询**：`MemorySession::ensure_mutation_usable` 把 `ensure_active` 与 `ensure_usable` 放到每个变更方法入口；
  poisoned 时 `confirm` / 更新 / 强化 / 删除 / Episode / 图操作的缺失目标也返回 `Io`，不会先 `NotFound` 或成功 `removed:false`。
  只读路径仍按原语义用于诊断；增长高水位仍在授权 / 业务检查后、Store 前执行。
- **批事务入口准入只检查一次**：`MemoryHub::write_batch` 在 `BatchTransaction::prepare` 前做一次高水位检查；准备成功后通过句柄内的
  `workspace_admission_deferred` 作用域让批内嵌套的 `remember` / graph 等公共方法跳过同一 workspace 准入，仍执行 `QuotaPolicy`、
  命名空间 / 冲突 / 因果与其它校验。作用域在逐项执行结束时复位，之后独立增长写重新测量；纯删除批仍无需准入。
  这样入口低于门槛但备份副本使实际占用跨线的批能按承诺完成，而非被自身备份二次拒绝。
- **staging 补偿失败隔离**：`MemoryHub::stage` 先追加 staging，再写上下文；上下文失败会 `rollback_last` 尝试截断。若补偿也失败，
  现在用 `poison` 设置 hub 隔离并返回组合 `Io`；后续变更（含旧会话）被 `ensure_usable` 拒绝直到 drop 重开。未进入上下文的行不会
  在重开时被自动猜测删除，保留供诊断 / 显式清理；补偿成功的普通上下文失败仍只返回原错误、不 poisoned。
- **回归与验证**：新增 `hub::poison_tests::failed_staging_compensation_poisons_hub`、批备份跨线准入测试，以及隐藏 doc / episode /
  概念 / 关系 / `caused_by` / 向量维度错误脱敏测试；poisoned 旧会话单测增加所有变更早退分支，协议 scoped 测试扩展 v7、
  确认字段、跨 ID 与向量错误断言。0.8.2 发布时为 270 项：62 单元、184 core 集成、10 协议集成、2 FFI、12 文档测试。

### 3.19 预算受限的跨层证据回忆（0.9.0）

- **为什么是组合层而不是新 Store**：此前四路检索各自返回通道内分数，`ContextWindow` 只维护有上界的近期消息；如何跨层去重、
  比较、选择并装进模型上下文完全由宿主决定。0.9.0 提供确定性的选择原语 `recall_evidence`，不新增持久化、schema、模型调用或后台任务。
  它仍把推理 / 摘要 / reranker / 真实 tokenizer 留给宿主，核心只负责可复算、可审计的证据组织。
- **候选与评分**：整条 Knowledge 按指定 `mode`、可选外部向量取候选；Passage 独立使用 BM25 固定窗口；Episode 默认只取 Active；
  GraphKnowledge 复用 `associate_scoped` 的到达概念、最终知识与最佳路径。每个来源原始分除以本来源本次最高原始分，再统一混合
  relevance / importance / trust / confidence / recency；trust 与 confidence 缺省 / Episode 固定中性 0.5，逻辑时间新鲜度只在
  同时有 now、半衰期、锚点时计算。权重可选但归一化，总分在 `[0,1]`，不是概率，不把跨通道原始 BM25 当同一量纲。
- **确定性与预算**：按总分、来源优先级、ID、偏移、正文破同分后单趟贪心。每条代价为 `estimate_tokens(text)`，元数据不计；
  同一文档在整条知识、图关联、passage 之间只取一个最佳粒度，同 Episode 只取一次。大项装不下不占同文档名额也不终止扫描，
  较小 passage / 后续小项可以入选。`used_tokens <= token_budget` 是硬不变量；不承诺 0/1 背包最优，也不做语义截短。
  未选原因按 duplicates / limit / budget 互斥穷尽计数，避免悄悄丢候选。
- **解释与权限**：每条带稳定引用（知识 / Episode 或文档 + UTF-8 passage 字节区间）、原始 / 归一化信号与总分、来源 / 阈值理由、
  图命中的概念与路径。`MemorySession::recall_evidence` 先检查会话有效性及显式命名空间的 read，未指定命名空间时把可读集合传给
  四路检索与图遍历，过滤发生在返回正文之前；不返回 hidden 计数。协议 `recall_evidence` 只读且通过同一核心 / 权限实现。
- **范围**：Passage 仍是词面固定窗口，不是语义 chunk；没有 query 改写、多轮召回、学习型重排、模型摘要、自动巩固或自动强化。
  整条知识或 Episode 超预算时不会截短；可通过 `include_passages` 接受已有的匹配窗口候选，没有匹配窗口时可为空。
  `now` / 半衰期是调用方定义逻辑时钟，不读墙钟。
- **回归**：`tests/evidence_recall.rs` 6 项覆盖四层解释 / 分数、撤回 Episode 不入选、超大知识让位给精确 passage 偏移、
  确定性贪心与硬预算、受限命名空间隔离与显式越权拒绝、非法输入 / 零结果 / 不写盘、所有通道标签过滤；
  `tests/cli_evidence.rs` 2 项覆盖 JSON / 人类输出、预算与令牌；协议第 11 个集成测试覆盖 v8 全权 / 受限 / 越权 / 非法预算。
  0.9.0 发布时为 279 项：62 单元、192 core 集成、11 协议集成、2 FFI、12 文档测试。

### 3.20 派生记忆证据审计与显式隔离（0.10.0）

- **问题**：Episode 的撤回 / 更正是事实性退场，但显式巩固出的知识是独立记录，仍保留指向旧事件的 `Evidence{kind:"episode"}`。
  0.9.0 的证据回忆会继续看到这些 Active 知识；若自动级联改写或删除知识，会越过确认 / 证据治理边界。0.10.0 选择显式闭环：
  只读审计指出受影响项，由宿主决定是否软归档隔离，不新增 Store 或字段。
- **审计契约**：`audit_derived_memory` 扫描全部知识（含归档），只沿 kind 精确等于 `episode` 的既有引用查找 Episode；
  Active 计数，Retracted / Superseded（带 `superseded_by`）/ Missing（含空白悬空引用）进入去重排序的问题列表。
  混合证据只要有一个失效引用就进入 affected，但保留全部引用。引用数量统计包含重复与有效项；非 Episode 证据不参与。
  审计不写盘、不改状态，也不证明正文真假；Active 仅是证据链状态。
- **隔离契约**：`quarantine_invalid_derived_memory` 重新审计，只对仍 Active 的 affected 文档调用 Store 内部方法：
  `status=Archived`、`revision+1`、追加 `derived_evidence_invalidated`，其余字段与完整证据链不动。报告动作前 audit、实际处理的
  `quarantined` 与原先已归档的 `already_archived`；重复调用幂等。软归档后默认检索与证据回忆不再返回，可用既有 activate 恢复，
  但恢复不修补证据，下次审计仍命中。逐文档原子写不是跨文档事务，失败后重试会跳过已完成项；没有自动传播或级联删除。
- **权限与接口**：审计看全部命名空间，隔离改知识状态，二者仅宿主全权。CLI `derived audit|quarantine` 与协议 v9 两个无参数命令
  都拒绝能力令牌 / 受限 `ScopedEngineMemory`。协议旧 v1–v8 拒绝，磁盘 schema 仍 6、零新字段。
- **验证**：新增 core 3 项覆盖撤回后只读审计 / 幂等隔离 / 恢复仍命中、更正后 Superseded 和替代事件、缺失与混合证据 / 非 Episode 引用；
  CLI 2 项与协议第 12 个集成测试覆盖 JSON / 人类输出、幂等与权限。workspace 当前 285 项：62 单元、197 core 集成、12 协议集成、
  2 FFI、12 文档测试。仍不包含主张级时间区间、自动巩固 / 遗忘、完整擦除语义或质量基准。

## 4. 不变量

1. 同一 workspace 同时只有一个 `MemoryHub`；锁在 drop 时释放。各上层 Store 的构造器是 crate 内部可见，
   外部只能通过 `MemoryHub` 访问；删除快照、清空等写方法都要求 `&mut self`。
2. `context.current_tokens == sum(entry.tokens)` 且 `<= max_tokens`（恢复超大历史快照后的下一次 add 前例外）。
3. 每次 staging `append` 成功才推进 `entry_index`；`dedup_id` 在 workspace 搬迁后不变。
4. 归档对 `(category, dedup_id)` 幂等：重复 `process_archival` 不新增 `ARCHIVE_ENTRY`。
5. 知识文档的 `doc_id` 与文件名解耦；`changes` 只追加；覆盖 / 确认会让 `revision` 严格递增。
6. 任何 `needs_confirmation` 返回都不修改磁盘。
7. 决策审查的 `audit.advisory_only == true`，结论只由结构字段决定。
8. 所有 `snapshot_id` / `doc_id` 等不受信任字符串都不能逃出各自目录（`safe_stem` / `hashed_stem` /
   `is_safe_snapshot_id`）。
9. 空文本、空分类、非法枚举、越界 confidence、空或非有限向量、维度不一致的查询向量等一律
   `MemoryError::InvalidInput` / `Config`，不静默降级。
10. `default` 命名空间总是已注册；知识文档的 `namespace` 非空合法；命名空间只增不删；`clear_all` 不清 `access/`。
11. `doc_id` 全 workspace 唯一且不跨命名空间复用；冲突闸门只在“同命名空间 + 同分类”内生效。
12. 建立原生 `MemorySession` 时核验令牌（格式 / 摘要 / 撤销 / 过期）并捕获权利 / 命名空间快照；之后每次读取与写入都重新检查当前能力记录，
    已过期 / 撤销时返回 `PermissionDenied` 并记拒绝审计；无 `Result` 的列表返回空。仍有效时核验快照权利（含蕴含），
    越权不改磁盘。`ScopedEngineMemory` 每条命令重建会话，保持相同的当前状态检查。`hidden` 只给数量、不带正文。
    会话写 `verified=true`、`provenance=user` 或 `source=user-confirmed` 还须具备 `confirm`；仅 `write` 不能借字段绕过。
    范围外目标的错误正文不包含隐藏命名空间名；全局 ID / 因果 / 图引用冲突若由隐藏命名空间占用，按脱敏 `PermissionDenied` 拒绝；
    poisoned 的所有变更入口在查目标之前失败（不是 `NotFound` / `removed:false`）。
13. secret 明文只出现在 `GrantedCapability.token` 一次；磁盘（`capabilities.json`）、`list_capabilities`、
    审计与日志都不包含 secret；`doctor` 对 `access/` 的校验与 `open` 共用 `validate()`。
14. 磁盘 schema 版本单调升级：打开旧 schema 会写回当前 `SCHEMA_VERSION`（v6）；遇到更高版本的 workspace 拒绝打开。
15. 生命周期只软归档、不删除：`sweep_lifecycle(apply=false)` 不改盘 / 内存；`apply=true` 只改 `status / revision / updated_at / changes`，
    `importance` 原值与正文保留；`pinned` 跳过自动归档；归档后默认检索不返回，`include_archived(true)` 可查；
    没有锚点不衰减、TTL 不生效；`reinforce` 不倒退逻辑时钟；已归档的再次 sweep 不重复处理。
16. 使用反馈（`reinforce`）按**文档所在命名空间**记账：`MemorySession` 需要该命名空间的 `write`，越权不改文档并记 denied 审计。
17. Episode 只追加：已存在 `episode_id` 的记录不可覆盖；`caused_by` 只引用同命名空间里已存在的事件；`Episode.evidence()` 的
    `kind=episode + reference` 是巩固幂等 / 证据关联的唯一依据（`at` 不同不影响判重）。
18. 撤回 / 更正只追加审计字段、不修改旧 `summary` 等原始内容；`retract` 同原因幂等、`correct` 同参数幂等（包含替代已写、旧未标记的重试窗口）；
    已撤回 / 已更正的事件不参与默认检索与自动巩固；替代事件强制留在旧事件命名空间。
19. Episode 的每个 `MemorySession` 操作按事件自身的 `namespace` 检查权利（写需 `write`，读需 `read`）；`hidden` 只给数量、不泄露正文；
    批量巩固 / 生命周期清扫只是宿主 `MemoryHub` 能力。
20. 概念 ID 全 workspace 唯一且不能跨命名空间移动；关系两端必须同命名空间且不能自环；`relation_id` 由 `(namespace, from, kind, to)` 唯一派生，
    同三元组只更新 weight / note；删除概念级联删除关系，但知识的概念引用不改写。
21. 图文件必须整体合法（格式 / 版本 / 键 / 派生 ID / 端点）才能打开；写入先克隆状态、写盘成功后才替换内存；`clear_all` 把 `graph` 纳入同一事务。
22. 概念引用只在“已到达且与文档同命名空间”时计入知识分数；最终知识必须满足命名空间范围与 `include_archived` 生命周期过滤；
    `associate` 的 `top_k` 只截断知识，路径始终带 seed → 概念的最佳路径与跳数。
23. 会话的图操作按概念 / 关系自身 namespace 核验 `read` / `write`；`associate` 只能在令牌可读命名空间内播种 / 遍历 / 返回知识，
    范围外显式种子与不存在相同（`NotFound`）；不返回 hidden 计数。
24. 全量检查点是不可变完整副本；manifest 中每个文件先验大小与 SHA-256 才可安装；只允许固定业务路径之下的普通相对路径，
    拒绝符号链接逃逸。检查点不包含 `access/`、`meta.json` 与锁，恢复不回滚保护域。
25. 每个检查点只属于创建时的分支，父指针指向该分支上一头；恢复 `branch=None` 把目标分支头回退到目标，
    `branch=Some(new)` 只创建新分支，其它分支的检查点与头不动。分支头与被父链引用的检查点不可删除。
26. 恢复默认先保存当前状态；只有全部新 Store 构建、计划注册表写盘、事务 `committed` 都成功后，才替换内存视图。
    回滚失败时 hub 必须 poisoned；重新打开时 `preparing` 恢复旧状态、`committed` 保留新状态。
27. 协议（当前 v9）的每个 JSON 请求必须带当前整数 `protocol_version`；不兼容版本在执行业务命令前拒绝。
    编码器的响应形状互斥；`parse_envelope` 检查版本、布尔 `ok` 与 `result/error` 的非 null 约束并解析错误，但容忍相反载荷的
    显式 null、额外顶层字段且不校验 `result.kind`，不是完整的严格响应校验器。未知请求参数字段当前被忽略。
28. 协议错误码是稳定的 snake_case 值；`message` 不稳定。核心业务结果（`needs_confirmation` / `deleted:false` 等）
    不伪装成错误。坏请求不得 panic，也不得产生部分写入。
29. 依赖方向固定为 `agfm-core-protocol → agfm-core`；根包不依赖协议 crate，协议不拥有 Store、不新增磁盘格式。
    协议包版本、`PROTOCOL_VERSION`、核心包版本与磁盘 `SCHEMA_VERSION` 各自独立。
30. `EngineMemory` 是宿主全权入口，不是安全沙箱；仅持令牌时使用 `ScopedEngineMemory`，它不暴露 `MemoryHub`，
    只开放核心 `MemorySession` 已授权的知识与 Episode 单条命令及逐项预检的 `write_batch`（v6 起图操作仅经该批次），管理命令一律拒绝。
二者本身都不声称 C ABI / 线程安全 / 完整 API 覆盖，均不是操作系统沙箱或进程隔离；可选的 `agfm-core-ffi`
只是薄 C ABI 包装，不改变这些边界。
31. 单条 Store upsert 在写该条前检查：新知识 / Episode 的命名空间计数、单条与知识 + Episode 合计持久化 JSON 字节；
    批量操作数在准备前检查；超限返回 `MemoryError::QuotaExceeded` 且该条写入不改写磁盘 / 内存。默认 `QuotaPolicy` 全为 `None`，
    `Some(0)` 是非法配置。`correct_episode` 在首写前预检两份最终记录的单条与合计字节；配额拒绝不留下替代事件或旧事件的部分变更。
    磁盘 I/O 失败 / 中断仍按幂等的更正重试与恢复契约处理。
    外部向量维度不匹配只报告请求维度，不泄露已有文档 ID / 现有维度；全局单向量空间仍强制。
32. 配额不回写历史：已有超限 workspace 仍可打开、读取、检索、导出和删除；只有产生新记录或更新后的大小超限的写入会被拒绝。
    配额只覆盖知识 / Episode，不等于全局磁盘 / 速率 / 租户配额。
33. `write_batch`（知识 / Episode / 概念关系图写入与删除）的全部成功结果只在整批提交后返回；任一失败会尝试恢复
    `knowledge/`、`episodes/` 与 `graph/` 及这三个 Store。回滚与重建成功时不留下部分写入或删除；任一步失败则 poisoned，
    必须 drop 后重开恢复，不能视为已原子回滚。成功后的结果和最终持久状态与逐次执行
    通过核心校验的同一批操作一致。令牌作用域批次覆盖知识、Episode 与概念图，仍须逐项通过命名空间 `write` 预检。
    批入口只检查一次 workspace 高水位；备份副本与批内嵌套写不复测同一门槛，`QuotaPolicy` 仍逐项检查，批后独立增长写重新准入。
34. `.agfm-batch-tx` 的 `preparing` 事务在下次 `open` 加载 Store 前恢复批前状态，`committed` 保留批后状态并清备份；
    `doctor` 报告残留。回滚 / 重建失败必须 poisoned；poisoned 时 `close()` 也拒绝，必须 drop 后重新 open。
35. 协议 v2 在 v1 的 18 个命令上增加 `write_batch` 与 `quota_exceeded`（19 个）；v3 再增加 `get_quota` 与
    `set_quota_policy`（21 个）并提升 `PROTOCOL_VERSION` 到 3；v4 再增加 `get_workspace_usage`（22 个）并提升到 4；
    v5 为 `write_batch` 增加知识 / Episode 删除操作并提升到 5；v6 再为 `write_batch` 增加概念图操作，并为检索增加
    `required_tags` 与可选 passage 字段 / 响应，提升到 6（命令数仍 22）；v7 不新增字段 / 命令，正式纳入确认字段权限收紧与
    隐藏命名空间错误边界，提升到 7（命令数仍 22）；v8 增加只读 `recall_evidence` / `evidence_recalled`，提升到 8（共 23 个命令）；
    v9 增加宿主管理 `audit_derived_memory` / `quarantine_invalid_derived_memory` 与对应结果，提升到 9（共 25 个命令）；v1–v8 请求被拒绝。
    协议句柄用 `open_with_config` 打开时同样执行核心配置中的配额。
36. 聚合字节账本的 `used` 必须等于当前知识 + Episode 已加载记录的规范持久化字节总和：upsert 写入成功后才提交差值，
    删除释放；`clear_all` 归零，检查点恢复、批量回滚 / Store 重载与内部 `load` 后重新计算。该上限不是全局磁盘配额。
37. 运行时 `set_quota_policy` 必须先校验（非法策略不改变当前策略 / Store 限额 / 账本 / 配置），成功后才整体替换限额并
    按当前记录重建共享账本；不重写 / 删除记录、不写 `meta.json`；默认不持久化，重开以 `Config.quotas` 为准。`quota_usage`
    的计数与字节、聚合账本和写侧检查必须是同一口径。
38. `workspace_usage().total_bytes` 必须等于 `by_area` 所有值之和，也等于对 workspace 常规文件的一次独立递归扫描；
    `by_area` 固定含 13 个区域键。检查点副本、事务残留、日志与 `other` 未归类文件都计入；
    符号链接 / 非常规文件不计入；这只是观测，不是全局磁盘配额，也不得因超限拒绝写入。
39. 启用 `Config.persist_quota_policy` 时，策略文件只由 `set_quota_policy` 在通过校验并完成字节计算后原子写入，
    写成功才更新内存；打开时合法文件优先于 `Config.quotas`，损坏文件拒绝打开。未启用时该文件被忽略且不得被创建 / 改写；
    文件归 `workspace_usage().by_area["metadata"]`，不属于检查点 / `clear_all` 业务状态。
40. `recall_evidence` 必须只读、确定、不调用模型，`used_tokens = Σ item.token_estimate` 且不超过 `token_budget`；
    同文档只选一个粒度、同 Episode 只选一次，未选候选的 budget / limit / duplicate 计数互斥穷尽。
    引用必须能定位到实际知识 / Episode，passage 字节区间必须与其原文一致。受限回忆的每个候选、正文、引用与图路径须属于
    令牌可读命名空间；显式越权先拒绝并审计。评分信号与理由阈值稳定、可由 `EvidencePack.weights` 与每条 `score` 复算。
41. `audit_derived_memory` 只看 `kind=="episode"` 的引用，区分 Active 与 Retracted / Superseded / Missing，并必须只读；
    `quarantine_invalid_derived_memory` 必须重新审计，只归档当时仍 Active 的受影响文档，保留正文 / 全部证据 / verified /
    confidence 等字段，只改 status、revision 与 changes。重复调用不得重复递增 revision；报告 audit 必为动作前快照。
    两者是宿主管理操作，不能经能力令牌的执行入口放宽权限；不自动重写、级联删除或宣称审计证明正文真假。

## 5. 借鉴自 DSH 插件 vs 刻意不搬

| 主题 | 插件里的形态 | Rust 版的处理 |
|---|---|---|
| 模型自述默认未确认 | provenance / verified / 面板确认 | 完整保留，成为知识卡片字段与 trust 权重 |
| 冲突 / 更新闸门 | 相似度 + 数值 / URL / 开关变化检测、conflicts 审计 | 同分类 Jaccard + 显式 doc_id 覆盖确认；0.8.0 在冲突结果附带数值 / URL / 开关 / 命名属性（key=value）差异提示（词面启发式，不改闸门）；被拦下的写入不写审计队列（返回给调用方） |
| 决策审查 | 长度比例 → 结构化 reversible / recoverable_via | 直接采用结构闸门；未加“用户明确授权”等绕过口子 |
| RRF 融合 | BM25 + 向量 + 时间序通道 | 只保留 BM25 + 向量两通道；时间序 / 追问补词等对话特性不做 |
| 长文档切块、渐进披露、缓存 | 为万级知识库优化 | v0.1 全量内存索引 + 摘要片段；0.8.0 增加固定字符窗口 passage BM25 Rust API / CLI（独立 `passage` 与 `recall --passages`）/ 协议可选响应、passage 独立 LRU 与有界的知识 / Episode 检索、图关联结果 LRU（`search_cache_entries`），并可显式预构建持久化窗口词频索引（跨进程只读复用，激活后随知识写删自动维护单篇）；仍无语义分块 / 向量 chunk index / 渐进披露 |
| 重要性 + TTL + 使用追踪 | 插件面板 / 自动流程驱动 | 0.3.0 以通用形式吸收：显式 `importance / ttl / pinned`、逻辑时钟 `sweep_lifecycle` 预览 / 应用、`reinforce` 使用反馈按文档命名空间记账；不做插件面板、自动调度或按重要度自动缩放 TTL |
| 知识关系图 | 概念 + 类型化关系 + 多跳 | 0.5.0 以通用形式吸收：概念节点 + 有类型 / 权重边 + 知识 `concepts` 引用 + 有界多跳联想（带路径解释）；不预置游戏关系的 8 种领域枚举，kind 由宿主定义；见 §3.13 |
| 对话隔离 / 共享 / ACL | 插件按对话授权、单向开放、共享层、未授权数量提示 | 0.2.0 以通用形式吸收：命名空间 + 能力令牌（read / write / confirm）+ 审计 + `hidden` 计数；不做 DSH 的会话 / 面板授权 |
| 面板 / MCP / HTTP / SQLite / 本地模型 / 同步 / 修复 | DSH 平台能力 | 全部不做 |
| 细节经验 | 大小写文件名冲突、索引去重、标签 / 分类入索引、内容归一化、删除不留幽灵命中、路径脱敏、原子写、锁、体检、“模型自述”测试 | 全部吸收并写入测试 |
| 游戏线的“scope / holder 只是宿主声明的标签，不是权限” | LIMITATIONS 第 7 条与“后续可做”把真正的身份认证 / ACL 列为未完成 | 0.2.0 把“声明标签”升级为被检查的能力：命名空间 + 令牌 + 默认拒绝 + fail-closed；仍是句柄不是身份认证 |
| 游戏线的格式门槛 / 有界状态 / 恢复隔离 | 新持久字段升 `SCHEMA_VERSION`；32 MiB 上限；回滚失败 poisoned | 0.2.0 吸收 schema v2 与 fail-closed 校验；0.6.0 的检查点恢复事务引入 poisoned 保护；0.8.0 加入知识 / Episode 写侧配额、`write_batch` 有限批事务，并补齐 poisoned 的 `close` 检查 |

**刻意不搬的完整列表**：DSH 面板与工具 schema、用户画像层、技能库、MCP / HTTP 服务、NAS / Git 同步、
SQLite 镜像与 SQL 查询、本地 llama.cpp 引擎、DSH 会话日志修复、自动注入与上下文续接包。
这些形态只对 DSH 宿主成立；本项目提供宿主无关的记忆内核。0.2.0 起的保护域只覆盖知识层（0.4.0 / 0.5.0 再扩到
Episode 与概念图；0.6 的检查点不恢复 `access/`），其它层仍是宿主私有的工作记忆；它不是用户身份认证系统，也没有多租户服务端。

## 6. 测试策略

当前 workspace 共 **285** 项测试：core 269 项（62 单元 + 197 集成 + 10 文档测试）、protocol 14 项
（12 集成 + 2 文档测试）、FFI 2 项集成测试。`cargo test --workspace` 已运行 12 项文档测试，单跑 `--doc` 是在重跑同一批，不能另相加。

- 单元测试贴着实现（62）：分词 / NFKC / 向量 / 余弦 / Jaccard / 摘要；`safe_stem` / `hashed_stem` / `dedup_id` /
   `estimate_tokens`；原子写、换行修复；staging 滚动与恢复（用注入的时间 `append_at` 验证跨小时）；上下文
  截断与旧格式；枚举 ↔ 字符串；trust 权重；审计统计；`clear_all` 未提交回滚与已提交清理恢复。
- 集成测试只走公共 API（192）：每个子场景一个临时 workspace；重现原型修复过的所有问题，并覆盖新增的
  provenance / 冲突闸门 / 结构化决策 / 报告与退出码；`tests/regressions.rs` 用“把目标路径换成目录”
  等可移植方式注入保存 / 删除 / 日志追加失败，验证内存回滚、staging 补偿、坏行阻断清理、UTF-8 截断恢复、
  行为 pending 在两种中断窗口后的恢复、只读 doctor、向量维度校验、摘要规范化与快照排序 / 损坏候选处理；
  还包括清空失败时自动快照回滚、同批重复 dedup 只归档一次、决策 ID 的 64 位格式检查、元数据更新 API 的
  设置 / 清空 / 无变化 / 非法输入、CLI `knowledge update`、活跃写者下独立 doctor 的 busy 状态，
  以及旧 workspace 标识仍可读写且体检健康。
- 访问控制（0.2.0 新增 `tests/access_control.rs` 13 项 + `tests/cli_access.rs` 1 项；0.8.0 为批量会话补 1 项）：命名空间校验 / 持久化 / 计数、
  跨命名空间冲突隔离与 `doc_id` 全局唯一、权利分离与蕴含、令牌校验 / 撤销 / 过期 / 篡改、重开保留与 secret 不落盘、
  审计、`clear_all` 保留保护配置、doctor 的 `access` 层与 fail-closed、v1 → v2 迁移、CLI 的 namespace / capability /
  `--token` / `--namespace` / `hidden` JSON；`MemorySession::write_batch` 的权限内批写 / 批删、缺失目标
  `removed:false`、越权批次在写盘前整体 `permission_denied`（第一项允许也不得落盘）与越权命名空间批写拒绝。
- 共同底座回灌（0.2.1 新增 `tests/shared_core_regressions.rs` 12 项 + `util` / `staging` 单元 4 项）：损坏 / 错绑 / 碰撞文件拒绝覆盖、
  确认覆盖改自己的向量维度、检索选项先校验、超限上下文规范化、证据合并、doctor 的 ID↔文件名绑定与事务目录、只读锁文件、
  长文件名有界、快照绝对时间排序、改分类相似闸门。详见 [`SHARED_CORE.md`](SHARED_CORE.md)。
- 检索语料统计缓存与倒排候选（0.8.0；新增 1 项单元测试）：`knowledge::tests::corpus_stats_stay_in_sync_across_index_updates`——
  写入、替换同一 doc_id、删除、重载与 `clear_all` 后，缓存的 `document_frequency` / `total_index_len` / `postings`
  与实际 `index` 逐一相等；替换 / 删除 / 清空必须移除旧 token 计数与 posting，BM25 分值与排序口径不变。
  外部向量倒排另由 `external_vector_postings_accumulate_exact_cosine_and_stay_in_sync` 与
  `external_vector_candidates_preserve_hybrid_union_and_hidden_count` 核对：只保存非零维度、更新 / 删除 / 清空同步、
  与原余弦 f64 bit 相同、Hybrid 保留 BM25-only 命中、可见性与 hidden 计数不变，正交查询没有候选。
- 生命周期与回收（0.3.0；新增 18 项）：`tests/lifecycle.rs` 12 项、`tests/cli_lifecycle.rs` 2 项、`lifecycle` 单元 4 项——
  旧文档 / schema 缺省与 v2→v3 升级、importance / ttl 校验、衰减步数与封顶、预览不改盘 / 应用软归档不删除 / 重复应用幂等、
  阈值与 0 关闭、pinned 跳过自动但允许手动、TTL 到期与强化续期、强化 +1 / 封顶 / 拒绝锚点倒退、
  元数据更新（importance / pinned / archive / activate / ttl / clear_ttl）、报告带命名空间、
  令牌强化按文档命名空间记账（越权拒绝并审计）、确认覆盖按请求重置生命周期并复活、doctor 报告越界字段、
  `lifecycle` / `knowledge reinforce` / `--include-archived` 的 CLI 端到端。
- 通用事件记忆（0.4.0；新增 13 项）：`tests/episode.rs` 11 项 + `tests/cli_episode.rs` 2 项——事件字段 / 规范化 /
  重复 ID 拒绝覆盖 / 因果约束 / 角色；`EpisodeSearchOptions` 全过滤与空查询浏览；撤回幂等、默认隐藏与 `include_withdrawn`；
  更正的双向指针、保留旧原文、强制同命名空间、链式更正、相同参数幂等与中断后重试；显式巩固的证据幂等 / 同文复用 /
 冲突只报告不确认 / 策略过滤与 `max_items` / `remember_from_episode` 约束；持久化 / `clear_all` / schema 升级 / doctor；
  受限会话与 hidden / 越权 / 审计；`episode` CLI 全流程与令牌边界。
- 概念关系图（0.5.0；新增 9 项）：`tests/graph.rs` 7 项 + `tests/cli_graph.rs` 2 项——概念 CRUD / 命名空间 / 别名 / 跨命名空间同 ID 拒绝 /
  删除级联；关系校验 / 更新 / 方向 / 精确删除；知识与概念引用（remember / update / clear / 确认覆盖重置）；加权多跳分数与路径 /
  `max_hops` / `min_score` / kind 过滤 / 显式与文本种子；最终知识的命名空间 / 生命周期 / 同命名空间概念引用 / 排序 / `top_k`；
  会话可见性与写权限 / 跨命名空间边拒绝 / 审计；持久化 / schema 5 / `clear_all` / doctor / fail-closed；`graph` CLI 与令牌边界。
- 全量记忆检查点（0.6.0；新增 13 项）：`tests/memory_checkpoints.rs` 7 项 + `tests/cli_checkpoint.rs` 2 项 +
  `checkpoint` 单元 3 项 + `hub::poison_tests` 1 项——全层恢复（含 graph）与内存索引重建、默认自动保护检查点、
  分支独立与切换 / 分支头 / 父链删除保护、损坏副本只报 doctor 不部分恢复、损坏 manifest 不阻塞 open、
  空 / 有效分支参数与目标校验、`clear_all` 清理检查点并回到空 main、`access/` 不进入检查点、
  schema 5→6、prepare / committed 中断事务恢复、非 UTF-8 manifest 路径无损往返、poisoned hub 拒绝变更直到重开、CLI 端到端。
- 宿主命令协议（0.7.0 发布 v1；0.8.0 发布 v6，协议 crate 10 项）：独立 crate `protocol/tests/protocol.rs` 的 10 个集成测试——
  类型化与 JSON 入口共用契约、22 个命令中的完整闭环（写入 / 检索 / 上下文 / 检查点分支恢复 / 重开）、
  坏 JSON / 缺失或错误版本 / 未知命令 / 语义错误返回稳定 code 且不产生部分写入、
  `parse_envelope` 拒绝伪造响应、规范编码与 workspace 独占锁归属、v2 `write_batch` 成功 / 失败回滚、`quota_exceeded`
  与旧版本请求被拒绝、v3 `get_quota` / `set_quota_policy` 的策略与用量回读、运行时限额和非法策略不生效，
  v4 `get_workspace_usage` 的初始占用、13 个区域、写入 / 检查点后的增长，以及 v4 请求被拒绝，
  v5 `write_batch` 的 `remove_knowledge` / `remove_episode`、缺失 ID `removed:false`、先删后失败整批恢复与 v4 拒绝，
   v6 `write_batch` 的概念图 upsert / relate / 级联删除、缺失目标 `removed:false` 与同批依赖关系，
  以及 `ScopedEngineMemory` 的权限内读写、越权命名空间 / 文档拒绝、隐藏命中不泄露、权限内知识 / Episode / 概念图
  `write_batch` 与越权批次预检不产生部分写入、宿主管理命令拒绝。
- 可选 C ABI 预览（0.8.0 随源码提供，`publish = false`；FFI crate 2 项集成测试）：`protocol/ffi/tests/c_abi.rs` 直接调用导出符号——
  全权句柄验证协议版本、`status`、非法 JSON、空句柄 JSON 错误、同一 workspace 第二句柄打开失败并给出错误字符串、
  空路径 / 空指针释放；受限句柄验证读令牌下 `list_knowledge` 成功、`status` 返回 `permission_denied`、
  坏令牌打开失败并释放错误字符串。另有 `protocol/ffi/tests/c_abi_smoke.py` 用 Python `ctypes` 从 Windows
  真实 DLL 验证版本、`status` JSON / `out_len` / NUL、空句柄、忙锁错误串与坏令牌（不计入 Rust 测试数）。
- 配额 / 批事务 / poisoned（0.8.0；新增 11 项）：`quota` 单元 1 + `batch` 单元 3 + `tests/quota_batch.rs` 6 + `tests/batch_graph.rs` 1——
  每命名空间知识 / Episode 计数与隔离、达标后更新仍可用、超限旧数据可读可删、单条持久化字节上限与更新拒绝、
  批成功结果与失败整批回滚（含批内配额失败）、`max_batch_operations` 预检、回滚/重载后继续使用、preparing / committed
  批事务恢复、v1 旧清单只恢复旧两目标且保留 graph、概念 / 关系的批内创建 / 更新 / 级联删除 / 缺失目标 `removed:false`、
  依赖同批新增概念的关系生效、后续关系失败整批图与 Store 回滚、令牌作用域权限内图 batch 成功、越权图批次整批拒绝且不落盘、doctor 报告 `.agfm-batch-tx` 残留、
  poisoned 后 `close` / `clear_all` / `write_batch` 也被拒绝。
- 批量删除（0.8.0；新增 2 项）：`tests/batch_delete.rs` 2 项——在同一批内原子删除知识 / Episode、
  不存在返回 `removed:false` 且重开仍一致；先删除再遇非法写入时恢复已删除的两个 Store、后续项不执行，
  回滚后仍可正常删除；协议 v5 已把删除操作暴露为 `remove_knowledge` / `remove_episode`。
- 聚合状态字节上限（0.8.0；新增 4 项）：`tests/quota_aggregate.rs` 4 项——知识与 Episode 共享上限、
  已有超限状态可读可删与删除释放额度、更新增长拒绝与释放后成功、检查点恢复 / `clear_all` 重算账本、
  批内第二项超限时整批回滚并重建共享账本。
- 运行时配额管理与观测（0.8.0；新增 2 项 core + 1 项协议用例）：`tests/quota_runtime.rs` 2 项——
  运行中改限额 / 取消 / 再收紧且 `quota_usage` 与文件一致、不重写记录；全部 `Some(0)` 非法策略被拒绝且不改变
当前策略与用量；协议 v6 的 `get_quota` / `set_quota_policy`、非法策略和运行时批长度限制。
- workspace 实际占用观测（0.8.0；新增 2 项 core + 1 项协议用例 + 3 项 CLI 用例）：`tests/workspace_usage.rs` 2 项——各业务区域的
  `by_area` 与实际目录 / 文件大小一致、`total_bytes` 等于独立递归扫描与各区之和；`.agfm-*` 事务残留归
`transactions`、未知目录文件归 `other`，新增字节正确累积；协议 v6 的 `get_workspace_usage` 初始占用、13 个区域、
  写入 / 检查点后的增长，以及 v4 请求被拒绝；`tests/cli_usage.rs` 3 项——`agfm usage` 人类输出 1 行表头 + 13 个固定区域、
  `agfm usage --json` 的 `WorkspaceUsage` 字段与总计、宿主命令拒绝 `--token` 且不创建 workspace，
  以及 `doctor --json` / 人类输出在成功扫描时带同一占用、活跃写者 busy 时为 `null`。
- 配额策略可选持久化（0.8.0；新增 2 项）：`tests/quota_persistence.rs` 2 项——启用后
  `set_quota_policy` 写 `quota_policy.json`、重开时持久化策略优先于新 `Config.quotas`、默认关闭时忽略 / 不改文件；
  损坏文件 / 零限额文件被拒绝，合法 set 原子写盘后非法 set 不改内存也不改文件，`metadata` 区域包含该文件。
- CLI 端到端：通过 `CARGO_BIN_EXE_agfm` 真正起子进程，检查 JSON 输出 / 人类输出 / 退出码；
- 文档测试：`src/lib.rs` 的 crate 级最小例子保留可运行 doctest；另在 `#[cfg(doctest)]` 项上用
  `#[doc = include_str!(...)]` 嵌入真实的 README、`docs/OPERATIONS.md`、`docs/USAGE.md`（core 共 10 个文档测试），
  协议 crate 嵌入 `docs/PROTOCOL.md`（2 个），全部 Markdown Rust 代码块改为 `rust,no_run` 只编译不执行。
  `cargo test --doc` / `cargo test` 会编译这些真实示例，API 改名或字段变化不再只靠人工检查文档；
  `json` / `text` 等非 Rust 代码块不参与。示例仍不是端到端行为测试，语义由单元 / 集成测试负责。

- 0.8.1 安全 / 门禁回归：`tests/session_boundaries.rs` 5 项覆盖仅 Write 的 remember / update / batch 确认字段拒绝与
  write + confirm 成功、建立原生会话后真实越过 `expires_at`、受限会话超限时各增长入口拒绝而读取 / 删除可用、
  `clear_context` 自动快照与归档增长拒绝、`correct_episode` 单条 / 合计配额拒绝及恰好最终预算成功；
  `access::tests::existing_session_cannot_bypass_poisoned_hub` 1 项单元测试覆盖 poisoned 前旧会话的写 / 更新 / 删除拒绝。
  0.8.2 在同一集成文件追加「批入口只准入一次」与「隐藏命名空间 / 向量错误脱敏」2 项，并在 poisoned 单测中扩展所有早退分支。

## 7. 后续工作（开放问题）

版本顺序、每版的职责与来源映射统一维护在 [OS_DIRECTION §6](OS_DIRECTION.md)；本节只列尚未定案的设计问题：

1. **更强的冲突判定**：已补通用非布尔命名属性的差异提示（如 `默认端口 = 8080 → 9090`），但检测仍发生在
   Jaccard / 显式 ID 已触发确认之后，不按槽位触发或改写闸门；真正的结构 / 领域语义冲突判定仍未做。
2. **性能**：索引仍全量内存；全语料 df / total_len 已增量缓存，BM25 / 哈希向量候选已由 postings 缩小（0.8.0），
   并补了可重复的 2000 文档检索冒烟基准（`examples/retrieval_bench.rs`，见运行说明），另做过一次 10000 文档 /
   50 查询的查询延迟冒烟（建库观测约 200–360s，随主机负载变化；BM25 平均约 22–37ms）；外部向量已改为按维度
   倒排只累加共享非零维度并复用范数（精确余弦、稠密向量仍不是 ANN）；逐条 remember 的冲突闸门已用 canonical key、`body_tokens` 与最稀有前缀 `postings`
   去掉重复规范化 / 分词并收窄范围，但阈值 > 0 时仍逐候选比较集合，建库成本仍随语料增长；重复的知识 / Episode
   检索、passage 与图关联已有容量有界的 LRU，并有显式固定窗口 passage BM25 Rust API / CLI / 协议可选响应；passage
   已有独立的 `agfm passage` CLI、跨查询复用的进程内窗口分词索引，以及 `build_passage_index` 显式激活、
   随知识新增 / 改正文 / 删除自动维护的持久固定窗口词频索引；仍无语义分块 / 向量 chunk index，决策等其它层缓存 /
   十万级与稳定吞吐压测仍未做；0.9.0 的 `recall_evidence` 会组合多次既有检索 / 关联（各有缓存）并复制入选证据，尚无专门延迟 / 内存基准；
3. **平台**：主要面向 Windows，CI 跑 `windows-latest`（Rust 1.85.1）；本地以 Windows + Rust 1.100.1 验证 fmt / clippy / workspace 285 项测试 / demo；macOS 未验证。
4. **全局资源与事务残留**：写侧配额只覆盖知识 + Episode 的计数 / 字节 / 批长度；0.8.0 已加可选
   `workspace_admission_bytes` 高水位准入，在受检入口达到后拒绝增长性写入且不阻止删除 / 恢复，但允许单次写入跨线；
   0.8.1 已把受限会话单条增长写、自动快照与归档增长纳入检查。它仍不是全层精细字节账本，也没有绝不超线的硬上限 /
   配额预留或速率限制。`workspace_usage` 本身仍只读。
   `.agfm-*` 中断事务由下次 `open` 恢复、`doctor` 报告，
   也可用 `agfm recover` 显式打开恢复并重新体检；doctor 已报告残留年龄并按默认 3600 秒阈值标 `stale`
   （可传自定义阈值），但尚无定时的残留清理 / 自动告警投递策略。
5. **协议边界**：`ScopedEngineMemory` 开放知识与 Episode 单条命令、只读 `recall_evidence` 与 `write_batch`（v6 起可经批次操作概念图），
尚不支持其它层、概念图单条协议命令或管理只读命令；已有可选 `agfm-core-ffi` 薄 C ABI 预览（Windows 构建 / Rust 调用与 Python ctypes 真实 DLL 烟测，
未用真实 C 编译器联调），
 仍无独立进程隔离 / 操作系统级安全沙箱。
6. **记忆质量闭环**：0.9.0 补了把证据装进预算的选择层，但仍没有主张级时间语义、自动巩固 / 遗忘、检索后反馈学习或成体系的
   长期记忆质量评估（过时事实复用、更正后复发、注入噪声、遗漏与投毒）。现有基准主要是一致性与检索延迟；不能据新 API 宣称
   “越用越准”。真实模型 tokenizer、领域 reranker、摘要与实体关系抽取继续由宿主适配层负责。

0.8.0 曾存在的确认权字段路径、会话过期、单条会话 / 自动快照 / 归档门禁与 Episode 更正配额的实现缺口，
已在 0.8.1 修复并纳入 §3.17 与不变量；它们不再是当前开放问题。0.8.0 的历史边界见其发布说明。
