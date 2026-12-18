# AGFM Core 设计说明（Rust）

> 面向维护者。用户文档见 [README](../README.md)。
>
> 分支约定：`main` 是 Rust 实现，是唯一的开发主线；`prototype` 是冻结的 Python 原型，只作参考、不再更新。

## 1. 背景

`agfm-core` 从 `ai-game-for-memory` 的通用引擎派生，与其并行开发。这条线最初是一个用 Python 标准库写成的**分层记忆原型**：临时流水、分类归档、
状态快照、本地 BM25 + 哈希向量检索、正反合决策审查、行为三态、有上界的上下文窗口。
它的设计方向被同作者的 DSH 插件 `dsh-ai-for-memory` 验证并大幅推进：插件在真实使用中补上了
来源治理、冲突闸门、结构化决策审查、RRF 检索、原子写入、锁、体检等大量工程与产品经验。

原型长期未更新。本次任务把它重构为**可发布、可嵌入、可维护的 Rust 记忆引擎**。

### 目标

- 面向**本地 / 离线 AI 应用与 Agent**：离线 Agent、本地桌面 AI、本地服务与嵌入式应用；
- 单 crate 库 + `agfm` CLI；纯文件 JSON / JSONL，零网络依赖，无数据库 / 无外部服务；
- 把原型已经验证的“分层”做扎实：崩溃安全、幂等、可恢复、可审计；
- 吸收插件**跨场景通用**的成熟经验，而不是复制插件架构；
- 有类型、有测试、有文档、可持续演进。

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
`meta.json`（`schema_version`）→ 初始化七个组件。组件之间不互相引用，编排只在 `MemoryHub` 层发生
（快照包含上下文、清上下文前打快照、归档消耗 staging 等）。

源码模块：

| 文件 | 职责 |
|---|---|
| `src/hub.rs` | `MemoryHub` 编排、`stats`、`full_cleanup`、`clear_all` |
| `src/staging.rs` | 第一层：流水记录、滚动文件、崩溃尾巴修复、扫描 |
| `src/archival.rs` | 第二层：路由、幂等、START_MARKER、计数 |
| `src/snapshot.rs` | 第三层：快照 CRUD、名称 / 前缀解析、安全 ID |
| `src/knowledge.rs` | 知识卡片、治理闸门、内存索引、BM25 / 向量 / RRF 检索 |
| `src/decision.rs` | 决策请求 / 审查记录 / 结构闸门 / 审计统计 |
| `src/behavior.rs` | 行为三态与切换日志 |
| `src/context.rs` | 上下文窗口、截断、淘汰、持久化、旧格式读取 |
| `src/text.rs` | NFKC、CJK 单字 + bigram 分词、哈希向量、余弦、Jaccard、摘要 |
| `src/doctor.rs` | 只读扫描全部数据文件并报告损坏 |
| `src/lock.rs` | `fs4` 跨平台独占文件锁 |
| `src/util.rs` | 时间戳、去重哈希、文件名脱敏、原子写、JSONL 追加 / 尾部修复 |
| `src/config.rs` | 配置与校验 |
| `src/model.rs` | 公共枚举（serde 为 snake_case，`FromStr`/`Display` 与 CLI 共用） |
| `src/error.rs` | `MemoryError` |
| `src/main.rs` | `agfm` CLI（clap） |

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

`MemoryHub::clear_all()` 是唯一跨 Store 的多文件事务，利用同盘 `rename` 的原子性实现：
把 staging / archival / snapshots / knowledge / workflow 的业务数据与 `context_state.json`
依次移入 workspace 根下的 `.agfm-clear-tx/<tx>/backup`，清单先写 `preparing`，全部移走后再写
`committed`。提交前任一 rename 或清单写入失败都会把已移走的路径逆序移回；提交后清空内存视图、
重建空目录并删除备份。进程中途退出时，打开 workspace 会读取清单：`preparing` 全部回滚，
`committed` 则丢弃备份完成清理。`meta.json`、锁、事务目录外的文件不动。该事务只负责 `clear_all`；
跨分类归档仍是上述按 `dedup_id` 幂等收敛的追加模型。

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
- `needs_confirmation` 是正常返回而非 `Err`：它需要宿主的交互决策，不是技术失败。

完全相同判断位于阈值开关之外：`conflict_threshold = 0` 只关闭“相似但不相同”的拦截，不关闭重复写入的
幂等去重。`unchanged` 只比较正文，不会应用本次请求里的 `verified / source / tags / evidence` 等元数据
修改；升级确认状态可用 `confirm_knowledge`，其它元数据用 `update_metadata` / `KnowledgeUpdate`。

局限：Jaccard 是词面集合相似度，可能把“A 杀了 B”和“B 杀了 A”当成相似（bag-of-words 的经典盲点），
也可能漏掉完全改写措辞的冲突。它的定位是提示人工确认，不是自动事实核验。`0` 可关闭相似文本拦截
（显式 `doc_id` 覆盖确认仍然生效）。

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

这仍不是安全边界：`risk_level` / `irreversible` 都是调用方声明。文档与 README 都明确写了这一点；
后续可做的是把“可逆且有快照”与实际快照存在性关联，而不是再发明一套可被写理由操纵的评分。

### 3.7 检索：BM25 + 哈希向量，用 RRF 融合

- **分词**：NFKC + 小写。ASCII / 其他字母文字按 alnum（内部可含 `.`）切词；CJK 片段产出全部单字 +
  相邻 bigram；标点切断片段。单字保证“猫”这类单字查询可命中，bigram 提升词组精度。索引
  正文 + tags + category。
- **BM25**：`idf = ln(max(1, N/(df+1))) + 1`，`k1=1.5, b=0.75`；N / df 用全语料统计，分类过滤只作用于候选，
  让同一查询在不同过滤下排序稳定。
- **哈希向量**：128 维，`crc32(token) % 128` 累加 TF，L2 归一化。确定、跨进程稳定，**不是语义 embedding**。
  向量通道只给与查询共享至少一个 token 的哈希文档非零分，避免哈希碰撞把零共享词的文档拉进来。
- **hybrid**：不再对分数做 min-max 线性混合（对分数量纲 / 离群值敏感），改为 RRF：
  `score = Σ weight / (10 + rank)`，BM25 权重 1.0，向量权重 `hybrid_vector_weight`（默认 0.5）。
  只有进入某通道正分排名才拿该通道的贡献；权重为 0 时不建立向量排名，不返回零分向量命中。
- **trust**：最终得分乘文档 trust 权重；`bm25_rank / vector_rank` 仍报告通道内原始名次。
- **外部向量**：文档带 `vector` 则标记为 external；只有调用方提供 `query_vector` 时才参与向量通道。
  没有 `query_vector` 时外部向量文档不参与向量通道（避免把哈希查询向量和外部空间混算）。
  两套向量可以共存：一次查询只走其中一种空间。`query_vector` 必须非空且全部有限，并与每个参与比较的
  外部文档向量严格同维；`text::cosine` 不再截断比较不同长度向量，维度不一致返回 `InvalidInput`。
  写入端还要求整个知识库只使用一种外部向量维度，之后的 `remember` 若维度不同直接返回 `InvalidInput`。
- **摘要**：`snippet` 对整串做与索引相同的 NFKC + 小写来定位最长命中 token，再用原文前缀规范化后
  的字符数二分映射回原文位置（处理 `İ` 扩张、`e + ◌́ → é` 之类跨字符规范化），向前 1/3 窗口、
  向后取满 max 160 字符，两端加 `…`；
  完整正文照旧在 `text`。没有做长文档分块（列在后续方向）。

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

- `MemoryError`：`Io / Json / Config / InvalidInput / Locked / NotFound / Corrupt / UnsupportedFormat`；
- 读路径对坏行宽容（可用性），体检对坏行严格（可诊断性）；两者配合而不是互相替代；
- `meta.json` 必须匹配 `format`（当前为 `agfm-core`，并兼容旧包的 `ai-game-for-memory`）且含合法整数
  `schema_version`；大于当前支持值直接拒绝打开（不拿旧规则写新格式），缺失或类型错误按 `Corrupt` 拒绝；
  打开旧 workspace 时不改写其 `format`，保证旧二进制仍可回退读取；
- `diagnose_workspace(path)` 是独立只读的体检入口：不构造 `MemoryHub`、不取独占锁、不创建目录或文件。
  它会对已存在的 `.agfm.lock` 取共享锁并持有到扫描结束，因此活跃写者不能同时追加；若独占锁已被写者持有，
  返回 `DoctorReport { healthy:false, busy:true, checked_files:0, issues:[workspace/请稍后重试] }`，
  不会把正在写入的尾行误报为损坏。没有锁文件（未初始化或旧 workspace）时无需锁，仍可扫描。
  `MemoryHub::doctor()` 已持有独占锁，直接执行同一个扫描函数，不会与自己的锁冲突。
  因此 `meta.json` / `context_state.json` 损坏时 CLI 仍能得到报告并以 2 退出；目录或目录项读取失败也进入
  issues，不会被当成空目录。`busy=true` 不是数据损坏，写者关闭后重试即可。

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

## 5. 借鉴自 DSH 插件 vs 刻意不搬

| 主题 | 插件里的形态 | Rust 版的处理 |
|---|---|---|
| 模型自述默认未确认 | provenance / verified / 面板确认 | 完整保留，成为知识卡片字段与 trust 权重 |
| 冲突 / 更新闸门 | 相似度 + 数值 / URL / 开关变化检测、conflicts 审计 | 简化为同分类 Jaccard + 显式 doc_id 覆盖确认；不做数值 / URL 差异检测（通用事实多为文本）；被拦下的写入不写审计队列（返回给调用方） |
| 决策审查 | 长度比例 → 结构化 reversible / recoverable_via | 直接采用结构闸门；未加“用户明确授权”等绕过口子 |
| RRF 融合 | BM25 + 向量 + 时间序通道 | 只保留 BM25 + 向量两通道；时间序 / 追问补词等对话特性不做 |
| 长文档切块、渐进披露、缓存 | 为万级知识库优化 | v0.1 全量内存索引 + 摘要片段；无 LRU / chunk 评分 |
| 重要性 + TTL + 使用追踪 | 插件面板 / 自动流程驱动 | 未做：通用生命周期先采用更简单的策略，先把 trust 与治理做对 |
| 知识关系图 | 概念 + 8 种关系 + 多跳 | 未做，列为后续 |
| 对话隔离 / 共享 / ACL | 插件核心场景 | 不做：宿主用独立 workspace 表达作用域 |
| 面板 / MCP / HTTP / SQLite / 本地模型 / 同步 / 修复 | DSH 平台能力 | 全部不做 |
| 细节经验 | 大小写文件名冲突、索引去重、标签 / 分类入索引、内容归一化、删除不留幽灵命中、路径脱敏、原子写、锁、体检、“模型自述”测试 | 全部吸收并写入测试 |

## 6. 测试策略

- 单元测试贴着实现（39）：分词 / NFKC / 向量 / 余弦 / Jaccard / 摘要；`safe_stem` / `hashed_stem` / `dedup_id` /
   `estimate_tokens`；原子写、换行修复；staging 滚动与恢复（用注入的时间 `append_at` 验证跨小时）；上下文
  截断与旧格式；枚举 ↔ 字符串；trust 权重；审计统计；`clear_all` 未提交回滚与已提交清理恢复。
- 集成测试只走公共 API（79）：每个子场景一个临时 workspace；重现原型修复过的所有问题，并覆盖新增的
  provenance / 冲突闸门 / 结构化决策 / 报告与退出码；`tests/regressions.rs` 用“把目标路径换成目录”
  等可移植方式注入保存 / 删除 / 日志追加失败，验证内存回滚、staging 补偿、坏行阻断清理、UTF-8 截断恢复、
  行为 pending 在两种中断窗口后的恢复、只读 doctor、向量维度校验、摘要规范化与快照排序 / 损坏候选处理；
  还包括清空失败时自动快照回滚、同批重复 dedup 只归档一次、决策 ID 的 64 位格式检查、元数据更新 API 的
  设置 / 清空 / 无变化 / 非法输入、CLI `knowledge update`、活跃写者下独立 doctor 的 busy 状态，
  以及旧 workspace 标识仍可读写且体检健康。
- CLI 端到端：通过 `CARGO_BIN_EXE_agfm` 真正起子进程，检查 JSON 输出 / 人类输出 / 退出码；
- 文档测试保证 `src/lib.rs` 的 crate 级最小例子可编译运行；README 里的较长代码块目前由人工检查，
  没有接进 `cargo test`。

## 7. 后续工作（开放问题）

1. **作用域**：多个项目 / 用户共享部分组织知识而隔离私有记忆——是 workspace 内建 namespaces，
   还是宿主多个 hub + 只读合并视图？
2. **关系图**：面向通用知识的轻量概念 / 关系，是否需要以及最小 API；不能照搬插件的 400 行关系发现。
3. **生命周期**：模型写入的低价值知识永久保留？需要 TTL / 重要度 / 归档（参考插件但简化）。
4. **更强的冲突判定**：按槽位 / 属性检测（“默认端口 = 8080 → 9090”）而不仅靠 Jaccard；需要领域结构。
5. **性能**：索引全量内存、全量扫描查 df；到万级 / 十万级文档时的倒排 / 缓存策略；
6. **平台**：主要面向 Windows，CI 跑 `windows-latest`；当前版本在 WSL Debian（Rust 1.85.1）本地验证 fmt / clippy / 119 项测试 / demo；macOS 未验证。
