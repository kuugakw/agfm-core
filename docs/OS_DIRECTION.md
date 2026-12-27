# AGFM Core 的 OS 方向：从插件线与游戏线反哺

> 面向维护者。文档总索引见 [docs/README](README.md)，设计说明见 [DESIGN](DESIGN.md)，用户手册见 [USAGE](USAGE.md)。
>
> 本文回答两个问题：**另外两条线（DSH 插件、游戏）已经验证过什么，值得搬进通用的 agfm-core？**
> 以及 **“OS 方向”具体指什么、按什么顺序落地？**
>
> **状态基线（2026-12-27）**：0.2.0（保护域）与 0.2.1（共同底座回灌）已发布；
> 0.3 生命周期、0.4 通用事件记忆、0.5 概念关系图、0.6 全量记忆检查点与时间线分支、0.7 版本化宿主协议、
> 0.8 写侧配额 / 批量写 / 删事务 / poisoned 加固已落地于 `main` 但**未发布**，不在 crates.io 0.2.1 内；
> 本轮路线图项均已实现。实现细则统一放在 [DESIGN](DESIGN.md)，使用说明放在 [USAGE](USAGE.md)，本文只保留
> 取舍依据、版本顺序与落地状态。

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
| 地址空间（隔离） | 命名空间：同一个 workspace 里互不越权的知识分区 | **0.2.0 已发布** |
| 能力（capability）/ 保护域 | 宿主签发、可撤销、可过期的能力令牌；默认拒绝的受限会话 | **0.2.0 已发布** |
| 审计日志 | `access/audit.log`：签发、撤销、拒绝访问 | **0.2.0 已发布** |
| 页回收 / 生命周期 | 重要度、强化、衰减、TTL、软归档（不删除） | 0.3，`main` 预览，未发布 |
| 进程记账 / 事件日志 | 通用 Episode：参与者、因果前置、更正与撤回、证据链巩固 | 0.4，`main` 预览，未发布 |
| 对象命名空间 / 符号链接 | 概念关系图：有类型 / 权重关系、知识概念引用与有界多跳联想 | 0.5，`main` 预览，未发布 |
| 休眠 / 检查点 / fork | 全量记忆检查点、恢复、时间线分支 | 0.6，`main` 预览，未发布 |
| 系统调用 ABI | 引擎无关的**版本化 JSON 命令协议**（独立包，不进核心依赖） | 0.7，`main` 预览，未发布 |
| 资源配额与内核 panic | 知识 / Episode 写侧配额、有限范围的批量写 / 删事务、回滚失败后的 poisoned 隔离（含 `close`） | 0.8，`main` 预览，未发布 |

## 2. 反哺原则

1. **只搬机制与宿主无关的保障，不搬某个宿主的领域模型 / 接入形态。** 插件依赖 DSH 的会话日志、工具 schema、面板；游戏依赖具体 NPC 人设、阵营、地点、游戏内时钟值。这些宿主侧形态不进 core。
   判定标准是“机制是否依赖某个宿主的领域”，**不是“它最早在哪条线出现”**——先出现在游戏线的机制同样可以是通用能力。
2. **在一条线上被真实使用验证过的坑，优先于新发明。** 例如“模型自述默认未确认”“不能因为未授权就回答没有”“旧二进制不认识新字段时要拒绝写而不是静默丢字段”。
3. **OS 方向要求先补“保护与回收”，再谈“更多检索能力”。** 一个可被多个宿主进程共享的记忆层，先要回答“谁能读写什么、写坏了怎么办、旧记忆怎么退场”，而不是再加一个排序通道。
4. **不伪装成比自己更强的东西。** 能力令牌不是用户身份认证；生命周期不是后台 GC；决策审查不是安全边界。每条能力都要写清楚保证与不保证。

## 3. 0.2.0 从插件线吸收了什么

插件最成熟、也最贴近 OS 的部分是**对话隔离与授权**（其 README「对话隔离：默认不串门，需要时可以跨对话」）：

| 插件的真实经验 | 在 core 的通用化 | 0.2.0 落点 |
|---|---|---|
| 新对话默认不开放给别的对话读取；跨对话读取要明确授权 | 一个 workspace 默认只有一个 `default` 命名空间；跨命名空间访问必须显式授予 | `create_namespace` + 默认拒绝的 `GrantRequest` |
| 授权是单向的：A 开放给 B 只让 B 读 A，B 不需要反向开放 | 能力令牌只描述“持有者能做什么”，不自动互惠，也不从写入权推导到别的命名空间 | `AccessRight::{Read, Write, Confirm}` × `namespaces` 的显式集合 |
| 共享层是显式的公共记忆 | `default` 或任何一个被显式命名的命名空间都可以充当共享层；没有魔法名字 | 命名空间是普通一级对象 |
| 未授权的对话要在结果里提示数量，不能把“不可见”误判成“没有” | 受限检索返回 `SearchOutcome { hits, hidden }`：`hidden` 只给数量、不泄露正文 | `MemorySession::search` → `SearchOutcome` |
| 模型自述不是事实；只有独立的人类 / 宿主确认入口才升级为事实 | `confirm` 是**独立权利**，不随 `write` 下发；令牌由宿主签发，模型无法自报可信 | `AccessRight::Confirm`；`GrantRequest` 只由宿主调用 |
| 最近使用权重属于文档所在的对话，A 用 B 的文档不会给 B 的 doc 记账 | （同型不变量）使用反馈必须按文档所在命名空间记账，不跨令牌串门 | 0.3 已落地（`main` 预览）：`MemorySession::reinforce` 需要文档所在命名空间的 `write`，反馈记在文档自身 |
| 默认本地、JSON 是底座、可审查 | 令牌元数据、命名空间注册表都是人类可读 JSON；secret 只存 SHA-256 摘要 | `access/namespaces.json`、`access/capabilities.json`、`access/audit.log` |

**没有照搬的插件能力**：DSH 工具与 schema、面板、自动注入与续接包、用户画像、技能库、会话日志修复、SQLite 镜像、RAG / 本地模型、MCP / HTTP、Git / NAS 同步。这些仍然留在插件线。

## 4. 从游戏线吸收了什么

游戏线把通用引擎推到了 0.8.x，很多结构经验是通用问题的答案。具体角色 / 世界 / 信念的**领域数据**留在宿主侧；它们背后的**机制**（生命周期、Episode、关系、检查点、有界状态、恢复栅栏）是通用的，要搬：

| 游戏线的经验 | 为什么对通用 core 也成立 | 落点 |
|---|---|---|
| `scope / holder / perspective` 只是宿主声明的标签，**不是身份、权限或安全边界**（游戏线 LIMITATIONS 第 7 条与“后续可做”把“真正的身份认证 / ACL 与所有权”列为未完成） | 通用内核若只靠“调用方说自己是谁”的标签，跨进程共享时没有保护 | 0.2.0：把“声明标签”升级为**真正被检查的能力**：命名空间 + 令牌 + `PermissionDenied`；仍然诚实声明“令牌是宿主签发的句柄，不是用户身份认证” |
| 可见性 fail-closed；不可见内容不能进入召回或证据 | 权限失败不能返回“空结果”让调用方误判 | 0.2.0：越权 `get / confirm / update / remove` 返回 `PermissionDenied`；检索只返回可读命中，数量到 `hidden` 为止 |
| 持久化格式有版本门槛：旧二进制遇到不认识的字段会静默丢弃，所以写入新字段要升 `SCHEMA_VERSION`，让旧二进制拒绝打开 | core 的 `KnowledgeDoc` 新增 `namespace` 后，0.1.0 二进制改写文档会把字段丢掉，等于把私有记忆降级成默认共享 | 0.2.0：`SCHEMA_VERSION` 1 → **2**；打开 v1 workspace 时缺省归入 `default` 并原子升级 meta；0.1.0 会自动拒绝 v2。后续 0.3–0.6 逐版升到 6 |
| 旧数据零迁移兼容：缺省字段用 `#[serde(default)]`，旧请求 / 旧文件照常读 | core 已经有一份 v1 数据 | 0.2.0：旧知识 JSON 无 `namespace` → `default`；已写回归测试 |
| 状态与审计不能只信内存；重启后不变量仍成立 | OS 的持久状态要经得起崩溃和重开 | 0.2.0：令牌、命名空间、审计全部落盘；重开仍校验；`doctor` 新增 `access` 层检查并 fail-closed |
| 资源有上限，失败要有隔离（32 MiB / pending 1024 / poisoned 状态） | 防止模型驱动的小写入打爆内存 / 半恢复状态被继续写 | 0.6 预览的检查点恢复事务引入 poisoned；0.8 预览加入知识 / Episode 写侧配额（`QuotaPolicy`）、`write_batch` 有限写 / 删批事务并补齐 poisoned 的 `close` 检查；不是全局磁盘配额 |
| 引擎无关的版本化命令协议（游戏线独立包 `agfm-engine-bridge`） | 通用内核需要给非 Rust 宿主一个稳定的 ABI | 0.7 引入、当前 v6 预览：独立 crate `agfm-core-protocol` 0.8.0（`publish=false`），`protocol_version=6`、稳定错误 `code`、22 个命令（含 `write_batch` 的知识 / Episode / 概念图写入与删除、`quota_exceeded`、配额读写与 workspace 占用观测）；另有开放权限内知识、Episode 与概念图单条命令及逐项预检 `write_batch` 的 `ScopedEngineMemory` 令牌作用域句柄（不暴露 `MemoryHub`）；核心不依赖它。见 [PROTOCOL](PROTOCOL.md) |
| 生命周期、Episode、关系图、检查点、共同模块加固 | 这些机制不依赖游戏角色 / 回合等宿主语义 | 0.2.1 已回灌共享底座加固；0.3 生命周期、0.4 Episode、0.5 关系图、0.6 检查点已落地于 `main`（均未发布），详见 §6 |

**没有进内核的是游戏领域接入，不是“因为来自游戏就不通用”**：具体角色卡、阵营声望、地点图数据、叙事摘要文本、回合提交与 `GameMemory` 存档包等是游戏宿主自己的领域层与整合方式；它们背后的通用机制（Episode、关系、检查点、生命周期、有界状态…）都在通用路线图上，其中 0.3–0.6 已落地于 `main` 预览（0.7 协议、0.8 资源边界见 §6）。

## 5. 0.2.0 保护模型（摘要）

完整规则、字段与限制见 [USAGE §9](USAGE.md) 与 [DESIGN §3.10](DESIGN.md)；本节只留一页摘要。

- **命名空间**：1–64 字节小写名字；`default` 总是存在，只增不删。知识归属、冲突闸门和检索都按命名空间隔离。
- **能力令牌**：宿主签发 `cap_<12hex>.<64hex>`，明文只出现一次，磁盘只存 secret 的 SHA-256；可撤销、可过期。
- **受限会话**：`MemorySession` 按 `read / write / confirm` 检查命名空间；越权返回 `PermissionDenied` 且不改盘；
  受限检索返回 `{ hits, hidden }`，`hidden` 只给数量、不泄露正文。
- **审计**：`access/audit.log` 记录命名空间创建、令牌签发 / 撤销与拒绝访问；永不记录 secret 与知识正文。
- **边界**：令牌不是用户身份认证；宿主直接持有 `MemoryHub` 就是全权；0.2.0 只覆盖知识层，0.4 / 0.5 预览才扩展到
  Episode 与概念图；没有加密、速率限制或每命名空间配额。

## 6. 路线图与落地状态

“已发布”指进入 crates.io 与 GitHub Release；“`main` 预览”指实现已在仓库，但**不在 0.2.1 发布内**；“规划”指尚未实现。
实现细节与使用说明不再在本文重复：

| 版本 | 职责 / 能力 | 来源 | 状态 | 细节 |
|---|---|---|---|---|
| 0.2.0 | 保护域：命名空间 + 能力令牌 + 审计 | 插件线 + 游戏线 | **已发布** | [DESIGN §3.10](DESIGN.md)；[USAGE §9](USAGE.md) |
| 0.2.1 | 共同底座：从游戏线回灌通用加固（无新层） | 游戏线的共享模块 | **已发布** | [SHARED_CORE](SHARED_CORE.md)；[发布说明](release-notes-agfm-core-v0.2.1.md) |
| 0.3 | 生命周期与回收：重要度 / `pinned`、逻辑时钟衰减、TTL、软归档、强化复活 | 游戏线 `lifecycle`；插件的重要度 / TTL | `main` 预览，未发布 | [DESIGN §3.11](DESIGN.md)；[USAGE §10](USAGE.md) |
| 0.4 | 通用事件记忆：Episode、参与者角色、直接因果、撤回 / 更正、显式巩固 | 游戏线 Episode / `caused_by` / `participant_roles` | `main` 预览，未发布 | [DESIGN §3.12](DESIGN.md)；[USAGE §11](USAGE.md) |
| 0.5 | 概念关系图：概念、有类型 / 权重关系、知识引用、有界多跳联想 | 游戏线 `graph`；插件关系图 | `main` 预览，未发布 | [DESIGN §3.13](DESIGN.md)；[USAGE §12](USAGE.md) |
| 0.6 | 全量记忆检查点与时间线分支 | 游戏线 `checkpoint` | `main` 预览，未发布 | [DESIGN §3.14](DESIGN.md)；[USAGE §13](USAGE.md) |
| 0.7 | 版本化宿主命令协议（独立 opt-in 包，不进核心依赖） | 游戏线 `EngineEnvelope` / bridge | `main` 预览，未发布 | [DESIGN §3.15](DESIGN.md)；[PROTOCOL](PROTOCOL.md) |
| 0.8 | 写侧配额、批量写 / 删事务、回滚失败后的 poisoned 隔离 | 游戏线有界状态；插件 runtime scope 回收 | `main` 预览，未发布 | [DESIGN §3.16](DESIGN.md)；[USAGE §14](USAGE.md) |

**已完成但尚未发布（0.3–0.8）的要点**：0.3 把生命周期做成显式逻辑时钟 + 宿主传入的 `now`，不跑后台线程、不删文件；
0.4 把“何时 / 谁 / 发生了什么 / 因何而起”做成可检索事件，撤回与更正保留历史，巩固是显式且不调用 LLM 的；
0.5 把概念与关系做成宿主显式维护的图，支持带路径解释的有限跳数加权联想；
0.6 把全部业务层做成不可变检查点，带分支注册表、恢复前自动保护和可恢复事务（不包含 `access/` 保护域）；
0.7 把“写入 → 检索 → 检查点”的命令封成独立 `agfm-core-protocol` 的类型化 / JSON ABI（本身不是 C ABI、不是安全沙箱；另有可选 `agfm-core-ffi` C ABI 预览），
后续协议 v2 在 v1 的 18 个命令上增加 `write_batch` 并提升为 19 个命令 / `protocol_version=2`；v3 再增加
`get_quota` / `set_quota_policy`（21 个 / 3）；v4 再增加 `get_workspace_usage`，共 22 个命令 / 4；v5 为 `write_batch`
增加 `remove_knowledge` / `remove_episode` 删除操作（命令数仍 22 个 / 5）；v6 再增加 `upsert_concept` / `relate` /
`remove_concept` / `unrelate` 图 batch 操作（命令数仍 22 个 / `protocol_version=6`）；
0.8 给知识 / Episode 加显式写侧计数、单条与合计字节配额，并提供运行时策略替换、用量观测、可选策略持久化与 workspace 占用观测，
给这两个 Store 与概念关系图加 `write_batch` 原子写 / 删批事务（含 `.agfm-batch-tx` 崩溃恢复），
并把 poisoned 的拒绝范围补齐到 `close`。配额不是全局磁盘 / 租户配额，批事务不是全 workspace WAL；各者的不保证与边界见对应文档。

0.3–0.8 均已在 `main` 实现但未随 0.2.1 发布；后续开放设计问题见 [DESIGN §7](DESIGN.md)。

## 7. 来源与阅读清单

阅读基线（2026-12-26）：插件 `b5ef568`（0.9.0 已发布），游戏 `df075b2`（0.8.1 之后、含未发布改动的工作树提交）。

- 插件：`README.md`「对话隔离」「三个重要原则」；`docs/features.md`、`docs/knowledge.md`、`docs/context-clearing.md`、`docs/security-architecture.md`、`docs/residual-risks.md`、`CHANGELOG.md` 0.9.0。
- 游戏：`docs/LIMITATIONS.md`（第 7、13–20 条与后续方向）、`docs/DESIGN.md`、`src/lifecycle.rs`、`src/checkpoint.rs`、`src/graph.rs`、`src/episode.rs`、`src/game/`、`CHANGELOG.md`（0.8.x 的恢复 / 资源边界 / 协议条目）。
- 本仓库：`DESIGN.md` §3.10、`access.rs`、`tests/access_control.rs`、`tests/cli_access.rs`。
