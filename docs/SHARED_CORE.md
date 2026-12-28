# 共同底座：agfm-core 与 ai-game-for-memory 的共享引擎层

> 面向维护者。`agfm-core` 与游戏线 `ai-game-for-memory` 从同一套 Rust 通用引擎派生，有十几个文件级的“共同底座”。
> 本文记录这套共享模块的现状、0.2.1 从游戏线回灌的通用修复，以及哪些差异是**有意保留**的。
>
> **前提：agfm-core 本质上仍是通用记忆内核。** OS 是当前的方向（也是选题与排序的广度来源），不是领域限定；
> "来自游戏线"不意味着只对游戏有用，OS 需要的机制（回收、恢复、关系、事件、稳定协议）其它宿主同样需要。下面按**成熟度与排期**分类，不按来源领域分类。
>
> 对账基线（2026-12-27）：游戏线 `df075b2`（0.8.1 之后、含未发布改动的工作树提交），core 基线 0.2.0（`6608c54`）。
> 反哺方向与路线图见 [`OS_DIRECTION.md`](OS_DIRECTION.md)。

## 1. 哪些是共用的

两个仓库各自独立发布（不同 crate 名、不同仓库），**没有共享 crate**；共同底座是“同源派生、逐文件演进”的两份拷贝。
按 0.2.0 时的对账，共享模块可分三类：

| 类别 | 模块 | 状态 |
|---|---|---|
| 仍基本同源 | `archival.rs`（完全一致）、`text.rs`（仅测试措辞不同）、`error.rs` / `model.rs`（core 只多了 `PermissionDenied` 与 lint 标注） | 无需动作 |
| 分叉，但游戏线含**通用**修复 | `util.rs`、`lock.rs`、`staging.rs`、`context.rs`、`snapshot.rs`、`behavior.rs`、`decision.rs`、`doctor.rs`、`knowledge.rs`、`hub.rs` | **0.2.1 已回灌通用部分**（见 §2） |
| 游戏线率先实现、已通用化到 core（**0.3.0–0.6.0 已发布**） | `checkpoint.rs`、`lifecycle.rs`、`episode.rs` / `consolidation.rs`、`graph.rs` | 0.6 已把 `checkpoint.rs` 通用化为全量记忆检查点 + 时间线分支 + 恢复事务（`src/checkpoint.rs`；不搬游戏回合 / 存档绑定，不含 `access/` 保护域）。`lifecycle.rs` 在 0.3、`episode.rs` / `consolidation.rs` 在 0.4、`graph.rs` 在 0.5 通用化；概念 / 关系带命名空间，知识 `concepts` 引用，有界加权多跳带路径 |
| 游戏线独立包的通用化（0.7.0 发布 v1；0.8.0 发布 v6；0.8.2 为 v7 语义版本） | `protocol/`（`agfm-core-protocol` 0.8.2，`publish = false`） | 0.7 把 `bridge/` 的版本化 envelope / 稳定错误码思路抽象为宿主无关协议；0.8.0 随源码发布 v6，为 22 个命令、类型化 + JSON 入口，含 `write_batch`（知识 / Episode / 概念图写入与删除）、`quota_exceeded`、配额读写与 workspace 占用观测；0.8.2 的 v7 保持 22 个命令与字段，正式纳入 0.8.1 的确认字段权限收紧并脱敏隐藏命名空间 / 向量错误。Rust 侧另有 `ScopedEngineMemory` 令牌作用域句柄（开放权限内知识与 Episode 单条命令，及逐项预检的 `write_batch`；v6 图操作仅经该批次；0.8.1 起确认字段还需 `confirm`）；不搬游戏专属命令、不合并 bridge，也不让核心依赖协议包。见 [PROTOCOL](PROTOCOL.md) |
| 游戏领域接入层（不进内核） | `game/*`、`bridge/` 的游戏适配部分 | 具体 NPC 人设、阵营声望、地点图数据、回合存档整合等是游戏宿主的领域层；独立仓库保留。其中的通用协议机制已在 0.7.0 单独抽象为 `agfm-core-protocol` |

core 先落地的 `access.rs`（0.2.0 保护域）、生命周期 / TTL（0.3）、Episode / 显式巩固（0.4）、概念关系图（0.5）与检查点分支（0.6）目前不在游戏线里——它们是**通用的 OS 方向能力**，不是 core 专属；是否 / 何时对齐到游戏线按需求与成熟度决定。

## 2. 0.2.1 从游戏线回灌的通用修复

0.2.1 这一批只回灌“任何使用这套 JSON 引擎的宿主都会踩到”的确定性修复，不引入任何新数据结构（Episode、视角、有效期、生命周期字段、GameMemory 等新结构留给后续版本按通用路线图吸收——**不是**因为它们“只属于游戏”）。
来源是游戏线 0.2.1–0.8.x 之间的加固提交（`b993f0c`、`8e59166`、`2b3e21e`、`5d7a797`、`bd329a7` 等）。

### 文件与持久化安全（`util.rs` / `lock.rs` / `behavior.rs` / `snapshot.rs` / `decision.rs`）

- **只把 `NotFound` 当不存在**：`read_json_file`、snapshot / staging / context / hub 的读取不再用 `Path::exists()` 把权限 / 共享冲突等
  元数据错误吞成“没有文件”。
- **长文件名有界**：`safe_stem` 最多 223 字节、`hashed_stem` 最多 250 字节（加 `.json` ≤ 255），仍以原始 ID 的 8 位哈希结尾并保持区分度；
  原子写的临时文件名不再拼接目标文件名（长目标名不再卡在临时文件阶段）。
- **Windows 设备名**：`CON / PRN / AUX / NUL / COM1–9 / LPT1–9`（不区分大小写）经 `safe_stem` 时自动哈希，不再变成设备。
- **路径身份**：`util::path_identity` 在 Windows / macOS 上按大小写不敏感比较；`has_json_extension` 大小写不敏感；
  `path_entry_exists` 区分 `NotFound` 与其它元数据错误。
- **哈希碰撞 / 占用拒绝**：`KnowledgeStore::upsert_doc` 与 `BehaviorStore::commit_change` 在新写入前检查目标路径是否已被其它 ID 占用
  （哈希碰撞或受保护文件），命中返回 `MemoryError::Corrupt`，不再覆盖原文件。
- **损坏 / 错绑文件保护**：`knowledge/` 里 JSON 损坏、`doc_id` 与文件名不匹配或重复的文件进入 `protected_paths`，加载时跳过但**永不覆盖**；
  `clear_all` 才清掉并解除保护。行为文件遇到错绑 / 重复 ID 时整组 `blocked_ids` 失败关闭（不挑其中一份）。
- **快照排序按绝对时刻**：`recency_key` 改为 `(绝对秒, 纳秒, 名称冲突序号, id)`；同名 `_2` 不再压过毫秒更晚的快照；
  损坏候选只有 ID 时的本地钟面解析在 DST 回拨取较晚实例、gap 返回 `None`（保守报损坏，不选旧快照）。
- **staging `close()` 返回 `Result`**：`flush` 失败不再被吞掉，失败句柄被丢弃；滚动边界与 `clear_all` 的关闭失败会向上返回；
  `rollback_last` 关闭失败时保留 `last_append` 供重试。
- **`fs4` 1.1.1**：锁 API 迁移到 `TryLockError`（只有 `WouldBlock` 映射为 `Locked` / 诊断占用）；只读诊断的共享锁改为只读打开锁文件，
  只读目录 / 只读锁文件也能体检。`sha2` 升到 `=0.11.0`（与游戏线一致，仍兼容 Rust 1.85）。
- **SHA-256 已知答案向量**：新增标准 KAT 测试。

### 知识层（`knowledge.rs`）

- **外部向量维度校验时机**：确认覆盖已有条目时允许替换它自己的向量维度（`validate_vector_dimension_except(..., Some(doc_id))`）；
  真正新建时才与全库比较；`search` 在空查询与 `Bm25` 模式下也校验 `query_vector` 的维度（不再绕过校验）。
- **检索参数先校验**：`top_k == 0`、非法 `namespace`、空 / 非有限 `query_vector` 在空查询早退之前就返回 `InvalidInput`。
- **确认覆盖保留证据**：`updated_doc` 不再用请求里的 `evidence` 整条替换，而是保留旧证据并与新证据去重合并；
  要清空请显式 `KnowledgeUpdate::evidence(vec![])`（`remember` 的文档同步更新）。
- **改分类不能绕过相似闸门**：`update_metadata` 把条目移入目标分类时，除同文拒绝外，还在同命名空间 + 目标分类内做
  Jaccard 相似检查（≥ `conflict_threshold` 拒绝）；同文检查补上同命名空间约束（之前跨命名空间的同文会误判）。

### 上下文（`context.rs`）

- **恢复后的超限窗口会规范化**：带更小 `max_tokens` 重开、旧窗口超限时，下一次 `add` 先把旧条目按当前上限淘汰 / 截断，
  保证调用后 `current_tokens <= max_tokens`（此前只有上限更大时才安全）。
- `add` 在“新条目被本次淘汰立即丢弃”时返回 `Ok(false)`，并回滚本次淘汰的副作用（游戏线按 `ContextEntry.importance` 淘汰；core 当前仍按最旧淘汰，
  context 条目的重要度优先级尚未接入；0.3 落地的是知识层生命周期）。

### 体检（`doctor.rs`）

- 扩展名比较大小写不敏感。
- 新增 `check_bound_json_files`：`knowledge/*.json` 的 `doc_id` 与 `behavior_id` 必须非空、与 `hashed_stem` 文件名一致、不能重复；
  读盘加载会拒绝的“错绑文件”现在体检也能报出。
- 新增 `check_transactions`：遗留的 `.agfm-clear-tx/<tx>/manifest.json` 会以 `transactions` 层报告为不健康（只读，不代为恢复）。
- 文档补充只读锁的边界：锁文件不存在时不创建它，与首次 `open` 存在窄竞态。

### 恢复与清空（`hub.rs`）

- `recover_clear_transactions` / `rollback_clear_moves` 用 `file_type()` / `symlink_metadata` 而非 `is_dir()` / `exists()`：
  权限 / 共享冲突错误不再被当成“没有事务 / 不是目录”而跳过。
- `manifest.json` 只有确认 `NotFound` 才当作“还没来得及移动数据”；其它错误向上返回；清理已提交事务的 `remove_dir_all` 失败不再忽略。
- `meta.json` 读取用 `fs::read` 的 `NotFound` 分支判断“首次创建”；`clear_all` 的事务目录名用 `try_exists()?`；
  `staging.close()` 在移动业务路径前失败时清掉刚建的事务壳并返回错误。
- `MemoryHub::close` 把 staging 的 `flush` 错误向上返回。

### 未变（有意）

- `archival.rs` 完全同源，未改。
- `config.rs` 的默认值调参（游戏线把 `context_max_tokens` 调成 60_000、`conflict_threshold` 0.55、`hybrid_vector_weight` 0.1，
  来自与插件的对照）**没有跟进**：它会改变 0.2.0 用户的检索 / 上下文默认行为，留作单独的调参决定。
- 游戏线的 `poisoned` 状态机在 0.6 的全量检查点恢复事务中按 core 的需要落地：回滚失败后拒绝后续变更，必须 drop 后重新 open；
清空事务回滚失败也进入同一保护。0.8.0 按 core 的方式补齐：写侧 `QuotaPolicy`（知识 / Episode 每命名空间计数、
  单条与合计持久化字节）、运行时 `set_quota_policy` / `quota_usage` 观测与可选策略持久化、`workspace_usage` 占用观测、
  `write_batch` 的 `.agfm-batch-tx` 批事务，
  并把 `close` 纳入 poisoned 检查。
  这些不是游戏线 `GameMemory` 的 32 MiB 整状态 / pending 1024 / 单批 256 预算，也不限制其它 Store 或全局磁盘。
- 游戏线的 `chrono → jiff` 迁移没有做：`util::now_local()` 的公开返回类型会变，属于后续破坏性变更候选（0.3 生命周期未包含）
  （游戏线给出的动因是 chrono 不再维护，RUSTSEC-2026-0543 为 INFO，不是漏洞）。
- `scope / holder / perspective / uncertainty / valid_from / valid_until`、`GameMemory` **尚未通用化**（不是判定它们只属于游戏）：
  这些结构需要先设计通用时间 / 作用域 / 可见性，不能直接照搬游戏字段。
- `lifecycle` 已在 0.3、`episode.rs` 与 `consolidation.rs` 已在 0.4、`graph.rs` 已在 0.5、`checkpoint.rs` 已在 0.6 通用化
  （均已随 0.3.0–0.6.0 发布：`src/lifecycle.rs`、`src/episode.rs`、`src/consolidation.rs`、`src/graph.rs`、`src/checkpoint.rs`）；
0.7.0 发布独立 `agfm-core-protocol` v1（协议 crate 0.1.0）；0.8.0 发布 v6（协议 crate 0.8.0，`publish = false`）及配额 / 批事务 / poisoned 加固；
0.8.1 补确认权 / 会话时效 / 门禁；0.8.2 将可观察语义收紧纳入 v7 并脱敏受限错误（不改变共享模块清单）；
顺序见 [`OS_DIRECTION.md`](OS_DIRECTION.md) §6（0.3.0–0.8.0、0.8.1 与 0.8.2 补丁已发布）；
  `GameMemory` 等具体游戏接入形态留在游戏线。

## 3. 回灌约定（以后怎么保持同步）

1. **判定标准：看机制是否宿主无关，不看它最早在哪条线出现。** 游戏线先做出来的 Episode / 关系 / 检查点 / 生命周期 / 有界状态同样在 OS 的通用路线图上；
   要剥离的是**具体宿主的领域数据与接入形态**（NPC 人设、DSH 会话日志等），改用通用时间、通用命名空间、通用 ID 表达。
   落在两仓库共有的文件里的确定性加固（上表第二类）优先立即回灌；新结构按 OS 路线图排期。
2. **回灌要带回归测试**：从游戏线测试里剥掉游戏 API，适配 core 的公共 API；本轮新增 `tests/shared_core_regressions.rs` 12 项。
3. **OS 方向能力对其它宿主同样通用，不以“core 专属”自居**：`access.rs` 命名空间 / 能力令牌、生命周期 / TTL 等先在 core 落地；
   游戏线 / 插件线将来需要时，按同一语义对齐或直接依赖 core 的通用 crate，而不是重写一套语义。回灌方向以成熟度和需求为准，不按领域划界。
4. **每次发版前对账**：`git log --since=<上次对账> -- <共享模块>` 检查游戏线的新通用修复；这份文档的基线随版本更新。

## 4. 本轮回归覆盖

`tests/shared_core_regressions.rs`（12 项）：损坏知识文件不被覆盖、哈希碰撞拒写（知识 + 行为）、确认覆盖改自己的向量维度、
空查询 / `Bm25` 的选项校验、超限上下文下一次 `add` 规范化、确认覆盖合并证据、重复知识 / 行为文件 fail-closed 且 doctor 报告、
doctor 报告未恢复事务目录、只读锁文件不阻断只读 doctor、长名称（快照 / 知识 / 行为）文件名有界、快照按绝对时刻排序、
改分类不能绕过相似闸门（含跨命名空间隔离）。

加上单元测试新增：`util` 的 SHA-256 KAT、Windows 设备名、长 stem 有界（3 项）与 `staging` 的 flush 失败（1 项）。
