# AGFM Core 0.11.2 发布说明

> 2026-12-31。核心包版本 **0.11.2**。磁盘 schema 仍为 **7**，JSON 线协议仍为 **v10（28 个命令）**；
> 协议 crate 版本随核心到 0.11.2 但继续 `publish = false`，C ABI 预览保持独立版本 0.1.0。

## 发布后勘误（未包含在 0.11.2）

> 2027-01-02 整体审计确认：本发布树仍有以下问题；修复只进入后续 `main` 与下一次补丁，不改变已发布标签或 crate。

- **命名空间隔离**：`MemorySession::render_evidence_for_model` 曾把调用方可构造的证据包中的图路径按全局图解析，可能读回
  隐藏命名空间的概念名、关系类型、权重和备注。修复只在可读命名空间内解析并补越权回归。
- **擦除与报告**：`verified_clean` 曾漏报文件名／目录名中的目标 ID；`context_entries_cleared` 曾误填 token 数。另修复损坏快照
  内嵌 `snapshot_id` 与文件名不一致时擦除可能按内嵌 ID 删除另一个有效快照；doctor 现在报告该不一致并传播事务目录项元数据错误。
- **内存边界与会话**：`capability audit --limit` 曾先整份读取审计再截断，擦除计数也曾全量解析；现均为流式／有界保留。
  受限列表新增返回 `PermissionDenied` 的 `try_list*`，CLI 与协议不再把过期／撤销会话伪装成成功空表。
- **宿主 guard**：0.11.2 在状态文件缺失时放行。当前修复要求先显式 `--init-guard`，成功清理后保留不含目标 ID、模型名或
  引擎／CLI 路径细节的 `completed` 标记（只保留 workspace 初始化元数据）；未初始化、缺失、pending、损坏或不可读都退出 2。
  升级前必须按当前 OPERATIONS／USAGE 配置初始化。
- **发布证据与文档**：标签 `234dda3` 没有通过固定 Rust 1.85.1 的严格 clippy；后续 `29eb677`、`aa52122` 已让 `main` CI 通过。
  本页下方“发布门禁通过”是当时本地较新 stable 的检查口径，不能追写为标签 CI 通过；0.11.2 crate 亦不包含上述全部修复。
  这些修复现已在 [AGFM Core 0.11.3](release-notes-agfm-core-v0.11.3.md) 发布，详见 [CHANGELOG](../CHANGELOG.md#release-0113)；
  本页保留 0.11.2 当时行为与勘误，不重写已发布树。

0.11.2 是 0.11.1 之后的检索预算与宿主协作版本。它没有新增磁盘格式或线协议字段，主要补上：
更保守的默认 token 估算和 Rust 宿主真实计数；宿主生成查询的确定性融合；模型可读的图证据；
只读且带硬预算的原始历史回找；Basalt 宿主擦除协作；以及擦除、doctor 大文件扫描的内存边界。
0.11.1 的逐条 JSONL 同步、证据信任下限、窗口覆盖与 0.11.0 的主张时间、维护、质量基准仍有效。

## 安装与升级边界

```toml
[dependencies]
agfm-core = "0.11.2"
```

```bash
cargo install agfm-core --version 0.11.2 --locked
cargo add agfm-core@0.11.2
```

- 0.11.1 的 schema 7 workspace 可直接使用，无需迁移；没有新增线协议版本、命令或字段，FFI 仍为独立预览 0.1.0。
- 本版没有新增 `Config` 字段。新增的是 Rust 方法、CLI 选项、报告字段与独立脚本；旧入口保留。
- **默认行为有变化**：`util::estimate_tokens` 更保守，同样的预算可能装入更少证据，`token_estimate` / `used_tokens`
  也会变大。需要按具体模型控制预算的宿主应显式提供 tokenizer 计数，不能继续把旧数字当成稳定契约。
- 真实计数回调与原始历史回找主要属于 Rust API；CLI 提供对应的检索选项和报告，线协议 v10 不新增回调。
- 升级真实数据前仍应备份整个 workspace。`scripts/erase-with-basalt.mjs` 是 Basalt 专用宿主协作，不是新的通用引擎保证。

## 1. token 预算校准与宿主计数

### 默认估算

使用运行中的 Basalt-Ada Qwen4 真实 `/tokenize` 对照时，旧估算在 41 条真实模型 QA 语料上有 26 条低估：
合计估 631、实际 708；一条 69 字符的配置行估 17、实际 34，`--token-budget 22` 仍把它整条装入。
新公式按数字、JSON 标点、路径、符号和字母串分别估算并偏保守校准，同一批语料估 1004、实际 708。

这只说明该批语料上旧公式会低估、新公式不再低估；不是所有模型的统一换算率，也不保证严格上界。CJK、代码、
base64 或任意模型分词仍可能偏差。`used_tokens` 只计证据正文，引用、图解释、模板、系统提示与输出由宿主另留。

### 真实 tokenizer 回调

- 单查询：`MemoryHub::recall_evidence_with_token_counter(query, options, counter)`，受限会话同名。
- 多查询融合：`MemoryHub::recall_evidence_with_query_variants_and_token_counter(query, &variants, &options, counter)`，
  受限会话同名。
- 回调为 `counter(&str) -> Result<usize>`。入选候选的 `token_estimate`、去重后的 `used_tokens` 和预算判定使用同一结果；
  非空正文返回 0 按 1 处理；被计数项返回错误会终止整次回忆，不退回估算或返回半包。
- 单查询先评分、去重并检查 `top_k`，只为仍可能装入预算的候选调用；融合先收集各查询、合并去重与最终排序，最终
  `top_k` 之外或重复排除的正文不计数。超预算候选仍必须计数。同一正文跨最终候选组只计数一次。
- 调用次数减少不改变候选、省略统计或选择。CLI 与线协议继续使用默认估算；回调只覆盖正文，不解决外层提示预算。

## 2. 查询融合、可读图证据与原始历史回找

### 宿主生成查询的确定性融合

调用 `MemoryHub::recall_evidence_with_query_variants(query, &variants, &options)`，受限会话同名；CLI 为可重复的
`--query-variant QUERY`。Core 保留原始查询，每个不同查询独立按原 `top_k` 收集，再对文档／Episode 跨查询去重、
保留最高分并共用原始预算装入一次。空变体报错；重复或等于主查询的变体不增权；同分优先原始查询与稳定来源顺序。

这是**宿主生成查询的融合器**，不是语义检索器：Core 不生成同义词、不调用模型。每个变体仍受原 `top_k` 限制，
漏掉的候选不会因融合自动出现。真实报告中的改写问题需要宿主先扩展才召回；原始歧义改写仍可能零候选。

### 模型可读的图证据

`MemoryHub::render_evidence_for_model(&pack)`（受限会话同名）及 CLI `evidence QUERY ... --prompt` 把图路径显示为
概念名称、关系的真实存储方向、类型、权重和备注，而不是只给内部 ID。正向／反向遍历只决定路径，显示箭头仍按关系
真实方向；缺少关系时退化为名称或 ID 的箭头。名称、类型和备注按 JSON 字符串转义，避免备注换行伪造证据标题。

原 `EvidencePack` 和线协议中的稳定 ID 不变。渲染是数据展示，不替代“证据只能当数据”的宿主提示；新增标题和图解释
不计入 `used_tokens`，需要另留预算。该入口不写盘、不调用模型。

### 只读原始历史回找

`MemoryHub::search_raw_history(query, limit)`、自由函数 `agfm_core::search_raw_history(workspace, query, limit)` 与
CLI `history-search QUERY --limit N` 在 staging／archival 原文上做 BM25，返回截断到 `limit` 的命中、词面分、
文件相对路径、从 1 开始的行号、原始去重 ID 引用、已检查前缀的坏行与扫描报告。同 ID 优先引用 archival；空 ID
不合并；空查询或零 `limit` 报错。搜索不写盘、不修复日志、不提炼知识、不自动重注。

扫描默认最多读取 **32 MiB**、检查 **50,000 条非空历史行**（有效、重复、损坏与 marker 都计入）。Rust 可用
`RawHistorySearchOptions::new(limit).with_max_scan_bytes(n).with_max_records(n)` 及同名入口覆盖；CLI 为
`--max-scan-bytes N` / `--max-records N`，零值报错。报告含 `bytes_read`、`examined_lines`、`scan_complete` 与可选的
`incomplete_reason`（`byte_budget` / `record_budget`）。

任一预算耗尽时只搜索已读前缀，命中、`searched_records` 等只是局部值，CLI 返回报告但退出码为 **2**；
不能把不完整的零命中当成归档不存在。预算截开的半行不解析、不误报损坏；没检查到的坏行也不在报告里。
自由函数与 CLI 搜索直接只读扫描，不打开 hub、不取写锁、不触发尾部恢复；并发追加尾部可能需要独占边界再看。
这是逐次词面搜索，不是持久索引、不是语义回忆；只有全权 `MemoryHub`、自由函数和宿主 CLI 提供，能力令牌拒绝，
线协议 v10 没有增加该命令。

## 3. 宿主擦除协作与有界扫描

### Basalt 宿主协作脚本

Core 的 `verified_clean` 只核对自己的持久副本，不知道模型 KV／提示缓存。`scripts/erase-with-basalt.mjs` 为
Basalt 0.12 提供显式协作：调用方必须暂停全部引擎流量、`--i-own-engine` 自述独占并确认只有一个 loaded 模型。
执行顺序为 Core erase → 引擎 cache clear → unload 并确认 loaded=false；`--reload` 还会确认 loaded=true。

破坏性动作前先在 workspace 外原子写入待处理意图，默认 `<workspace>.agfm-host-erase.json`，每个确认阶段才推进。
**以下为 0.11.2 当时行为；缺失状态失败开放已由上方勘误取代，不能照此部署当前 `main`。** 宿主必须在每次推理前运行
`--guard`：无 pending 才退出 0；pending、状态损坏或不可读都退出 2。未完成事务用
`--resume` 从最后确认阶段继续，并识别响应丢失但实际已成功的 unload／reload；`--status` 只读查看。

单独 clear 实测仍复用活动前缀，不能把 HTTP 200 当擦除完成。该流程不是跨资源事务：失败要继续持闸，不绕过 guard；
它不知道绕过闸门的客户端。默认状态文件若被删除，guard 会把缺失当作从未有待处理操作，因此必须保护该存储与备份。
它是 Basalt 专用协作，不是所有引擎、备份、系统日志、显存／交换页或硬件的清零证明。八项 Node mock 故障注入只验证
已知失败分支，不声称实测断电或目录元数据丢失。

### 大文件扫描的边界

- **Core 擦除标识探测**：前置探测和末尾残留扫描按 64 KiB 块读取，用跨块 KMP 同时匹配原始 UTF-8 与 JSON 转义 ID。
  单次打开内存为固定读取缓冲加与 ID 等长的匹配状态，不再随整个文件大小线性增长；命中可提前停止。没命中仍扫描
  全文，擦除各阶段可能重复扫描同一文件，I/O 成本没有消失；不可读文件仍报错，字面匹配看不到压缩、加密或其它编码。
- **doctor JSONL 校验**：staging／archival／访问审计按行流式读取；单行（不含换行）最多校验 8 MiB，恰好 8 MiB
  仍可校验。超过的非空行被完整消费但在内存中不保留该行，报告“未校验，不表示合法”，令 `healthy=false`；
  这是资源边界，不等于确认损坏。超长纯空白仍忽略；坏行原行号与归档类型检查不变。
- 普通 JSON、图／检查点诊断不等于已经获得同样的逐行内存边界。doctor 仍只读、不修复；超过 8 MiB 的合法单行会
  保守标成未校验，需要宿主拆分或另行检查。

## 兼容与升级

- **磁盘**：schema 7 不变，0.11.1 与 0.11.2 可读同一目录，始终单写者，无需迁移。旧于 schema 7 的打开升级规则不变。
- **协议 / FFI**：线协议 v10、28 个命令与 FFI ABI 0.1.0 不变；新检索能力主要是在 Rust 与 CLI，没有给线协议加字段。
- **API**：新增真实计数回调、查询融合、模型可读渲染和原始历史检索及选项／报告类型；旧公开入口保留。
- **行为变化**：默认 `estimate_tokens` 更保守，同样预算可能少装；依赖固定估算数字的测试或阈值需要重校准，需要按模型
  精确计数就用回调。原始历史搜索首次提供即默认受预算约束并可能报告不完整；调用方不能把局部结果当作全量回找。
- **新依赖与运维**：Core 仍是纯 Rust 文件、无网络依赖；可选 Basalt 脚本需要 Node 与已运行的 Basalt 服务，Core 不调用模型。

## 验证结果与未证明边界

- 2026-12-31 发布门禁：格式、严格 workspace clippy、debug／release 全量 `cargo test --workspace --locked`
  均为 **49 个测试目标、330 项通过**，以及示例、文档构建与打包／发布 dry-run；宿主擦除 intent 的八项 Node 测试另计。
- 本轮新增自动回归覆盖：真实计数回调的调用次数／错误／缓存、多查询融合、图渲染、原始历史预算截断与 CLI 退出码、
  擦除流式匹配的逐字节分块与 64 KiB 边界、doctor 超长行与空白行边界。
- 真实模型报告在 [`benchmarks/README.md`](../benchmarks/README.md)：Basalt-Ada Qwen4 的 tokenizer 对照、估算修复后
  续聊验收（14 项通过，淘汰提前到第 9 轮，仍能从完整流水重注并精确恢复）、图证据回读、宿主查询扩展及
  Basalt 擦除探针；报告记录具体模型、输入和结果，不是跨模型质量承诺。
- **没有证明**：所有 tokenizer 的严格上界；仅靠 Core 的 BM25 就能召回任意同义改写；Core 自身能清除任意模型引擎、
  workspace 外副本或压缩／加密日志；真实断电、任意 ENOSPC、内核／硬件故障、Linux／macOS 分支、所有历史二进制升级矩阵
  或长期高负载。没有 LLVM 行／分支覆盖率数字。
- 可复核证据与剩余缺口见[benchmarks 说明](../benchmarks/README.md)和[测试缺口审计](../benchmarks/TEST_AUDIT.md)；
  逐层行为见[使用手册](USAGE.md)，部署与擦除边界见[运行与数据](OPERATIONS.md)。
