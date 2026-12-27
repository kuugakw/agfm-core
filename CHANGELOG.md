# 更新记录

> 按时间倒序记录全部变化。最新发布版本是 **0.8.0**（2026-12-27，crates.io / GitHub Release `agfm-core-v0.8.0`）。
> 发布状态与入口见 [文档索引](docs/README.md)；逐版用户说明见 `docs/release-notes-*.md`。

## agfm-core 0.8.0 — 2026-12-27 · 资源有界、事务一致与检索增强

来源：路线图 0.8（游戏线有界状态 / 恢复隔离经验）以及 0.8 开发期间的检索、协议和 C ABI 增强。本版把原 `main`
预览的全部内容收口为正式发布；核心包版本 `0.7.0 → 0.8.0`，磁盘 schema 仍为 **6**。面向升级用户的总览见
[0.8.0 发布说明](docs/release-notes-agfm-core-v0.8.0.md)。

### 本版重点

- **写侧资源边界**：知识 / Episode 的每命名空间计数、单条持久化字节、合计状态字节与批量长度上限；运行时调整 /
  查询、可选策略持久化；整个 workspace 的只读实际占用快照与高水位准入。它们是有限写侧治理，不是全局硬磁盘配额。
- **事务与恢复**：知识、Episode、概念关系图的 `write_batch` 原子写 / 删，`.agfm-batch-tx` 中断恢复，
  `MemorySession` 令牌作用域批处理，回滚 / 重建失败后的 poisoned 隔离补齐到 `close` 等变更入口。
- **检索与缓存**：知识 / Episode / passage / 图关联有界 LRU，`required_tags`，缓存 df / total_len 与 token / 向量
  postings，最稀有前缀冲突候选与内存索引；固定字符窗口 passage BM25（Rust API / `agfm passage` / `recall --passages`
  / 协议可选响应）、可显式激活并随知识写删自动维护的持久窗口词频索引，以及避免全量逐篇 cosine 的外部向量精确倒排。
- **诊断与运维**：数值 / URL / 开关 / 命名属性（`attribute`）结构化冲突诊断，`agfm recover`，doctor 的中断事务年龄与
  stale 阈值，`agfm usage`；可重复检索基准与万级默认阈值冒烟观测。
- **宿主边界**：协议 v2–v6 共 22 个命令、`ScopedEngineMemory` 与概念图批处理；`agfm-core-protocol` 0.8.0
  （`publish = false`）与 C ABI 预览 `agfm-core-ffi` 0.1.0 随核心 0.8.0 源码提供，不单独发布到 crates.io。
  C ABI 仍是预览，不是生产稳定 ABI 或安全沙箱。

### 兼容性与迁移

- **磁盘 schema 仍为 6**：0.7.0 的 schema 6 workspace 无需迁移，可直接由 0.8.0 打开；升级前仍建议备份。
  0.2.x–0.6.x 二进制不能读写 schema 6。
- 核心 Cargo 版本为 **0.8.0**；之前 `main` 的占位版本 `0.2.1` 从未进入发布包。核心 crate 仍 `exclude = ["protocol"]`，
  发布到 crates.io 的只有 `agfm-core`；协议 / FFI crate 的 `publish = false` 与独立版本不变。
- **协议 v1–v5 请求被拒绝**：客户端必须发送 `protocol_version = 6`；相对 0.7.0 发布的 v1，新增批量写 / 删（含图）、
  `quota_exceeded`、配额读写与 workspace 占用观测。Quota / workspace 观测不改变磁盘格式。
- 0.8.0 是 1.0 前的正式 minor：公开枚举（如 `StructuredConflictKind`）与结果 / 配置结构有增量字段或变体，依赖穷尽
  `match` 或结构体字面量的下游可能需要补分支 / 字段；builder 用法保持。保留的明确边界是：仍无硬配额预留 / 速率限制、
  语义分块 / 向量 chunk index、后台定时清理或投递告警、操作系统级安全沙箱与生产级 C ABI 承诺。

### 验证

- Windows + Rust 1.100.1：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` **261** 项通过；`cargo test --doc --workspace --locked` **12** 项通过；
  `cargo run --example demo --locked`、真实 DLL 的 Python ctypes smoke 与 208 个文档链接检查通过。
- CI 固定 `windows-latest` + Rust 1.85.1；macOS / Linux 未在本次发布验证。`cargo package -p agfm-core --locked`
  与发布包清单核对通过；协议与 FFI 仍在源码 workspace 中随 tag 提供。
- 以下按开发顺序保留 0.8 的全部增量记录；各条中的测试总数是当时快照，最终发布口径以本总览 **261 + 12** 为准。

### 结构化冲突诊断补充非布尔命名属性差异

来源：`structured_conflicts` 已提示数值、URL 与显式布尔开关，但 `默认端口 = 8080 → 9090` 这类
`key=value` / `key:value` 槽位变化没有专门的命名属性提示。本次只在附加诊断中增加域无关的 Attribute 类别。

#### 新增 / 变更

- `StructuredConflictKind` 新增可序列化 `Attribute`（JSON `kind="attribute"`）：规范化正文中显式非布尔
  `key=value` / `key:value` 赋值统一为小写 `key=value`，按排序去重集合放入现有 `before` / `after`。
  值保留内部的 `. - _ % /`、去掉外围标点与尾随句点；如 `默认端口 = 8080` → `默认端口=8080`，
  `ratio=50%`、`default_port=8080`、`timeout=1500`。这是附加的公共响应枚举值，JSON / 协议透传不变。
- 抽取共享 `extract_assignments`；Switch 继续用同一布尔映射并统一 `key=true/false`，布尔赋值不会再成为
  Attribute。纯数字左值（如时间 `12:30`）、含 `://` 的 URL 赋值 / `www.` token、无分隔符普通数字不当作属性；
  不含字母数字的标点值跳过，带空格 / 引号的多词值不解析。不新增领域专用字段，不识别自然语言“默认端口是 9090”
  这类无显式分隔符的槽位。
- 仅在原有 `ExistingDocId` / `SimilarText` 已触发确认时填充，不改 Jaccard 阈值、候选、确认闸门、写入结果或
  `schema_version` / `PROTOCOL_VERSION`。CLI human 输出新增“属性：before → after”；其它类别、排序与输出不变。
- 无新命令 / 配置 / schema 变更，0.8 未发布。该能力是通用诊断，不宣称已完成按槽位触发或语义推理的冲突闸门。

#### 验证

- 新增单元测试 `structured_conflicts_extract_named_attributes_without_duplicating_switches`：中文键带空格赋值、
  数值属性、百分比 / 小数 / 下划线键、URL / 时间 / 布尔排除、before / after 排序与 Switch 保留。
- 扩展 `similar_text_requires_confirmation_and_confirm_updates_with_history`：真实 `NeedsConfirmation` 响应中
  `default_port=8080 → 9090` 同时报告 Number 与 Attribute，且不改变确认结果或原有 Number / URL / Switch 精确断言。
- fmt、clippy workspace all-targets `-D warnings`、workspace **261** 项测试、文档测试、demo、C ABI smoke 与
  文档链接检查通过；同步更新 USAGE / DESIGN（开放问题收窄）/ PROTOCOL / CLI / CHANGELOG。

### 外部向量检索改为按非零维度倒排精确累加

来源：BM25 与哈希向量早已由 token postings 缩小候选，但外部 `query_vector` 仍遍历全部文档，逐篇调用
`text::cosine` 重算查询范数、文档范数与点积。本次补上外部向量自己的精确维度倒排，不引入近似最近邻。

#### 新增 / 变更

- `DocIndex` 新增 `vector_norm_sq: f64`，按原始维度顺序累加平方范数；`KnowledgeStore` 新增
  `external_vector_postings: dimension → Vec<(slot, f32)>`，只为带非零外部向量的文档、只为其非零维度建 posting。
  slot 指向紧凑的 `external_vector_doc_ids`，删除时释放并在下次写入复用，避免为每个维度复制 doc_id 字符串。
  随 `load_inner`、`upsert_doc`（先移除旧索引再添加新索引）、`remove`、`clear_index`、事务回滚后的 Store 重建同步维护。
- Vector / Hybrid 带外部 `query_vector` 时：查询范数只算一次；按维度升序仅遍历查询非零维度对应 postings，
  把 `q[i] * v[i]` 以 f64 累加到文档点积，再用预计算文档范数归一化。只把正点积文档作为外部向量候选，
  零贡献、负余弦、全零查询或正交查询不进入候选（也不被计入 `hidden`）。查询向量维度继续由原
  `validate_vector_dimension` 在任何模式下统一校验，`InvalidInput` 语义与错误文本不变。
- 外部 Vector 模式只取正点积候选；Hybrid 仍并上 BM25 的 token postings，故没有外部向量的 BM25-only 文档、
  带外部向量但只有词面命中的文档都保留。BM25 模式即使带 `query_vector` 仍只走词面通道。精确保留原余弦的
  f64 点积顺序与除数顺序，测试逐 bit 比对 `vector_score`；不改变正分门槛、通道排名、RRF、trust 加权或返回字段。
- 稠密外部向量仍需遍历其非零维度与对应文档，复杂度随共享维度 × 文档数增长；这是精确优化，不是 ANN / 向量压缩。
  无新公开 API / 配置 / schema / 协议 / CLI 参数变化，0.8 未发布。

#### 验证

- 新增 `knowledge::tests::external_vector_postings_accumulate_exact_cosine_and_stay_in_sync`：仅非零维度进入 postings；
  正 / 负点积与原 `text::cosine` 的 f64 bits 完全相同；替换向量移除旧维度、删除与清空同步。
- 新增 `knowledge::tests::external_vector_candidates_preserve_hybrid_union_and_hidden_count`：Hybrid 保留 BM25-only
  命中，不可读命名空间只计 hidden；正交外部查询没有向量候选且 hidden=0。原语料统计单元测试也扩展核对外部倒排。
- 原有外部向量 / 维度 / 检索集成测试保持通过；fmt、clippy workspace all-targets `-D warnings`、workspace
  **260** 项测试、文档测试、demo、C ABI smoke 与文档链接检查通过。

### 已激活持久 passage 索引随知识写删自动维护

来源：上一提交的持久词频索引只能显式全量预构建，之后新增 / 改正文会让该篇缓存失效，需要再次手工重建。
本次增加活动参数清单，让显式激活过一次的索引随获准的知识写删自动维护单篇，不需要每改一条都全量重建。

#### 新增

- `knowledge/.agfm-passage-index/manifest.json`：显式 `build_passage_index` 在全部单篇索引写完后最后原子写
  `{ format, version, passage_chars, overlap_chars }`。只有完整且参数合法的清单才激活自动维护；损坏 / 版本不符只关闭
  自动维护，不影响知识读写或 retrieval 对单篇缓存逐项校验。显式换参数会重写全部单篇并替换清单，之后自动写入跟新参数。
- 活动清单有效时，`upsert_doc` 在知识 JSON 写成功后，对新增 doc 或正文变化按清单参数重新分词并原子刷新该篇文件；
  标签 / 分类 / 确认状态 / 生命周期等不改正文的更新保留原缓存，`remove` 继续删对应文件，知识级 `clear_all` 删整个
  隐藏目录。自动刷新是 best-effort 派生维护：I/O / 序列化失败不回滚已成功的知识写，也不会让知识写入报错；缺失或
  陈旧缓存继续按原规则忽略、由检索内存重建，显式构建可修复。自动刷新沿用知识写已通过的权限 / poisoned / 准入。
- 批量写事务的 `knowledge/` 备份 / 恢复包含隐藏清单与单篇索引：批内先成功新增触发自动缓存、后项失败回滚时，不会
  留下未提交文档的缓存或篡改提交后的缓存。显式构建仍受 poisoned / `workspace_admission_bytes` 约束，普通检索仍只读不写。
- 更新 CLI / API / 运行 / 设计说明与 `MemoryHub::build_passage_index` 注释；无新公开 API、Config 字段、CLI 参数、
  schema 或协议版本变化，`SCHEMA_VERSION` 仍为 6，0.8 未发布。

#### 验证

- `tests/passage_index.rs` 新增自动维护用例：清单内容、新增自动缓存、正文改写自动替换、同正文确认不重写、换参数后
  新文档跟新参数、删除清理；损坏清单只关闭自动维护且显式构建修复；批内成功自动索引后失败回滚，文档与缓存均恢复。
- 原有持久索引用例同步覆盖清单存在与二次复用；fmt、clippy workspace all-targets `-D warnings`、workspace **258**
  项测试、文档测试、demo、C ABI ctypes smoke 与文档链接检查通过。

### 显式预构建的持久化 passage 窗口词频索引

来源：已有按 doc_id 跨查询复用的窗口分词索引，但只在当前进程内，重开后的第一次 passage 查询仍要重新切窗分词。
本次补“显式预构建、后续进程只读复用”的持久派生索引；不让普通查询偷偷写盘，也不把派生索引当成知识事实来源。

#### 新增

- `MemoryHub::build_passage_index(passage_chars, overlap_chars) -> Result<PassageIndexReport>`（顶层导出 report）：
  校验窗口参数后，对当前全部知识（含软归档）逐篇读有效持久索引，或按当前正文重新分词并原子写
  `knowledge/.agfm-passage-index/<safe_doc_id>_<hash>.json`。报告
  `{ passage_chars, overlap_chars, documents, built, reused }`，恒有 `built + reused == documents`。
  每篇只保留最近一次预构建的参数；有效旧索引直接复用，再次构建不重写。该操作受 poisoned 与
  `workspace_admission_bytes` 约束，不修改知识文档、整篇索引、结果 LRU、generation 或查询排序。
- 持久单篇载荷 `{ format, version, doc_id, text_sha256, index_sha256, index }`，内部保存每个固定窗口的
  `{ byte_start, byte_end, tf, len }` 与 `total_len`；`tf` 用有序 `BTreeMap`，校验和稳定。回读同时核对格式 /
  版本、`doc_id`、正文 SHA-256、窗口参数、索引 SHA-256，以及每窗字节区间等于 `passage_ranges`、
  `len == Σtf`、`total_len == Σlen`、token 非空、频次非零。任一不符就忽略，不把损坏 / 陈旧缓存用于评分。
- `search_passages` / 受限 session 的只读路径在同一进程结果 LRU 未命中、需要懒构建内存词频时，若持久目录存在
  则只读尝试加载；缺失、参数不符、正文改写或损坏文件均回退到当前正文分词。普通检索不创建 / 改写缓存文件。
  `search_cache_entries=0` 仍不驻留内存窗口索引，但显式预构建仍可写盘供后续只读加载。
- 正文改写（`upsert_doc`）删除该 doc 的旧缓存；`remove` 删除对应缓存文件；知识级 `clear_all` 删除隐藏目录。
  `clear_all` / 检查点事务把 `knowledge/`（含缓存）作为同一业务目录移动 / 复制，恢复后仍按正文指纹等规则校验。
  持久缓存是派生数据：不进 `QuotaPolicy` 的持久化记录字节，但计入 `workspace_usage().by_area["knowledge"]`。
- CLI 宿主命令 `agfm knowledge build-passage-index [--passage-chars 400] [--passage-overlap 80] [--json]`；
  JSON 输出 report，人类输出 documents / 新写入 / 复用 / 参数。允许列表虽包含 knowledge，但此子命令是增长性写操作，
  带 `--token` / `AGFM_TOKEN` 会被 `PermissionDenied` 拒绝。协议命令 / 字段与 `PROTOCOL_VERSION` 不变。

#### 兼容性 / 范围

- 不提升 `SCHEMA_VERSION`（仍为 6）：隐藏目录不是 knowledge 顶层的 `.json` 文档，旧读取器忽略它；缺少目录等于无缓存，
  损坏或版本不匹配只降低命中率，不影响打开 / 检索正确性。分词算法或载荷形状变化须提升内部
  `PASSAGE_INDEX_VERSION`。每篇只保存最近参数，不自动维护多套参数或历史版本。
- 仍无自动增量持久化、语义分块 / 向量 chunk index；需要更新持久索引时重新显式构建。完整边界见
  [使用手册](docs/USAGE.md) 的 passage 一节与 [设计说明](docs/DESIGN.md) §3.7。

#### 验证

- 新增单元测试核对有效载荷往返、参数 / 区间 / 长度 / 零频次 / 校验和拒绝与知识清空删目录；新增
  `tests/passage_index.rs` 两项：默认检索不写盘、显式构建、重开复用、外部改正文后指纹失效回退并只重建该篇、
  损坏文件不破坏结果且可显式修复、删除 / 清空清理，以及高水位准入下查询可读但不写、预构建被拒且不建目录。
- 扩展 CLI 测试覆盖 build-passage-index 的 JSON / 人类输出、二次复用与归档文档；扩展令牌测试确认宿主命令被拒且
  不创建缓存目录。fmt、clippy workspace all-targets `-D warnings`、workspace **257** 项测试、文档测试、demo 与
  C ABI ctypes smoke 通过。

### 独立 `agfm passage <query>` 命令与 CLI debug 解析栈修复

来源：passage 检索已有 Rust API、协议 `recall.passages` 和 `recall --passages` 入口，但仍没有独立命令；
同时，CLI 的 Clap 命令树在 debug 构建中已接近 Windows 默认主线程栈上限，再增加命令会在生成 / 解析帮助时溢出。
本次补上独立命令，并让参数解析在具名的 8 MiB 栈线程上完成（执行逻辑仍在主线程）。

#### 新增

- `agfm passage <query> [--top-k N] [--category C] [--namespace NS] [--tag TAG]... [--include-archived]
  [--passage-chars 400] [--passage-overlap 80]`：独立固定字符窗口检索，固定 BM25，沿用分类 / 命名空间 / AND 标签 /
  归档过滤；`--top-k` 限制窗口条数，同一文档可多个窗口。`--json` 输出顶层 `PassageHit` 数组，人类输出显示文档、
  分类、命名空间与可回查的 `bytes start..end`。参数仍由核心校验（0 窗口、重叠不小于窗口返回普通错误）。
- 与 `recall --passages` 共用 `report_passage_hits` 输出函数；原有 `recall --passages --mode bm25` 行为兼容不变。
  CLI 令牌允许列表加入 passage；带 `--token` 时经受限 session，只返回可读命名空间的窗口且不提供 hidden 计数。
- `parse_cli()` 在 8 MiB 栈的 `agfm-arg-parse` 线程调用 `Cli::parse`，主线程继续运行原逻辑；修复 debug 构建
  `--help` / 普通命令在增加 passage 命令后于主线程栈溢出，不改变参数、输出或退出码契约。

#### 兼容性 / 范围

- 不改变磁盘 schema、核心 Rust API、协议命令 / 字段 / `PROTOCOL_VERSION`，不提升 crate 版本，也不发布 0.8。
- CLI 文档、使用手册、设计说明及 Hub / session 的 passage 注释同步：结果与窗口词频索引各自有界且由
  `search_cache_entries` 控制；仍无持久化 chunk index / 语义分块。

#### 验证

- 新增 `cli_passage_search_supports_filters_offsets_json_and_archived`：帮助可用、分类与 AND 标签过滤、窗口 / 偏移与
  原文切片一致、JSON 与人类输出、非法窗口参数、归档过滤；扩展 `cli_namespace_capability_token_flow` 覆盖受限令牌与
  宿主全权两种视角的独立 passage 搜索结果。
- fmt、clippy workspace all-targets -D warnings、workspace 254 项测试、文档测试、demo、C ABI ctypes smoke 与文档链接
  / anchor 检查通过。

### 运行时启用 / 调整 workspace 写入门槛

来源：上一提交的 workspace 高水位准入只能在构造 `Config` 或 CLI 环境变量时设定；长生命周期宿主要临时调高、
调低或关闭门槛只能重建 Hub（会释放 workspace 锁并重建内存索引）。本次补当前句柄的运行时调整，不改变持久化策略。

#### 新增

- `MemoryHub::set_workspace_admission_bytes(&mut self, limit: Option<u64>) -> Result<()>`：
  `Some(bytes)` 启用 / 替换门槛，`None` 关闭；`Some(0)` 返回 `Config` 错误且旧门槛保持不变。成功只修改当前句柄的
  `Config.workspace_admission_bytes`，立即影响后续增长性写入，不写盘、不持久化、不触发配额账本重算，也不改变
  `QuotaPolicy`；重新打开仍以 `Config` / `AGFM_WORKSPACE_ADMISSION_BYTES` 为准。仍受 `ensure_usable` 约束。
- 扩展现有 `quota_batch` 用例（总数仍 253）：门槛生效且当前占用已超限时，`Some(0)` 不改现状、增长仍被拒；
  `None` 关闭后同一句柄写入成功；再设到当前 `workspace_usage().total_bytes` 后下一次增长又被拒绝。
  fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### passage 窗口分词索引缓存，跨查询复用

来源：passage 结果 LRU 只复用相同 query / 选项的重复查询；换一个查询词仍会为所有命中过滤的文档重新切窗，
每窗再次分词并在平均长度计算 / 打分两遍中重复做。长文档多、查询词变化时这是主要浪费。

#### 新增

- `KnowledgeStore` 新增进程内 `passage_index: RefCell<HashMap<String, PassageDocIndex>>`。按 doc_id 懒构建，
  缓存该篇在当前 `passage_chars / overlap_chars` 下的窗口 `{byte_start, byte_end, tf, len}` 与 total_len。
  同一查询选项的 LRU 未命中或不同查询词可复用已有窗口词频；第一遍平均长度直接求 total_len，第二遍仅做 BM25
  打分 / 排序 / 截断，不再重新 tokenize。文档语料 df / N、trust 权重和过滤继续按当前查询计算，评分与输出不变。
- 窗口参数变化时检测 `passage_chars / overlap_chars` 不匹配并重建该文档的索引；`invalidate_search_cache` 在知识
  写入 / 删除 / 元数据 / 归档 / 清空等变更时同时清空整篇结果、passage 结果和窗口分词三个知识缓存。仅缓存当前
  过滤后访问到的文档；`search_cache_entries=0` 时既不保留结果 LRU 也不保留窗口分词索引，保持无缓存语义。
  不持久化、不跨进程，不增加磁盘 schema 或新协议字段；它仍不是持久化 chunk index。
- 扩展现有知识长文档用例（总数仍 253）：同一日志首次 100/20 后再查 50/10，断言窗口长度和结果确实按新参数重建；
  删除临时文档后以相同 doc_id 写入完全不同的正文，再查旧 query 不得命中该 ID、新 query 命中新正文，验证索引失效；
  `with_search_cache_entries(0)` 下重复 passage 查询仍返回相同非空结果。fmt / clippy / 253 测试 / 文档测试 /
  demo / ctypes smoke 通过。

### workspace 高水位写入门槛（可选准入闸门）

来源：现有 `QuotaPolicy` 只覆盖知识 + Episode 的计数 / 单条 / 合计字节 / 批长度，`workspace_usage` 是只读观测；
staging、snapshot、checkpoint、概念图、访问 / 决策 / 行为 / 上下文等写入没有统一空间边界。本次补 opt-in 的全局
写入门槛，让达到上限后的增长性写入被明确拒绝，同时保留读取与缩容 / 恢复路径。

#### 新增

- `Config.workspace_admission_bytes: Option<u64>`（默认 `None`；builder `with_workspace_admission_bytes(u64)`）。
  `Some(0)` 是 `Config` 错误。启用后，可能增长的 Hub 方法在写入前调用 `workspace_usage()` 重新测整个 workspace 常规
  文件逻辑字节和；达到或超过门槛返回 `QuotaExceeded`（协议映射仍为 `quota_exceeded`），不改内存 / 不写盘。
- 受检增长入口：stage（含 stage_*）、create_snapshot、create_memory_checkpoint、remember、confirm_knowledge、
  update_knowledge_metadata、reinforce_knowledge、`sweep_lifecycle(apply=true)`、upsert_concept、relate、record_episode、
  retract_episode、correct_episode、remember_from_episode、consolidate_episodes、create_namespace、grant_capability、
  review_decision、register / activate / complete_behavior、add_to_context，以及包含任何非删除操作的 `write_batch`。
  纯删除型 `write_batch`（RemoveKnowledge / RemoveEpisode / RemoveConcept / Unrelate）不被门槛阻止。
- 读取、检索、删除知识 / Episode / 概念 / 关系、删快照 / 检查点、撤销能力、retire_behavior、归档与 full_cleanup /
  clear_all、只读型 restore_snapshot / restore_memory_checkpoint、set_quota_policy（含持久化策略文件）不被入口阻止。
  `clear_context` 本身不设门槛，但默认自动快照属于增长写入；接近 / 超限时需要显式关闭自动快照或先释放空间。
- **语义是准入闸门，不是绝不超过的硬上限**：检查时低于门槛的一次写入 / 批事务 / 快照副本仍可能跨线（事务备份也可能
  临时增大占用）；之后增长性写入被拒绝。它与 `QuotaPolicy` 独立，不改变后者账本 / 协议 `get_quota` / 默认关闭行为。
- CLI：`AGFM_WORKSPACE_ADMISSION_BYTES=<bytes>` 为 `agfm` 命令设置同一门槛；非整数 / 空值报配置错误，`0` 由配置
  校验拒绝。doctor 的只读诊断仍在构造 Hub 前执行。协议 v6 不加字段 / 命令；Rust 可用 `EngineMemory::open_with_config`
  传入该 `Config`，已打开的原生 Hub 可用 `set_workspace_admission_bytes` 运行时调整（见上一条）。
- 扩展现有 `quota_batch` 与 CLI 集成用例（总数仍 253）：达到 `total_bytes` 时拒绝 remember 且无数据 / 批事务残留；
  超限下仍能读取；纯删除 batch 成功释放空间后恢复写入；线下创建检查点跨线后仍可默认保护式 restore 并保留数据；
  CLI 环境变量拒绝 JSON 错误与只读 recall 成功。Config 单元测试覆盖 `Some(0)` 拒绝与 builder 读回。
  fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### 协议 recall 可选返回 passage，无需升版本

来源：passage 检索已有 Rust API / CLI，但非 Rust 宿主与 C ABI 只能走协议 `recall`，不能选择窗口级结果。本次在 v6
的现有 `recall` 上做可选字段扩展，不增加命令、不提升 `protocol_version`。

#### 新增

- `RecallParams` 新增 `passages: bool`（默认 false）、`passage_chars: Option<usize>`（默认 400，仅 passages=true 生效）、
  `passage_overlap: Option<usize>`（默认 80，仅 passages=true 生效）。`passages=true` 时必须 `mode=bm25` 且无查询向量，
  否则核心返回 `invalid_input`；沿用 top_k（限制窗口数）、category / namespace / required_tags / include_archived。
- `EngineReply::Recalled` 新增 `passages: Option<Vec<PassageHit>>`（None 时跳过序列化）。passages=false 时旧响应字段与
  以前完全一致；passages=true 时 `hits` 为空数组、`passages` 为窗口数组。旧客户端可继续忽略新字段；Rust 模式匹配需
  用 `..` 或显式包含新字段（typed 0.8.0 预览 API 变更，线协议版本仍 6）。
- `EngineMemory` 全权调用 `MemoryHub::search_passages`；`ScopedEngineMemory` 调用 `MemorySession::search_passages`，
  只返回可读命名空间窗口，不携带 hidden 计数；显式未授权 namespace 返回 `permission_denied`。C ABI 预览已有通用
  `execute_json`，无需新签名即可透传 passage 请求 / 响应。
- 验证：扩展现有 protocol 集成测试（仍 12 项）：旧 recall 响应不含 passages 字段；BM25 + 窗口大小 / 重叠 / required_tags
  返回窗口且 hits 为空；默认 hybrid 拒绝；受限句柄只返回 alpha 窗口、显式 beta namespace 为 permission_denied。
  Python ctypes smoke 也真实调用 DLL 完成 remember → passage recall，核对 hits=[] 与 PassageHit 内容。
  包 / 线版本 / 22 命令 / schema 均不变；fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### passage 检索增加独立 LRU 与 CLI 入口

来源：上一提交的固定窗口 passage 检索每次重复查询都会重新切窗、分词并做两遍扫描；而且只有 Rust API，CLI 无法直接使用。
本次复用 `search_cache_entries`（默认 32，0 关闭）给 passage 结果独立 LRU，并把同一能力接到 `agfm recall --passages`。

#### 新增

- `KnowledgeStore` 新增内部 `PassageSearchCache`（独立队列，按 LRU 命中移到队尾、超容量淘汰最旧），缓存 `Vec<PassageHit>`；
  与整篇 `SearchCache`、Episode、图关联缓存互不共用条目。键含 query、解析后 top_k、category、namespace、规范化
  required_tags、include_archived、可读命名空间集合、passage_chars 与 overlap_chars；`mode` / `query_vector` 固定为
  BM25 / None。任何知识写入 / 删除 / 清空沿用 `invalidate_search_cache` 同时清空整篇与 passage 两个队列；不持久化。
- CLI：`agfm recall <query> --passages --mode bm25 [--passage-chars 400] [--passage-overlap 80]`（`--passage-chars`
  缺省 400、`--passage-overlap` 缺省 80）。`--top-k` 在 passage 模式限制窗口数；沿用 `--category / --namespace /
  --tag / --include-archived`，`--token` 走受限 `MemorySession::search_passages`。`--json` 输出 `PassageHit` 数组；
  文本输出含 doc_id / category / namespace / 分数 / 字节区间 / 窗口原文。非 `--mode bm25` 明确报错，不静默切换模式。
  修复实验中发现 clap 的 `default_value_t` 与无效 `--mode` 组合引发栈溢出：passage 选项改用 `Option<usize>` 在命令
  分支内解析默认值，无效模式仍正常返回 clap 退出码 2。
- 默认整篇检索、passage 评分 / 排序 / 过滤 / 权限语义不变；仍未接入协议 / FFI，未做持久化 chunk index。
- 扩展现有知识长文档与 CLI 用例（仍 253）：重复查询命中缓存；新增 / 删除文档后缓存结果失效并立即反映新窗口；
  CLI JSON passage 输出字段、窗口内容、字节上限与默认 hybrid 拒绝。
- USAGE / DESIGN / OPERATIONS / CLI / config 注释 / CHANGELOG 同步；fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### 长文档固定窗口 passage 检索（Rust API）

来源：长文档被作为一个整篇 BM25 文档索引，只返回围绕命中词的 160 字符 `snippet`；查询到的文档再长，调用方也看不出来
哪个窗口才是真正相关。本次先提供显式 passage 检索，不改变默认 `search` / 索引格式。

#### 新增

- 新公开 `PassageHit { doc_id, namespace, category, bm25_score, score, passage, byte_start, byte_end }`；
  `MemoryHub::search_passages(query, &options, passage_chars, overlap_chars)` 与
  `MemorySession::search_passages(...)`（只在令牌可读命名空间内返回，不提供 hidden 计数）。
- 固定 Unicode 字符窗口：按 `passage_chars` 切分，相邻窗口重叠 `overlap_chars` 个字符；校验
  `passage_chars > 0`、`overlap_chars < passage_chars`。`passage` 是原文片段，`byte_start..byte_end` 为原文 UTF-8
  字节半开区间，可直接 `doc.text[byte_start..byte_end]` 取回同一片段。
- 每个窗口独立计算 BM25：窗口内词频、窗口平均长度（匹配过滤后的全部窗口）、文档语料级 IDF，最终 `score` 乘文档
  trust 权重；沿用 category / namespace / required_tags / include_archived 过滤。`top_k` 限制窗口条数（同一文档可多窗口），
  按 score 降序、doc_id、byte_start 升序。
- 仅支持 `SearchMode::Bm25` 且 `query_vector = None`；其它模式返回 `InvalidInput`。passage 只索引正文 `text`，不把 tags /
  category 当窗口内容；不做结果缓存、不持久化、不改变默认检索评分 / 排序 / snippet，也未接入协议 / CLI。
- 扩展现有长文档与 access control 用例（仍 253）：窗口命中词、窗口长度上限、字节区间与原文一致、命中不在首窗口、
  无关查询为空、非法窗口 / 重叠 / Hybrid 模式拒绝，以及受限 session 不返回不可读命名空间 passage、显式越权 namespace 拒绝。
- USAGE / DESIGN / CHANGELOG 同步；fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### Episode 检索支持 required_tags 标签过滤

来源：知识检索上一提交已有 `required_tags`，Episode 虽把 `tags` 纳入词面索引，`EpisodeSearchOptions` 仍不能要求
命中的事件必须带指定标签。本次补齐同义过滤，复用同一语义。

#### 新增

- `EpisodeSearchOptions.required_tags: Vec<String>`（默认空）+ `.require_tag(tag)` / `.require_tags(iter)`。
  请求标签先 trim、排序去重；空白标签返回 `InvalidInput`。多个标签为 AND（全部精确匹配 Episode.tags，大小写敏感）。
  过滤在词面评分 / 浏览候选前生效，可与 participants / roles / kind / importance / 时间 / namespace / 生命周期任意组合；
  `hidden` 只统计同时满足全部过滤（含标签）的不可读命名空间候选。
- Episode 检索缓存先用规范化后的选项构建 `EpisodeSearchCacheKey`，所以 `--tag " release "` 与 `"release"` 共享条目，
  而未过滤 / 不同标签集合 / 缺失标签结果不会串用；缓存容量、失效与不持久化语义不变。
- 协议 v6 `SearchEpisodesParams` 新增可选 `required_tags`（serde default，空数组省略序列化），旧请求省略同空；
  CLI `agfm episode search --tag TAG` 可重复，多个 `--tag` 为 AND；线协议版本 / crate version / 命令数不变。
- 扩展现有 `tests/episode.rs`、协议 `search_episodes` JSON 与 `tests/cli_episode.rs` 用例（总数仍 253）：单标签命中、
  两标签 AND、缺失标签为空、标签与 namespace 组合、trim 规范化、空白标签 InvalidInput，以及 CLI 重复 flag 与协议映射。
- USAGE / DESIGN / PROTOCOL / CLI / CHANGELOG 同步；fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### 知识检索支持 required_tags 标签过滤

来源：`KnowledgeDoc.tags` 已进入词面索引，也能用标签词检索，但调用方无法要求“命中文档必须带有某些标签”
（例如只看 `network` 或同时 `network` + `retry`），只能检索后自行过滤并拿到被截断 / 不完整的结果。

#### 新增

- `SearchOptions.required_tags: Vec<String>`（默认空），builder `.require_tag(tag)` / `.require_tags(iter)`。
  多个标签之间是 AND：文档必须包含每一个要求标签。比较前对请求标签 trim、排序去重，再与文档已存储标签做
  大小写敏感的精确匹配；任一请求标签为空白整次检索返回 `InvalidInput`。
- 过滤在候选进入 BM25 / 向量评分前生效，三种 SearchMode 一致；`hidden` 也只统计同时满足
  category / namespace / required_tags / 生命周期过滤的不可读命名空间文档，标签不匹配的不可读文档不计数。
- 知识检索 LRU 的 `SearchCacheKey` 加入规范化后的 `required_tags`；未过滤、不同标签集合、缺失标签的负结果
  不会相互复用。不改变评分 / 排名 / `top_k` / snippet 规则，不持久化。
- 协议 v6 的 `RecallParams` 新增可选 `required_tags`（serde default + 空数组跳过序列化）；旧请求省略等同空，
  不提升 protocol_version / crate 版本；CLI `agfm recall --tag TAG` 可重复，多个 `--tag` 为 AND。
- 扩展现有 knowledge search / protocol recall / CLI recall 测试（仍 253）：标签命中、缺失标签为空、两标签 AND、
  单标签缺失不命中、重复 / 带空白标签规范化，以及未过滤 / 不同标签缓存不串用；协议 JSON 与 CLI 重复 flag 映射。
- 文档同步 USAGE / DESIGN / PROTOCOL / CLI / CHANGELOG；fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### 图关联结果加入代次驱动的有界 LRU

来源：`associate` 每次都要先做概念图遍历，再扫描全部知识文档匹配 `concepts`；重复的同一查询之前完全重算。
本次复用 `Config.search_cache_entries`（默认 32，`0` 关闭），在 `MemoryHub` 为图关联联查结果增加独立的 LRU。

#### 新增

- `MemoryHub` 新增内部 `AssociationCache`：同样命中移到队尾、超容量淘汰最旧。键含原始 query、完整
  `AssociationOptions`（新增 `PartialEq` derive；f64 按原值比较）、可读命名空间集合，以及
  **graph_generation / knowledge_generation**。缓存完整 `AssociationResult`（concepts + knowledge）；
  不同 options / 可读范围不会串用。
- `GraphStore` 每次成功的 upsert_concept / remove_concept / relate / unrelate / reset_after_clear 增加 generation；
  `KnowledgeStore` 每次成功 upsert_doc / remove / clear_index 在清检索缓存时增加 generation。因此图或知识任一变化，
  同一 key 自动失配；无需手工遍历所有 Hub 写入口。`MemoryHub` 在检查点恢复替换 Store、write_batch 回滚重载 Store 后
  额外清空关联缓存（新 Store generation 从 0 开始）。
- generation 是实例内内存计数，不持久化、不影响 schema / 结果 / 排序；选项仍先 `validate()`，失败不入缓存、错误
  不伪装为命中。缓存仅进程内，不跨层共用条目数（知识 / Episode / 图关联各自最多容量条）。
- 扩展现有 graph association 用例（仍 253）：默认 options 连续两次相同结果；relate 直达捷径后旧两跳缓存不复用，
  新结果包含 d；remember 带 `concepts=["a"]` 后出现关联知识；remove 后同一 query 不再返回该文档。
- 文档同步说明缓存键 / 失效与配置适用范围；fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### 冲突结果附带数值 / URL / 开关差异

来源：相似 / 显式覆盖冲突返回 `similarity` 与 `conflict_reason`，但调用方只能自行比较正文；插件已有的
数值 / URL / 开关变化提示尚未进入核心结果。本次把它作为**附加诊断**加入确认结果，不改变任何拦截 / 确认规则。

#### 新增

- 公开类型 `StructuredConflictKind { Number, Url, Switch }`、`StructuredConflict { kind, before, after }`；
  `RememberResult` 新增 `structured_conflicts: Vec<StructuredConflict>`（空时序列化省略）。只有已返回
  `ExistingDocId` 或 `SimilarText` 的结果才可能非空；`status / similarity / conflict_reason / doc` 与磁盘行为不变。
- 提取口径：
  - Number：规范化文本中的 ASCII 数字串，保留前导负号、小数点分段和尾随 `%`（`1.2.3` 保持整体）；
  - Url：`http://`、`https://` 或 `www.` 开头的 token（`www.` 不重复抽取 URL 内部的那个），去掉外围标点；
  - Switch：空白 / 逗号 / 分号分隔的显式 `key=value`、`key:value` 或中文冒号赋值，值映射
    `true/false`、`on/off`、`yes/no`、`enabled/disabled`、`1/0` 及对应中文为 `key=true` / `key=false`；
    无显式赋值的普通布尔词不算。before / after 各类均排序去重；仅在分类值集合不同时加入该 kind。
- 局限：这是词面启发式，不是语义 diff；URL 中数字也可能同时进入 Number，单位变化 / 改写 / 无显式赋值的开关
  可能检测不到。它不扩大或缩小 Jaccard 闸门，不自动确认、不写待确认队列；阈值 0 时也不会凭空做全量结构比较。
- CLI `remember` 人类可读的 `needs_confirmation` 输出会逐项显示 `结构化取值差异：- 数值: 旧 → 新`；
  `--json` / 协议 / FFI 直接透传新增的可选字段（协议版本与命令数不变）。核心 `lib.rs` 导出两个新类型。
- 扩展现有 knowledge_search 测试（仍 253）：同一英文句仅改端口 8080→8081、URL `/alpha`→`/beta`、
  `auto_sync=true→false`，断言三类 before / after 与 kind 顺序，同时原 `SimilarText` / 拦截行为保持；
  普通无结构差异的相似返回该列表为空。fmt / clippy / 253 测试 / 文档测试 / demo / ctypes smoke 通过。

### Episode 检索也使用有界 LRU 结果缓存

来源：`search_cache_entries` 上一轮只缓存知识检索；Episode 的 `search` / `search_scoped` 仍每次过滤、打分并
构造完整命中。用同一个配置上限为 Episode 增加独立 LRU（两层各最多保留容量条），不改变默认 32 / 0 关闭语义。

#### 新增

- `EpisodeSearchOptions` 增加 `PartialEq, Eq, Hash`；新增 `EpisodeSearchCacheKey`：原始 query、解析后的 top_k、
  完整选项（namespace / participants / roles / location / kind / 时间范围 / min_importance / include_withdrawn）、
  可读命名空间集合。`EpisodeSearchOutcome` 连同 `hidden` 一起缓存，权限范围不会串用。
- `EpisodeStore` 持有与知识同型的有界 LRU（命中移到队尾、超容量淘汰最旧）。宿主全权 `search` 改走
  `search_scoped(..., None)` 以共享缓存，返回的 `Vec<EpisodeHit>` 不变；`search_scoped` 的权限过滤与 hidden 不变。
- 失效：`upsert_episode`（record / retract / correct）、`remove`、`load_inner`（重载）与 `reset_after_clear`
  清空缓存；记录 / 撤回 / 更正 / 删除 / 清空不等下一次查询。缓存仅内存、不持久化、不跨进程，不缓存知识 / 图查询到同一队列。
- 配置字段 / 默认值不变，仅语义扩到两层；`Config` 文档、使用 / 运行 / 设计 / 变更记录同步。
- 扩展现有 `tests/episode.rs` 检索用例：查新 query 得到空并缓存负结果 → record 后同 query 立刻命中该条（连续两次）
  → remove 后立刻为空；测试数仍 253，API 结果 / 协议 / schema / 版本 / 命令数不变。

### 检索基准关闭结果缓存并补万级默认阈值观测

- `examples/retrieval_bench.rs` 显式 `.with_search_cache_entries(0)`：示例先跑 10 次 warmup，再对相同查询序列计时；
  默认 LRU 会让部分正式计时变成缓存命中，因此关闭缓存，所有延迟都测冷查询的候选评分 / 命中构造。LRU 语义另由测试覆盖。
- Windows + Rust 1.100.1 release 一次 `10000 50 10 0.6`（LRU 关闭）：10000 条建成、setup **153.11s**；
  50 次冷查询、top_k=10、空结果 0、每模式返回 500 条：BM25 mean 25.68ms / p50 26.99 / p95 28.26ms，
  向量 21.45 / 21.32 / 22.36ms，hybrid 25.28 / 25.17 / 26.10ms。
- 同主机另一次开启 LRU 的 warmup 重复查询运行 setup=162.62s（setup 不做检索、不受缓存影响，仅显示负载波动）。
  更早默认阈值 0.0 的 10k 建库观测为 359.53s → 200.16s；这些都是不同时间 / 主机负载下的单次合成语料观测，
  不能作为固定提速、生产 SLA 或十万级 / 外部 embedding / 真实语料验证。
- 仅改基准配置与 docs，不改运行时 API / 默认缓存 / 协议 / 版本 / 测试断言；验证 fmt / clippy / 253 测试 / 文档链接 / demo 通过。

### 中断事务残留年龄与阈值告警

来源：`doctor` 能报告未恢复的 `.agfm-restore-tx` / `.agfm-clear-tx` / `.agfm-batch-tx`，但此前所有残留
只有同一条提示、没有年龄与“长期未处理”标记。本次加入阈值告警元数据，只读、不改变恢复策略。

#### 新增

- `HealthIssue` 新增 `age_seconds: Option<u64>` 与 `stale: bool`。非事务问题分别为 `None` / `false`；
  `transactions` 问题优先用清单 `created_at`（RFC 3339）计算年龄，缺失或不能解析时退回事务目录修改时间；
  年龄无法确定则 `age_seconds=None, stale=false`。同一份报告中的 `stale` 在 `age_seconds >= 告警阈值` 时为 `true`。
- 默认阈值 `DEFAULT_TRANSACTION_RESIDUE_ALERT_AFTER_SECONDS = 3600`；新增
  `diagnose_workspace_with_transaction_alert_after(workspace, seconds)` 可指定阈值，`diagnose_workspace` 与
  `MemoryHub::doctor()` 用默认值。CLI `agfm doctor --stale-transactions-after SECONDS`（默认 3600）透传该阈值。
- 阈值**只影响 `stale` 标记与 `message` 中的年龄 / 阈值提示**：任何残留仍使 `healthy=false` 且退出码 2，
  `doctor` 仍只读不清理；`recover` 仍正常打开完成全部恢复。未实现定时后台清理 / 自动删除 / 外部告警投递。
- 协议、FFI、命令数、核心版本、schema 均未变；仅 Rust 诊断 API 与 CLI doctor 选项扩展。测试数仍 253：
  扩展现有体检用例（旧 `created_at` 的残留 `age_seconds >= 3600, stale=true`，阈值 `u64::MAX` 时 false）与
  CLI 用例（`--stale-transactions-after 0` 将无清单孤儿目录标为 stale，仍退出 2；随后 `recover` 清理）。

### 知识检索结果增加有界 LRU 缓存

来源：重复的完全相同 `recall`（尤其 hybrid 对候选全量评分 + 构造命中）每次都重算；前几轮已把单次查询降到
约 3ms 级，但重复查询没有复用。新增按完整语义键区分、按容量淘汰的进程内 **知识检索结果缓存**；
不持久化、不改 API 响应或排序。

#### 新增

- `Config::search_cache_entries: usize`（默认 **32**；builder `with_search_cache_entries`，`0` 关闭）。
  `KnowledgeStore` 持有 `RefCell<SearchCache>`：`VecDeque<(SearchCacheKey, SearchOutcome)>`，命中把条目移到
  队尾，写入时先移除同键、超过容量 pop_front；缓存容量只影响重复查询成本，不影响结果内容。
- 完整键：原始 query、解析后的 `top_k`、category、namespace、mode、`query_vector`（按 f32 bits）、
  include_archived、可读命名空间集合（`Option<Vec<String>>`，无权限集合与有限集合区分）。因此外部向量 /
  hybrid / BM25、归档开关、分类 / 命名空间过滤和令牌可读范围不会串用缓存；`SearchOutcome.hidden` 一同缓存。
- 失效：`upsert_doc`（新增 / 替换 / confirm / update_metadata / reinforce / lifecycle 归档）、`remove`、
  `clear_index`（清空 / 重建 / reset_after_clear）都清空缓存；不命中的 remember 不变更数据也不清缓存。
  缓存只在内存内，重开为空；不覆盖 Episode / 图检索，不持久化、无 TTL、不是跨进程缓存。
- 扩展现有 knowledge_search 用例（不增测试数，仍 253）：容量设为 1，重复查询命中后 confirm 覆盖正文必须立刻
  看到新 token、旧 token 结果消失；删除后再查必须为空。配置 / 响应 / 协议 / schema / 版本 / 命令数不变。
- 验证 fmt / clippy workspace all-targets、253 测试、文档测试、demo、ctypes smoke 与 docs 链接检查通过。

### 相似冲突改用 Jaccard 最稀有前缀候选

来源：上一项已用全部正文 token 的 postings 并集取候选，但常见词会把候选扩大到几乎所有文档。对正阈值 t，
无需并集全部 token 的 postings；按全局 token 频率排序后，只看新集合的“最稀有前缀”仍保证不漏候选。

#### 优化

- `KnowledgeStore::best_similar_doc` 仍按阈值 > 0 分支：令新正文 token 集合 `A` 大小 a、`required = ceil(t*a)`，
  将 A 的 token 按 `(postings 数量, token 文本)` 升序（postings 数量也含 tag / category，但只需是一个确定的
  全局顺序），只并集前 `a - required + 1` 个 token 的 postings 作为候选。候选 `B` 若 Jaccard ≥ t，则必有
  `|B| ≥ t*a` 且交集至少 `t/(1+t)*(a+|B|) ≥ t*a ≥ required`；若 A 的前缀 token 都不在 B 中，交集最多
  `required - 1`，矛盾。因此前缀候选仍是完整超集，随后仍对候选的 `body_tokens` 算完整 Jaccard。
- 新集合中语料未见过的 token 的 postings 为空、排在最前；它们确实占用 A 的长度，前缀仍按证明取，不会误放宽。
  阈值 0 仍跳过相似检测；同文 canonical 去重、namespace / category / 归档范围、同分 doc_id 顺序均未变。
- `tests/knowledge_search.rs` 现有相似确认用例补一个带语料全新 token 的前缀回归：新集合最稀有前缀含该无 posting
  的 token，仍须命中 8/9 重叠的旧文档；测试数仍 253。
- 同一阈值语料 `2000 100 10 0.6` 复测：2000 条建成，setup **13.78s**（上一版 17.63s，约 -22%；主机负载有波动）。
  该次查询均值 BM25 3.48ms / 向量 4.01ms / hybrid 4.54ms 高于上一轮，属主机波动，只作观测。
- 未改变 API / 协议 / 版本 / 命令数 / 磁盘格式；全量 fmt / clippy / 253 测试 / demo / docs 检查通过。

### C ABI 增加非 Rust 宿主的 ctypes 烟测

来源：FFI 集成测试与导出符号验证都在 Rust 内调用，尚未从一个非 Rust 运行时实际加载 `cdylib` 验证导出、
字符串所有权、`out_len` / NUL 与错误返回。无需引入 C 工具链，Python 标准库 `ctypes` 即可作为宿主冒烟。

#### 新增

- [`protocol/ffi/tests/c_abi_smoke.py`](protocol/ffi/tests/c_abi_smoke.py)：不依赖第三方包的 Python 3 脚本，
  定位 `target/{debug,release}` 下的 cdylib（也可显式传入路径），用 `ctypes` 调用 DLL 导出。验证：
  - `agfm_protocol_version()` 返回 `6`；
  - 全权打开，`status` 响应为非空 JSON、`ok:true`、`out_len` 等于 UTF-8 字节数且末尾为 NUL；
  - 空句柄调用返回 JSON `ok:false`；
  - 同一 workspace 的第二个句柄失败，`out_error` 返回可释放的非空 UTF-8 错误；
  - 坏令牌的受限打开失败，同样通过 `out_error` 返回错误；
  - 每种返回字符串都由非 Rust 一侧按长度读取并用 `agfm_string_free` 释放。
- 在 Windows `target/debug/agfm_core_ffi.dll` 上实跑通过：`protocol_version=6`、status 673 字节、
  busy 错误 101 字节、坏令牌错误 58 字节。没有修改 FFI ABI / 核心 / 协议 / 版本 / 测试总数（仍 253）。
- FFI README / 运行说明 / 设计边界同步：现在已有真实 DLL 的非 Rust ctypes 验证，但仍未使用 C 编译器，
  macOS / Linux 产物和真实 C 代码联调仍未验证；没有新增 CI 任务。

### 可选 C ABI 预览 `agfm-core-ffi`

来源：协议 crate 提供 Rust 类型化 / JSON 入口，但非 Rust 宿主仍需自己写 `extern "C"` 适配。新增一个可选的
独立 workspace crate `protocol/ffi`（包名 `agfm-core-ffi`，`publish = false`，版本 `0.1.0`）把 JSON 信封
封成最小的 C ABI；核心与协议语义不变，仍只提交、未发布。

#### 新增

- `crate-type = ["rlib", "cdylib", "staticlib"]`；头文件
  [`protocol/ffi/include/agfm_core_ffi.h`](protocol/ffi/include/agfm_core_ffi.h) 导出六个函数：
  `agfm_protocol_version`、`agfm_engine_open(path, out_error)`、
  `agfm_scoped_engine_open(path, token, out_error)`、`agfm_engine_execute_json(engine, request, out_len)`、
  `agfm_engine_free`、`agfm_string_free`。句柄对 C 是不透明指针，内部包装 `EngineMemory` /
  `ScopedEngineMemory`；协议版本仍 v6、22 个命令不变。
- 所有字符串为 NUL 结尾 UTF-8；`out_len` 不含 NUL。执行成功或协议失败都返回分配的 JSON，用
  `agfm_string_free` 释放；打开失败返回 NULL 并通过 `out_error` 给出分配的 UTF-8 错误（`out_error` 可空）。
  FFI 误用（空句柄 / 请求、非法 UTF-8）返回 `{"ok":false,"error":"..."}`；边界 panic 被捕获为 JSON / 错误。
  同一句柄不可并发调用；这不是操作系统沙箱 / 进程隔离，也没有 ABI 版本协商或回调泵。
- 新增 `protocol/ffi/README.md` 说明所有权、错误、线程、安全边界、构建产物和 C 示例；同步协议 / 设计 /
  运行 / README 的边界说明与测试总数。
- 新增 2 项 FFI 集成测试：全权句柄验证版本 6、`status`、非法 JSON、空句柄 JSON 错误、同一 workspace 第二句柄
  打开失败并返回错误字符串、空路径 / 空指针释放；受限句柄验证读令牌下 `list_knowledge` 成功、`status` 返回
  `permission_denied`、坏令牌打开失败。测试总数 251 → **253**（core 239 + protocol 12 + ffi 2）。
- 验证 `cargo build -p agfm-core-ffi --locked`（Windows 生成 cdylib / staticlib）、FFI 两项集成测试、
  workspace 全量测试、fmt、clippy、docs 链接与 demo。仅 Rust 调用的 ABI 测试与 Windows 构建被验证；
  未在真实 C 编译器 / 其它平台联调，macOS 仍未验证。

### `agfm recover` 报告本次清理的中断事务残留

来源：`recover` 打开后直接输出恢复后的体检报告；如果确实清掉了残留，报告只显示健康，操作员无法从命令结果
知道这次是否做过恢复。`doctor` 在打开前可以列出残留，但 `recover` 没有把两者关联起来。

#### 变更

- `recover` 在正常打开前先做一次只读 `diagnose_workspace`，收集 `layer == "transactions"` 的问题（每条含相对
  `path`、`state` 等 message）。随后 `MemoryHub::open` 按既有规则完成 restore / clear / batch 恢复或清理；
  成功释放句柄后再体检。打开失败仍只返回错误，不输出可能未实际完成的“已恢复”清单。
- `recover --json` 现在输出 `RecoverReport { recovered_transactions: [HealthIssue...], report: DoctorReport }`；
  原先的 `DoctorReport` 位于 `report`，不再与 `doctor --json` 同形。人类输出在体检前列出打开时发现的残留路径，
  没有残留时明确说明；退出码仍由恢复后的 `report.healthy` 决定（0 健康 / 2 仍有其它问题 / 1 失败）。
- `recovered_transactions` 是本次命令打开前观察到的清单，不是跨调用持久化日志；无残留时为空数组。若竞争写者
  导致无法取得独占打开，命令仍按打开失败返回错误。`doctor` 保持只读；不新增核心 API / 协议 / 版本 / 磁盘文件。
- 扩展现有 CLI doctor 测试：断言 orphan 事务出现在 `recovered_transactions`、`report.healthy == true` 且目录被清理；
  另造一个 orphan 覆盖人类输出的残留路径与健康提示。测试数仍 251。

### 相似冲突检测由 postings 收窄候选

来源：正文 token 集合索引去掉了重复分词，但阈值 > 0 时每次 remember / 分类迁移仍遍历全部文档比较 Jaccard。
Jaccard ≥ 正阈值必然至少共享一个正文 token，而现有 `postings` 已包含所有正文 token（另含 tag / category）。

#### 优化

- 新增 `KnowledgeStore::best_similar_doc`：对阈值 > 0 的相似冲突检测，先从新正文 token 集合的 postings 并集取
  候选（BTreeSet，按 `doc_id` 排序），再过滤同 namespace / category、排除自身，并用候选 `DocIndex.body_tokens`
  计算正文 Jaccard、取第一个最高分。`remember` 与 `update_metadata` 分类迁移共用它。
- `postings` 的 tag / category token 只会让候选成为超集，不会改变正文 Jaccard 或阈值；未命中任何 postings 的
  文档没有正文 token 重叠，Jaccard 为 0，不可能达到正的 `conflict_threshold`。阈值 0 分支仍不跑相似检测。
- 候选用 BTreeSet 按 `doc_id` 顺序遍历，仍只在相似度严格更高时替换最高分，与旧逐篇扫描的选文和同分规则一致；
  相同阈值下每条写入仍需比较多篇候选的集合，但不必扫描全库。`update_metadata` 的更高相似度优先规则不变。
- 基准示例新增可选第 4 参数 `conflict_threshold`（默认 0.0）；阈值 > 0 时语料额外带四个仅本篇出现的字母 token，
  避免默认冲突闸门让多数合成写入变成 `needs_confirmation`，所以阈值 > 0 的建库观测不与默认 0.0 语料直接比较。
  一次 `2000 100 10 0.6`：2000 条均建成，setup 17.63s；查询 BM25 mean 2.93ms / p95 3.22ms、向量 3.56 / 4.37ms、
  hybrid 4.12 / 4.29ms（主机负载有波动，只作观测）。
- 不改变 API / 协议 / 版本 / 测试数（251）；`knowledge_search` 16 项与全量测试通过。

### 新增 `agfm recover`：显式完成中断事务恢复并重新体检

来源：`open` 已会自动恢复 `.agfm-restore-tx` / `.agfm-clear-tx` / `.agfm-batch-tx`，`doctor` 会报告残留，
但操作员此前没有只做“打开 → 恢复 → 再体检”的显式命令（需要借用其它会打开 workspace 的命令）。

#### 新增

- `agfm [-w PATH] [--json] recover`：要求已有 `meta.json`（未初始化的 workspace 返回错误，不创建目录），
  以当前版本正常打开并关闭 `MemoryHub`，让 restore / clear / batch 中断事务按现有恢复规则完成，
  随后重新运行只读 `diagnose_workspace` 并输出 `DoctorReport`。
- `--json` 输出恢复后的 `DoctorReport`（本提交初版；下一项迭代改为带 `recovered_transactions` 的 `RecoverReport`，
  见更上方）；退出码：0 健康、2 仍有问题、1 打开 / 恢复失败。
  `recover` 不接受能力令牌；它通过正常打开执行当前版本的格式 / schema 校验，因此也可能升级 `meta.json` schema。
- `doctor` 保持只读不变；只把体检输出抽成共用函数。不新增核心 API、协议字段、版本或磁盘格式。
- 扩展现有 CLI doctor 测试：未初始化 workspace 上 `recover` 失败且不创建目录；无清单的 orphan 批事务目录由
  `doctor` 报告、`recover` 清理后重新体检为健康。测试数仍 251。
- 同步 CLI 参考 / 使用 / 运行 / 设计说明；尚无定时的残留清理或阈值告警策略。

### 冲突闸门改用内存索引，不再每次写入重扫 / 重分词

来源：万篇基准显示建库明显非线性。逐条 `remember` 的“同文即 `unchanged`”分支会对全部已有文档重新做
规范化，相似检测分支又会为每个已有文档重新分词；这些只读派生数据原本已随文档加载 / 写入维护。

#### 优化

- `KnowledgeStore` 新增 `canonical_docs: (namespace, category, 规范化正文) → doc_id 集合`，在加载、upsert /
  覆盖、删除、清空时与 docs / index 同步维护。`remember` 与 `update_metadata` 分类迁移的完全相同检查改为
  按 key 查询；集合保留重复项以容忍旧 / 手工数据，不改变“同分类 canonical 文本唯一”的语义。
- `DocIndex` 缓存仅正文的 `body_tokens`；相似文本检测直接复用该集合做 Jaccard，不再为每个已有文档重新
  `token_set`。它仍只含正文（不含 tags / category），阈值、候选范围（同 namespace + category、含归档）、
  取最高相似度与 `confirm` 规则均不变。`conflict_threshold > 0` 时仍会逐候选比较集合，但不再重复规范化 / 分词。
- 扩展既有 `remember_creates_document_and_identical_text_is_unchanged`：删除后同文重新创建、显式覆盖改正文后
  旧正文不再命中旧 `unchanged` 索引。测试数不变（251）。
- 基准是观测值而非稳定 SLA：2k 文档建库一次测得 14.54s（此前同示例约 19s），随后主机负载下复测 20.05s；
  10k 建库一次测得 200.16s（此前 359.53s）。磁盘与主机负载影响很大，不宣称固定提速倍数；该次 10k
  查询延迟也受负载影响，不能归因于本次只涉及冲突路径的索引改动。默认阈值 > 0 的建库仍为逐候选比较。
- 不改变 API / 协议 / 版本；运行说明与 DESIGN 冲突、性能章节同步。

### 补充一万文档查询延迟冒烟观测

来源：检索基准默认只有 2000 篇；本次用同一示例把代码规模扩大到 10000 篇，只记录一次查询延迟与建库耗时，
不改变代码、API、协议或测试数。它是万级查询冒烟，不是万级吞吐压测，更不是十万级验证。

- 运行：`cargo run --release --example retrieval_bench --locked -- 10000 50 10`。
- 本机 Windows + Rust 1.100.1 release 的一次观测：建库（含逐条 remember 的写入与冲突闸门）**359.53s**；
  50 次查询、top_k=10：BM25 mean 22.30ms / p50 22.17ms / p95 23.78ms，向量 24.86 / 24.91 / 27.14ms，
  hybrid 30.98 / 30.39 / 36.39ms；没有空结果。
- 建库耗时随文档数呈明显非线性增长（2000 篇约 19s，10000 篇约 360s）；逐条 remember 的冲突闸门仍会全量
  扫描已有文本 / 词集合，这是后续建库性能优化的输入，不影响本次查询结果或正确性结论。
- 运行说明与 DESIGN 的开放问题同步：万级一次性查询冒烟已有观测，十万级、稳定吞吐 / 延迟分布与真实语料仍未做。

### 检索只为最终 top-k 构造命中正文与摘要

来源：新检索冒烟基准暴露出 BM25 / 向量 / hybrid 在排序前就对每个正分候选调用 `build_hit`，为所有候选
克隆完整正文并计算 snippet，之后才截断 top_k；候选多、top_k 小时大部分分配被立即丢弃。本次只调整命中
物化的时机，不改打分与返回契约。

#### 优化

- BM25 / 向量：先按通道原始分与 `doc_id` 得到稳定通道名次；再按 `score * trust_weight`（同分按 `doc_id`）
  排最终顺序、截断 `top_k`，最后只为保留下来的命中构造 `SearchHit`（snippet、正文克隆等）。
- hybrid：仍为所有可见候选计算 RRF 融合值与两条通道名次，按最终分 / `doc_id` 排序并截断 top_k 后再物化；
  权重为 0 的通道、纯向量命中处理与隐藏计数口径不变。
- `bm25_rank` / `vector_rank` 仍是截断前的通道名次；trust 加权重排、同分 `doc_id` 决胜、`hidden` 计数、
  返回字段与截断语义均不变。不改变 API / 协议 / 版本 / 测试数（251）。
- 默认基准（2000 文档、100 查询、top_k=10，本机 Windows + Rust 1.100.1 release，同一合成语料）：
  优化前 BM25 mean 10.16ms / p95 13.59ms、向量 10.83 / 15.15ms、hybrid 12.67 / 18.01ms；
  优化后 BM25 mean 3.11ms / p50 3.00ms / p95 3.58ms，向量 3.64 / 3.56 / 4.14ms，hybrid 4.26 / 4.18 / 4.69ms。
  写入耗时另计（本次 19.04s，仅观测值，不用于前后对比）。
- 运行说明中的基准数字同步；16 项既有检索测试与全量测试通过。仍非万级 / 十万级压测。

### 可重复的检索冒烟基准

来源：BM25 / 哈希向量已用 postings 缩小候选，但此前没有可重复的性能观测入口；剩余条目中的“大规模压测”
仍不能由一次小规模合成测试替代。本次只新增非 CI 的基准示例与基准值，不改库语义。

#### 新增

- 新增 [`examples/retrieval_bench.rs`](examples/retrieval_bench.rs)：在临时 workspace 生成确定性合成语料，
  计时 BM25 / 向量 / hybrid 查询并打印 mean / p50 / p95。位置参数为 `docs`（默认 2000）、`queries`（100）、
  `top_k`（10）；写入耗时单独打印，结束后删除临时 workspace。
- 运行：`cargo run --release --example retrieval_bench -- [docs] [queries] [top_k]`。
- 本机 Windows + Rust 1.100.1 release 的一次实测（非 SLA / 非 CI 阈值）：2000 文档写入 22.26s；
  100 次查询、top_k=10：BM25 mean 10.16ms / p95 13.59ms，向量 mean 10.83ms / p95 15.15ms，
  hybrid mean 12.67ms / p95 18.01ms。语料所有文档都含共享词，属于候选集偏重的合成数据。
- 运行说明与 DESIGN 性能方向同步；不是万级 / 十万级吞吐压测，也不覆盖外部 embedding / 真实语料。
  不改变版本、协议、命令数或测试总数（251）。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked`、`cargo test --workspace --locked`（251 项）通过。
- `cargo run --release --example retrieval_bench --locked -- 200 20 5` 与默认 2000 / 100 / 10 均成功。

### 令牌作用域的 `write_batch` 支持概念图

来源：协议 v6 已允许 `ScopedEngineMemory` 提交图 batch（由核心 `MemorySession::write_batch` 预检），但
`MemorySession::write_batch` 仍一律拒绝图操作，导致受限令牌句柄无法使用同一批事务提交概念 / 关系。
本次补齐受限会话的图 batch 权限预检；协议版本、命令数与包版本均不变。

#### 变更

- `MemorySession::write_batch` 不再拒绝 `UpsertConcept` / `Relate` / `RemoveConcept` / `Unrelate`；先逐项按令牌
  `write` 权利预检，再调用同一个 `MemoryHub::write_batch` 核心事务。
- 图预检按输入顺序维护批内概念可见性：
  - `UpsertConcept` 按请求的目标命名空间检查 `write`，并要求命名空间存在；
  - `Relate` 按起点概念所在命名空间检查 `write`；起点可以是批开始前已有或本批此前 upsert 的新概念；
  - `RemoveConcept` 按当时可见概念的实际命名空间检查 `write`；不存在与单条删除一样是成功的 `removed:false`、不要求权限；
    本批删除后再 upsert 同 ID 按重新创建处理；
  - `Unrelate` 对当前已存在关系按其命名空间检查 `write`；缺失关系不要求权限，本批此前 `Relate` 新建的关系
    已由该 `Relate` 的预检授权。
- 任一越权项在写盘前整批返回 `PermissionDenied`，不产生部分写入；预检放行后若核心图语义失败（端点缺失、自环、
  跨命名空间、非法名称等），仍由核心事务整批回滚。`max_batch_operations`、写侧配额、`.agfm-batch-tx` 三目录备份 /
  恢复、outcome 与全权 `write_batch` 一致。
- 协议 v6 / crate `0.8.0` 与核心包 `0.2.1` 未变；`ScopedEngineMemory` 的 `write_batch` 现在可提交权限内的
  概念图批次，越权 / 未授权命名空间仍返回 `permission_denied`。协议 doc / 使用 / 设计 / 运行 / README 同步。
- 扩展现有 `tests/batch_graph.rs`（权限内图 batch 成功，越权概念删除 / 关系起点 / 关系删除让整批不落盘、重开后状态一致）与协议
  `ScopedEngineMemory` 测试（权限内图 batch 成功、未授权命名空间图 batch 被拒）。测试总数不变（251）。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**251** 项（core 239 项：56 单元 + 173 集成 + 10 文档；协议 crate 12 项：
  10 集成 + 2 文档）。

### 协议 v6：`write_batch` 暴露概念图操作

来源：核心 `write_batch` 已支持概念 / 关系的写入与删除，但协议 `BatchWriteParams` 仍只映射知识 / Episode；
非 Rust 宿主无法原子提交概念图批次。本次按版本规则扩展线格式并提升协议版本，仍只提交、不发版。

#### 新增

- 协议 **v6**（`PROTOCOL_VERSION` 5 → 6，协议 crate `0.7.0` → **`0.8.0`**，`Cargo.lock` 同步；命令数仍 22）。
  `write_batch` 的 `writes` 新增四种 op：
  - `{"op":"upsert_concept","params":{"concept_id":"...","name":"...","namespace?":"default","aliases?":[],"description?":"..."}}`；
  - `{"op":"relate","params":{"from":"...","to":"...","kind":"...","weight?":1.0,"note?":"..."}}`（端点均为概念 ID）；
  - `{"op":"remove_concept","params":{"concept_id":"..."}}`（级联删除关系）；
  - `{"op":"unrelate","params":{"relation_id":"..."}}`。
- 新增公开协议参数类型 `UpsertConceptParams`、`RelateParams`、`RemoveConceptParams`、`UnrelateParams`，并在
  `BatchWriteParams` 中映射到核心 `BatchWrite::UpsertConcept` / `Relate` / `RemoveConcept` / `Unrelate`。
- `batch_written.report.outcomes` 新增 `concept_upserted { concept }`、`relation_related { relation }`、
  `concept_removed { concept_id, removed }`、`relation_unrelated { relation_id, removed }`；均直接来自核心
  `BatchOutcome`。同批后面的 `relate` 可见前面新增的概念；缺失概念 / 关系删除返回成功 `removed:false`。
- 协议 v6 的图 batch 可由全权 `EngineMemory` 使用；`ScopedEngineMemory` 仍只开放知识 / Episode 批次，提交图 batch
  会在核心 `MemorySession::write_batch` 预检返回 `permission_denied`，不产生部分写入。
- 新增协议测试 `protocol_v6_write_batch_exposes_graph_operations`，并扩展现有受限句柄测试确认图 batch 被拒。
  同步把测试中的所有当前版本字面值 5 → 6、错误版本用例推进到 7、旧版本拒绝用例推进到 5。
- 同步更新协议 / README / 使用 / 设计 / 运行 / 方向 / 共享文档与测试计数。

#### 兼容性 / 边界

- 线协议变更按规则提升版本，不提供多版本协商；协议 v5 客户端必须升级到 `protocol_version = 6`。
- 只给 `write_batch` 增加概念图 op / outcome，仍无独立的图命令；概念图联想、单条管理及其它层仍用原生 Rust API。
- 图 batch 不新增写侧配额；仍只计 `max_batch_operations`，配额继续只覆盖知识 + Episode。事务仍备份 / 恢复
  `knowledge/`、`episodes/`、`graph/` 三个目录，不是全 workspace 事务。
- 不改变核心包版本 `0.2.1`、磁盘 schema `6`、核心 API 语义与存储格式。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**251** 项（core 239 项：56 单元 + 173 集成 + 10 文档；协议 crate 12 项：
  10 集成 + 2 文档）。

### `write_batch` 扩展到概念关系图

来源：批事务此前只覆盖知识 + Episode，图的概念 / 关系仍只能逐条落盘；中间失败时无法与同一批业务数据一起回滚。
本次把核心图操作纳入同一个 `.agfm-batch-tx` 事务，不改变线协议。

#### 新增

- `BatchWrite` 新增 `UpsertConcept(ConceptRequest)`、`Relate(RelationRequest)`、`RemoveConcept { concept_id }`、
  `Unrelate { relation_id }`；`BatchOutcome` 新增 `ConceptUpserted { concept }`、`RelationRelated { relation }`、
  `ConceptRemoved { concept_id, removed }`、`RelationUnrelated { relation_id, removed }`。
- `MemoryHub::write_batch` 按输入顺序调用同一个 `upsert_concept` / `relate` / `remove_concept` / `unrelate`：
  后面的关系可见同批前面新增的概念；删除概念按核心规则级联关系；缺失概念 / 关系删除为 `removed:false`。
  图操作也计入 `max_batch_operations`；写侧配额仍只覆盖知识 + Episode。
- 批事务备份从两个目录扩展为 `knowledge/`、`episodes/`、`graph/`；任一条失败（包括后续 `Relate` 端点不存在、
  配额超限或图写错误）会恢复三个目录并重建三个 Store。事务清单版本 `1` → `2`；旧 v1 的待恢复 / 清理事务仍按
  knowledge / episodes 两个旧目标处理，不触碰 `graph/`。`open` 恢复、`doctor` 报告与 poisoned 规则不变。
- 令牌作用域的 `MemorySession::write_batch` **仍只允许知识与 Episode**；批内出现图操作会在写盘前返回
  `PermissionDenied`（不绕过作用域）；图仍可用受限单条 `upsert_concept` / `relate` / `remove_concept` / `unrelate`。
- 协议 v5 / crate `0.7.0` 未变：线协议仍只有 22 个命令，`BatchWriteParams` 仍只映射知识 / Episode 四种 op；
  核心图批量操作尚未暴露给 JSON 宿主（若暴露需提升 `PROTOCOL_VERSION`）。
- 新增 `tests/batch_graph.rs` 1 项及 `batch` 单元测试 1 项（v1 旧清单兼容）；更新现有批事务测试覆盖 `graph/`
  备份 / 回滚。同步更新 README、使用手册、设计说明、运行说明与方向文档。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**250** 项（core 239 项：56 单元 + 173 集成 + 10 文档；协议 crate 11 项：
  9 集成 + 2 文档）。

### `MemorySession::write_batch`：令牌作用域内的原子批写 / 删

来源：`ScopedEngineMemory` 刚开放时明确拒绝 `write_batch`，只给全权 `EngineMemory` 使用；只持能力令牌的调用方无法
在同一原子批次里写 / 删知识与 Episode。本次在核心受限会话上补预检，并为协议受限句柄接通同一个批事务。

#### 新增

- `MemorySession::write_batch(Vec<BatchWrite>) -> Result<BatchReport>`（核心公开受限 API）：
  - 批内每项先按令牌 `write` 权利预检：`Remember` / `RecordEpisode` 检查请求的命名空间与 ID 并要求命名空间存在；
    `RemoveKnowledge` / `RemoveEpisode` 对批开始前已存在目标按其**实际命名空间**检查。
  - 删除不存在的目标与单条 `remove*` 一样是 `Ok(removed:false)`，不要求权限；`write` 已包含删除，不需要 `confirm`。
  - 任何一项越权都在写盘前整批返回 `MemoryError::PermissionDenied`，**不产生部分写入**；空批不检查权限并返回空报告。
  - 全部预检通过后才调用核心 `MemoryHub::write_batch`，仍受冲突闸门、因果校验、`max_batch_operations`、写侧配额、
    `.agfm-batch-tx` 整批回滚 / 恢复约束，`BatchReport.outcomes` 与全权批次一致。
- 协议 `ScopedEngineMemory` 的 `execute` / `execute_json` 现在接受 `write_batch`：经 `MemorySession::write_batch`
  逐项预检后调用同一个核心事务；返回结果仍是 v5 的 `batch_written { report }`。
  宿主管理命令（`status`、配额读写、`get_workspace_usage`、`stage`、`archive`、命名空间、上下文、检查点等）
  仍一律 `permission_denied`。
- 协议 crate `0.6.0` → **`0.7.0`**（`Cargo.lock` 同步）；线协议 `protocol_version` 仍为 **5**，22 个命令 / 字段不变。
  核心包 `0.2.1`、磁盘 schema `6` 不变。
- 新增核心集成测试 `session_write_batch_preflights_every_operation_before_committing`：
  权限内批写知识 / 记录 Episode / 删除已有知识与缺失目标（`removed:false`）、第一项允许但第二项删除 beta 被拒时
  第一项也不落盘、以及向 beta 越权批写被拒。
- 扩展协议已有 `scoped_handle_enforces_token_rights_and_rejects_host_commands`：空批成功、权限内批写 / 批量删除
  知识 / Episode 的 outcomes、第一项允许但第二项越权的批次整批 `permission_denied` 且允许写入不落盘；管理命令仍拒绝。
- 同步更新协议 / 使用 / 设计文档与测试计数。

#### 边界

- 令牌作用域批次仍只覆盖知识 + Episode，不扩展到图、上下文、检查点等其它层；仍不提供按令牌授权的其它层或管理只读命令。
- 预检按批开始前的知识 / Episode 状态取已有目标的命名空间；已有的 `MemorySession` 单条权限规则不变。批次仍不是
  全 workspace 事务或操作系统沙箱。
- 无新增线字段、命令或错误码；协议 v5 客户端不受影响。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**248** 项（core 237 项：55 单元 + 172 集成 + 10 文档；协议 crate 11 项：
  9 集成 + 2 文档）。

### 协议 crate 新增 `ScopedEngineMemory` 能力令牌作用域句柄

来源：`EngineMemory` 持有宿主全权的 `MemoryHub`，不能交给只应持有某个命名空间令牌的调用方；协议此前没有令牌
作用域入口。本次增加独立的受限包装，同时保留原 `EngineMemory` 宿主全权路径；不改线协议。

#### 新增

- `agfm-core-protocol` 新增公开类型 **`ScopedEngineMemory`**（协议包 `0.5.0` → **`0.6.0`**，`Cargo.lock` 同步；
  `PROTOCOL_VERSION` 仍为 **5**，22 个线命令 / 字段不变）：
  - `ScopedEngineMemory::open(path, token)` / `open_with_config(config, token)`；打开时先经
    `MemoryHub::session(token)` 验证令牌可创建会话，失败返回协议错误，不保留无效句柄。
  - 不暴露 `hub()` 或 `&mut MemoryHub`；`execute(EngineCommand)`、`execute_json(&str)`、`encode_command` 与
    `EngineMemory` 的类型 / 版本 / 信封规则一致。
  - 之后每条命令都重新通过核心 `MemorySession` 校验当前权利、命名空间、撤销 / 过期状态：只接受
    `remember` / `recall` / `get_knowledge` / `list_knowledge` / `confirm_knowledge` / `record_episode` /
    `search_episodes`。
  - 越权命名空间 / 文档与缺少 `Write` / `Confirm` 时由核心返回 `permission_denied`；访问审计沿用核心。
    `recall` / `search_episodes` 的协议结果只含可读 `hits`，不携带核心的 `hidden` 计数，避免泄露未授权命中数量。
  - `write_batch` 与宿主管理命令（`status`、配额读写、`get_workspace_usage`、`stage`、`archive`、
    `create_namespace`、`context_*`、`checkpoint_*`）在此句柄下一律返回 `permission_denied`；批次暂不能按令牌逐项授权。
- 新增协议集成测试 `scoped_handle_enforces_token_rights_and_rejects_host_commands`：只读 / 命名空间隔离与隐藏命中不泄露、
  越权读 / 写拒绝、权限内写入与 Episode 记录 / 检索成功、宿主命令与 `write_batch` 拒绝、旧版本请求仍返回
  `unsupported_protocol_version`。
- 同步更新协议文档、README、使用手册、设计说明、方向 / 共享说明与测试计数。

#### 边界 / 兼容性

- 这是**协议命令层的权限边界**，不是操作系统沙箱、进程隔离（也不是 C ABI）：令牌字符串由宿主持有，防不住同一进程
  中直接持有 `MemoryHub` 的其它代码；完整宿主仍应只使用 `EngineMemory` 或原生 Rust API。
- 没有新增或改变 JSON 字段、错误码、命令语义；协议 v5 客户端无需改版本。新增 Rust API 使协议 crate 次版本
  从 `0.5.0` 到 `0.6.0`（`publish = false`，未发布）。
- 核心包版本 `0.2.1`、协议 v5、磁盘 schema `6` 不变。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**247** 项（core 236 项：55 单元 + 171 集成 + 10 文档；协议 crate 11 项：
  9 集成 + 2 文档）。

### 用倒排 postings 缩小 BM25 / 哈希向量候选集

来源：上一步缓存了全语料 df / total_len，但检索仍遍历全部文档打分。DESIGN §7 的开放性能问题继续指向
全量候选。本次为 `KnowledgeStore` 增加 token → doc_id 的倒排候选表，只读查询不再从全语料起步。

#### 改动

- `KnowledgeStore` 新增 `postings: HashMap<String, BTreeSet<String>>`（token → 含该 token 的 doc_id），
  与 `index` 同生命周期维护：加载时按文档建表；写入 / 替换先移除旧索引的 posting 再插入新 token；
  删除移除对应 doc_id；`clear_all` / `reset_after_clear` / 重载清空重建。`BTreeSet` 保持 doc_id 稳定顺序。
- `search_scoped` 的 BM25 与哈希向量路径：取全部查询 token 的 postings 并集，再应用 category / namespace /
  include_archived 过滤后评分；不再遍历全部文档。不可读命名空间的隐藏计数仍按同一并集评分后统计，
  df / avgdl 仍用全语料缓存，BM25 公式、RRF、排序与结果字段不变。
- 外部 `query_vector` 路径仍保留全量候选（任意文档的外部向量都可能与查询向量相似，且维度校验需要遍历文档）；
  BM25 模式即使带了 query_vector 也不使用向量通道，仍走 postings。
- 原有单元测试 `corpus_stats_stay_in_sync_across_index_updates` 扩展为同时逐项核对 postings 与 `index`
  重算值；现有检索 / 隐藏 / 排名测试回归覆盖结果一致性。无新增测试项（测试总数仍 246）。

#### 边界与兼容性

- 仍是全量内存索引、每篇文档一个 tf 哈希、逐候选 BM25 / 向量打分；没有分块、LRU、近似向量索引或容量承诺。
  改进的是 BM25 / 哈希向量查询的候选起点：不再扫描不含任何查询 token 的文档。
- 不改公开 API、配置、磁盘格式、协议或检索结果；核心 `0.2.1`、schema `6`、协议 v5 / `0.5.0` 不变，未发版。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**246** 项（core 236 项：55 单元 + 171 集成 + 10 文档；协议 crate 10 项：
  8 集成 + 2 文档）。

### 协议 v5：`write_batch` 暴露知识 / Episode 删除操作

来源：核心 `write_batch` 已支持 `RemoveKnowledge` / `RemoveEpisode`，但协议 v4 的 `BatchWriteParams` 仍只接受
`remember` / `record_episode`，非 Rust 宿主无法使用原子删除。本次按版本规则扩展线格式并提升协议版本；仍只提交、不发版。

#### 新增

- 协议 **v5**（`PROTOCOL_VERSION` 4 → 5，协议 crate `0.4.0` → **`0.5.0`**，`Cargo.lock` 同步；命令数仍 22）。
  `write_batch` 的 `writes` 新增两种内部标签：
  - `{"op":"remove_knowledge","params":{"doc_id":"..."}}`（`BatchWriteParams::RemoveKnowledge`）；
  - `{"op":"remove_episode","params":{"episode_id":"..."}}`（`BatchWriteParams::RemoveEpisode`）。
- 新增公开参数类型 `RemoveKnowledgeParams { doc_id }` 与 `RemoveEpisodeParams { episode_id }`，并在类型化枚举
  `BatchWriteParams` 中映射到核心 `BatchWrite::RemoveKnowledge` / `RemoveEpisode`。
- `batch_written.report.outcomes` 新增元素 `kind = "knowledge_removed"`（含 `doc_id` / `removed`）与
  `kind = "episode_removed"`（含 `episode_id` / `removed`）。它们直接来自核心 `BatchOutcome`，删除不存在返回成功的
  `removed:false`；删除也计入 `max_batch_operations`，任一后续项失败仍整批回滚并返回普通错误信封。
- 新增协议测试 `protocol_v5_write_batch_can_remove_knowledge_and_episodes`：批内删除知识与 Episode、缺失 ID 返回
  `removed:false`、保留项仍有；先删后遇到非法 `remember` 时整批恢复且错误为 `invalid_input`；v4 请求被拒绝并回报
  `protocol_version: 5`。
- 同步更新协议文档与测试中的所有当前版本字面值：v1 / v2 / v3 / v4 请求与响应都被明确拒绝。旧的 22 个命令参数 /
  结果形状不变（只给 `write_batch` 增加新 op 与 outcome 变体）。

#### 兼容性 / 边界

- 线协议变更按规则提升版本，不提供多版本协商；协议 v4 客户端必须升级到 `protocol_version = 5`。
- 仍是知识 + Episode 的批事务，不覆盖其他 Store；删除是硬删除（与核心单条删除 API 一致）；不改变核心包版本
  `0.2.1`、磁盘 schema `6`、配置或存储格式。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**246** 项（core 236 项：55 单元 + 171 集成 + 10 文档；协议 crate 10 项：
  8 集成 + 2 文档）。

### `write_batch` 支持原子删除知识与 Episode

来源：`write_batch` 的事务此前只接受写入，想“原子地删旧写新”只能逐条调用并自行补偿。本次在同一个 K/E 目录级事务内
增加删除操作；范围仍是 `knowledge/` + `episodes/`，没有扩展到其他 Store。

#### 新增

- 核心枚举 `BatchWrite` 新增：
  - `RemoveKnowledge { doc_id }`：走 `MemoryHub::remove_knowledge` 单条删除语义；
  - `RemoveEpisode { episode_id }`：走 `MemoryHub::remove_episode` 单条删除语义。
- `BatchOutcome` 新增 `KnowledgeRemoved { doc_id, removed }` 与
  `EpisodeRemoved { episode_id, removed }`；结果与输入同序。删除不存在的记录是成功的 `removed:false`；
  受保护 / 损坏路径错误或收尾项失败会让整批回滚，包括撤销本批已经执行的删除。
- 删除同样计入 `max_batch_operations`（按输入条数预检），并沿用批前 K/E 完整备份、`preparing` / `committed`
  清单与下次 `open` 的恢复路径；成功提交后删除与写入一样持久化。单条 `removed` 业务结果不伪装成错误。
- `tests/batch_delete.rs` 新增 2 项：
  - 同一批删除知识 / Episode、缺失 ID 返回 `removed:false`，保留项不动，重开后状态一致；
  - 先删除再遇到非法写入时，已删除记录恢复、后续项不执行、hub 不 poisoned，回滚后仍可正常删除。

#### 边界与兼容性

- 仍是知识 + Episode 的批事务（备份两个目录），不是全 workspace 事务；上下文、归档、审计、快照、图、决策、行为、
  检查点仍不参与。删除是硬删除（与对应单条 API 相同），不是撤回 / 软归档；事件仍可用既有 `retract_episode` /
  `correct_episode` 处理审计式生命周期。
- 纯新增核心枚举变体，不改已有 `Remember` / `RecordEpisode` 的结果与磁盘格式；核心 `0.2.1`、schema `6`、协议 v4 / `0.4.0` 不变，未发版。
- 线协议 v4 的 `BatchWriteParams` 仍只包含 `remember` / `record_episode`，本次没有把删除操作暴露给非 Rust 宿主；
  若暴露需按规则提升协议版本并同步测试。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**245** 项（core 236 项：55 单元 + 171 集成 + 10 文档；协议 crate 9 项：
  7 集成 + 2 文档）。

### `doctor` 报告内嵌 workspace 实际占用快照

来源：占用观测此前有 `workspace_usage()` / 协议 v4 / `agfm usage`，但 `doctor` 只报告健康问题；
排查坏 workspace（可能无法 `open` 取 Hub）时还要额外跑一条命令。本次让成功扫描的体检报告顺带携带同一只读快照。

#### 改动

- `DoctorReport` 新增公开字段 **`workspace_usage: Option<WorkspaceUsage>`**（JSON 键 `workspace_usage`）：
  - 正常扫描完成后为 `Some`，统计发生在已持有共享锁（独立诊断）或 Hub 独占锁（`MemoryHub::doctor()`）下；
    口径就是 `MemoryHub::workspace_usage()`：13 个固定区域、逻辑文件长度、含检查点 / 事务残留 / 日志，不跟随符号链接。
  - 活跃写者 `busy=true`、锁探测失败、workspace 不是目录或不可读时为 `None`（没有可交付的一致快照）。
  - 占用统计本身出错时增加 `usage` 层 `HealthIssue`、字段为 `None`，报告不再是健康；
    不会把统计失败静默当成成功或零占用。
- `agfm doctor --json` 自动包含该字段；默认中文输出在健康 / 问题列表之后追加
  `workspace 实际占用: <total_bytes> 字节`（仅有快照时）。退出码语义不变（健康 0、问题或 busy 2）。
- 占用快照仍只是**只读观测，不是全局配额**，不会拒绝写入、不修改文件；`doctor` 仍不构造 Hub、不创建 workspace。
  额外开销是一次元数据遍历（不读文件正文）。
- `tests/cli_usage.rs` 新增 `cli_doctor_includes_workspace_usage_when_scan_succeeds`：成功扫描的 JSON 含
  13 个区域、`knowledge > 0`、总计等于各区之和，人类输出带同一总字节；活跃 Hub 持锁时 `busy: true` 且字段为 JSON `null`。

#### 兼容性

- 纯新增公开字段与 doctor 输出行；`DoctorReport` 的既有字段、退出码、扫描范围与错误报告不变。
  不改磁盘格式、协议、配置或核心 / 协议版本（核心 `0.2.1`、schema `6`、协议 v4 / `0.4.0`）；未发版。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**243** 项（core 234 项：55 单元 + 169 集成 + 10 文档；协议 crate 9 项：
  7 集成 + 2 文档）。

### 缓存 BM25 全语料 df / total_len，消除查询侧全量统计扫描

来源：DESIGN §7 的开放性能问题明确指出“全量扫描查 df”。此前每次 `search_scoped` 都为每个 query token
遍历所有 `DocIndex` 求 df，并遍历所有索引求平均长度；本次把这两项全语料统计变成随索引增量维护的缓存。

#### 改动

- `KnowledgeStore` 新增派生字段：
  - `document_frequency: HashMap<String, usize>`：每个 token 出现在多少文档的索引中；
  - `total_index_len: usize`：全语料索引长度之和（求 avgdl 不再每次遍历）。
- 同步维护路径：初始加载按文档加统计；写入 / 替换同一 `doc_id` 先从 `index` 取出旧索引减去旧统计，
  再加新索引统计后插入；删除减去对应索引统计；`load_inner` / `clear_all` / `reset_after_clear` 清空统计；
  事务回滚 / 检查点恢复通过已有重建入口自然重算。统计只在 `index` 成功更新时变化，搜索只读使用。
- `search_scoped` 直接读取缓存的 `total_len` 和每个 query token 的 df，不再有 `index.values()` 统计扫描；
  BM25 公式、IDF / avgdl 口径、候选过滤、隐藏计数、RRF 排名与所有结果字段保持原样。
- 新增单元测试 `knowledge::tests::corpus_stats_stay_in_sync_across_index_updates`：写入、替换同一 doc_id、
  删除、重载、`clear_all` 后缓存与由 `index` 逐项重算的期望完全相等（含旧 token 计数移除）。

#### 边界与兼容性

- 仍是每文档 tf 哈希 + 全量内存索引 + 对候选全量打分；没有倒排列表、分块、LRU 或十万级容量承诺。
  本次只消除查询开始阶段的 O(文档数 × query token 数) 统计扫描，候选评分本身仍与文档数线性。
- 不改变公开 API、磁盘格式、协议、配置或测试期望的检索结果；核心 `0.2.1`、schema `6`、协议 v4 / `0.4.0` 不变，未发版。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**242** 项（core 233 项：55 单元 + 168 集成 + 10 文档；协议 crate 9 项：
  7 集成 + 2 文档）。

### CLI 新增 `usage`：查看整个 workspace 的实际磁盘占用

来源：`workspace_usage()` 已可在 core / 协议 v4 使用，但命令行没有对应入口，运维与本地排查只能写 Rust
或直接 `du`。本次把同一只读快照接到 `agfm`；仍只提交、不发版。

#### 新增

- CLI 子命令 **`agfm usage`**（全局 `-w` / `--json` 适用）：
  - 默认中文输出：`workspace 实际占用: <total_bytes> 字节`，随后按固定顺序列出 13 个区域（每行 `  <area>: <bytes> 字节`）。
  - `--json` 输出 `WorkspaceUsage { total_bytes, by_area }`（`emit_json` 与其它命令相同的 pretty JSON 约定）。
- 数据来自 `MemoryHub::workspace_usage()`，包含检查点副本、`.agfm-*` 事务残留、日志与 `other`；不跟随符号链接，
  统计逻辑文件长度而非分配块；是**只读观测，不是全局磁盘配额**，不拒绝写入、不改变业务数据。
- `usage` 是**宿主命令**：携带 `--token` / `AGFM_TOKEN` 时在打开 workspace 前被拒绝（退出码 1），不会创建目录或锁。
  与 `stats` 一样，在不存在的 workspace 上会创建空 workspace 结构再报告（初始占用来自锁 / 元数据文件）。
- 实现：`src/main.rs` 的 `Command::Usage` 与处理分支；文档新增 [CLI 0.8 预览小节](docs/CLI.md)，`stats`（业务记录数）
  与 `usage`（实际文件字节）口径明确区分。
- 新增 `tests/cli_usage.rs` 2 项：`--json` 的 13 个区域 / 总计与人类输出（表头 + 13 行）；`--token` 拒绝且不创建 workspace。

#### 兼容性

- 纯新增 CLI 子命令与输出能力，不改已有命令的参数 / 输出、不改核心公开 API、磁盘格式或协议；核心仍 `0.2.1`、
  schema `6`、协议仍 v4 / `0.4.0`。未发布。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**241** 项（core 232 项：54 单元 + 168 集成 + 10 文档；协议 crate 9 项：
  7 集成 + 2 文档）。

### 协议 v4：暴露 workspace 实际占用观测

来源：上次新增的 `MemoryHub::workspace_usage()` 只在原生 Rust API 可用，非 Rust 宿主无法观测整个 workspace
（含检查点、事务残留、日志与 `other`）的磁盘占用。本次按协议版本规则新增命令并提升线协议版本；只提交、不发版。

#### 新增

- 协议 **v4**（`PROTOCOL_VERSION` 3 → 4，命令 21 → 22）：新增无参数命令 **`get_workspace_usage`**。
  成功结果 `kind = "workspace_usage"`，字段 `usage: WorkspaceUsage { total_bytes, by_area }`；`by_area` 固定 13 个键
  （`knowledge` / `episodes` / `graph` / `staging` / `archival` / `snapshots` / `checkpoints` / `workflow` /
  `access` / `context` / `metadata` / `transactions` / `other`），即使为 0 也返回。
- 命令调用同一个 `MemoryHub::workspace_usage()`：实际递归扫描 workspace 常规文件，计入检查点副本、事务残留、日志、
  元数据与未归类 `other`；符号链接等非普通条目不算，大小为逻辑文件长度而非分配块；`total_bytes` 等于 `by_area` 之和。
  这是**只读观测，不是全局磁盘配额**，不拒绝任何写入、不修改 Store，也不新增配额错误。
- 协议 crate 版本 `0.3.0` → **`0.4.0`**（仍 `publish = false`，未发版）；`EngineCommand::GetWorkspaceUsage` 与
  `EngineReply::WorkspaceUsage { usage }` 类型化入口同步新增；`Cargo.lock` 随包版本更新。
- 协议测试新增 `protocol_v4_reports_workspace_usage_across_all_areas`：初始总占用与 13 个区域、写入知识 / Episode /
  检查点后的区域字节增长与总计一致、v3 请求因版本不匹配被拒绝并回报 `protocol_version: 4`。

#### 兼容性 / 迁移

- 线协议变更按规则提升版本：v1 / v2 / v3 请求与响应都被明确拒绝（`unsupported_protocol_version`），不提供多版本协商；
  21 个旧命令的参数 / 结果形状不变，新增字段只出现在 v4 的新命令中。`get_quota` 的 `QuotaUsage` 仍是知识 + Episode
  的规范 JSON 字节口径，与 `get_workspace_usage` 的整个 workspace 实际字节口径不同。
- 核心 `agfm-core` 版本仍为 `0.2.1`、磁盘 schema 仍为 `6`；本次不保存新数据、不改持久化格式、不新增依赖。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**239** 项（core 230 项：54 单元 + 166 集成 + 10 文档；协议 crate 9 项：
  7 集成 + 2 文档）。

### 配额策略可选持久化（默认关闭，协议 v3 线格式不变）

来源：上次加入运行时 `set_quota_policy` 后，策略只存在于当前句柄，宿主每次重开都要重新应用。
本次提供显式 opt-in 的 workspace 持久化；默认行为保持原样，仍只提交、不发版。

#### 新增

- `Config.persist_quota_policy: bool`（默认 `false`；builder `with_quota_policy_persistence(bool)`）。
  未启用时行为完全不变：打开忽略已有策略文件，`set_quota_policy` 不创建 / 改写文件，重开以 `Config.quotas` 为准。
- 启用后：
  - `MemoryHub::with_config` 在取得 workspace 锁后、加载 Store 前读取可选的 `<workspace>/quota_policy.json`。
    文件存在且合法时优先于传入的 `Config.quotas`；不存在则用 `Config.quotas`。JSON 语法 / 结构损坏返回 `Corrupt`，
    语法合法但限额非法（如 `Some(0)`）返回 `Config`，都拒绝打开。
  - `set_quota_policy` 先校验策略、计算当前记录字节，然后**先原子写 `quota_policy.json`、成功后才更新内存**中的
    策略 / Store 限额 / 共享账本 / `config.quotas`；写盘失败时内存旧策略不变，非法策略不会写文件。
  - `quota_policy.json` 是根目录独立文件，不写进 `meta.json`、不进入检查点、不随 `clear_all` 删除；
    `workspace_usage().by_area["metadata"]` 包含它。`clear_all` / 检查点恢复后仍按该策略约束写入。
- 实现：`quota.rs` 新增 `QUOTA_POLICY_FILE`、`load_persisted_policy`、`persist_policy`（复用 `write_json_atomic`）；
  `hub.rs` 在打开和 `set_quota_policy` 接入；`usage.rs` 把该文件归入 `metadata`。

#### 兼容性 / 迁移

- 核心仍为 `0.2.1`、磁盘 schema 仍为 `6`、协议仍为 v3 / `0.3.0`，没有新增 wire 字段或命令。
  `EngineMemory::open_with_config` 可透传新的 `Config.persist_quota_policy`，使 v3 的 `set_quota_policy` 持久化；
  JSON 请求本身没有持久化开关，默认关闭，已有 v3 客户端语义不变。
- `Config` 增加公开字段 `persist_quota_policy`（Rust struct literal 下游需补字段）；默认 false，旧构造方式用 builder 不受影响。
  未启用时旧 workspace 不产生新文件；启用后文件优先于 `Config.quotas`，要撤销持久化可 `set_quota_policy(QuotaPolicy::default())`
  或删除该文件。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**238** 项（core 230 项：54 单元 + 166 集成 + 10 文档；协议 crate 8 项：
  6 集成 + 2 文档）。新增 `tests/quota_persistence.rs` 2 项：启用后写入 / 重开优先加载 / 默认关闭忽略并不碰文件；
  损坏文件与零限额文件被拒绝，合法 set 原子写盘后非法 set 不改内存也不改文件，`metadata` 区域包含该文件。

### workspace 实际占用观测（非全局配额）

来源：全局 workspace 磁盘配额仍是开放问题，而此前只有知识 + Episode 的 `quota_usage`，没有覆盖整个 workspace 的
占用基线。本次先补上只读、完整、分区的实际占用观测，为后续全局存储治理提供可验证口径，仍只提交、不发版。

#### 新增

- 新模块 `src/usage.rs` 与公开类型 `WorkspaceUsage { total_bytes, by_area }`（`lib.rs` 重新导出）：
  `by_area` 固定包含 13 个键 `knowledge` / `episodes` / `graph` / `staging` / `archival` / `snapshots` /
  `checkpoints` / `workflow` / `access` / `context` / `metadata` / `transactions` / `other`，即使为 0 也给出。
  `transactions` 归 `.agfm-batch-tx` / `.agfm-restore-tx` / `.agfm-clear-tx` 残留，`metadata` 归根 `meta.json` /
  `.agfm.lock`，`other` 兜底其它未归类常规文件。
- `MemoryHub::workspace_usage() -> Result<WorkspaceUsage>` 递归扫描 workspace 实际磁盘上的常规文件：
  只跟随真实目录，符号链接等非普通条目不跟随 / 不计入；大小取 `metadata().len()`（文件逻辑长度，非分配块占用）；
  包含检查点副本、事务残留与日志。`total_bytes` 等于独立递归扫描，也等于 `by_area` 所有值之和。
- 这是**只读观测，不是全局磁盘配额**：不会因超限拒绝任何写入，不修改 Store；协议 v3 的 `get_quota` 仍只返回
  知识 + Episode 的 `QuotaUsage`，没有新增协议字段 / 命令，`PROTOCOL_VERSION` 仍为 3。
- 新增 `tests/workspace_usage.rs` 2 项：覆盖各区域与实际目录 / 文件大小、总计与独立递归扫描一致；
  `.agfm-*` 事务残留归入 `transactions`、未知目录文件归入 `other`，新增字节正确累积。

#### 兼容性

- 纯新增公开类型、模块与方法，不改变现有 API 语义、磁盘格式或依赖；核心仍 0.2.1、schema 6、协议 v3 / 0.3.0，未发版。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**236** 项（core 228 项：54 单元 + 164 集成 + 10 文档；协议 crate 8 项：
  6 集成 + 2 文档）。

### 文档 Rust 示例纳入自动编译校验

来源：DESIGN §6 曾注明 README / USAGE 的较长代码块只靠人工检查、没有接进 `cargo test`。
长时间补协议 / 配额 API 后，示例最容易悄悄引用旧名字或旧字段；本次把真实 Markdown 直接交给 rustdoc 编译。

#### 变更

- `src/lib.rs` 增加 `#[cfg(doctest)]` 的文档项：用 `#[doc = include_str!(...)]` 嵌入真实 `README.md`、
  `docs/OPERATIONS.md`、`docs/USAGE.md`；协议 crate 以同样方式嵌入 `docs/PROTOCOL.md`。
  `cargo test --doc` 与 `cargo test` 现在会编译全部 Markdown Rust 代码块（README 1、OPERATIONS 1、PROTOCOL 2、USAGE 7，共 11 个）。
- 这 11 个代码块均标为 `rust,no_run`：编译检查真实类型 / 方法与 `?` 使用，但不启动进程或写工作区；
  原先 USAGE 的片段补上 `fn example(...) -> Result<(), MemoryError>` 外壳和缺失的 `use`，OPERATIONS 片段补上导入与
  返回类型，PROTOCOL 的两个示例保持原有结构。示例只做文档展示的语义不变，行为与边界仍由单元 / 集成测试覆盖。
- 保留 `src/lib.rs` 原有的 crate 级可运行 doctest；其余 Markdown 示例只编译，避免文档示例创建真实目录。

#### 兼容性

- 不改运行时代码、公开 API、磁盘格式、核心 / 协议版本或依赖；新增项只在 `cfg(doctest)` 下存在。
  核心仍为 0.2.1、磁盘 schema 6、协议 v3 / 0.3.0，未发版。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**234** 项（core 226 项：54 单元 + 162 集成 + 10 文档；
  协议 crate 8 项：6 集成 + 2 文档）。`cargo test --doc --workspace --locked` 单独通过（10 + 2）。

### 运行时配额管理、用量观测与协议 v3（协议包 0.3.0，未发版）

来源：0.8 配额覆盖审计的第二块——配额此前只在打开时由 Rust `Config.quotas` 固定，外部宿主既不能查看当前策略 /
用量，也不能在运行中调整；协议 v2 也没有暴露这些能力。仍只提交、不发版。

#### 新增

- 核心 `MemoryHub::quota_policy() -> &QuotaPolicy` 读取当前写侧配额；
  `MemoryHub::quota_usage() -> Result<QuotaUsage>` 返回只读快照，字段为
  `knowledge_docs_by_namespace` / `episodes_by_namespace`（各命名空间已加载记录数）、
  `knowledge_bytes` / `episode_bytes`（两个 Store 的规范持久化 JSON 字节数）、
  `total_record_bytes`（二者合计，与 `max_total_record_bytes` 的账本口径相同）。`QuotaUsage` 由 `lib.rs` 重新导出。
  没有任何配额时也可读取；计数含软归档 / 已撤回 / 已被更正的旧事件，字节数用与写侧检查相同的 pretty JSON + 换行口径。
- 核心 `MemoryHub::set_quota_policy(QuotaPolicy) -> Result<()>` 在运行中**整体替换**当前策略（不是局部补丁）：
  先 `ensure_usable` 与 `validate`，再按当前知识 + Episode 重算合计字节、整体替换两个 Store 的限额与共享 `RecordBudget`，
  最后更新 `config.quotas`。非法策略（如任意 `Some(0)`）返回 `Config` 错误且不改变当前策略 / 限额 / 账本 / 用量；
  成功会立即影响后续写入、更新、合计检查与 `max_batch_operations`，但**不重写 / 删除已有记录、不写 `meta.json`**，
  已有超限状态仍可读 / 删除。策略只存在于当前句柄，重新 `open` 以 `Config.quotas` 为准（需要跨重开保持就在打开时配置）。
- 协议 v2 继续可用到本次变更前；**协议 v3** 新增两个命令（命令数 19 → **21**）：
  - `get_quota`（无参数）→ `result.kind = "quota"`，含 `policy: QuotaPolicy` 与 `usage: QuotaUsage`；
  - `set_quota_policy`，`params = {"policy": QuotaPolicy}` → `result.kind = "quota_policy_set"`，返回替换后的策略与用量。
    `policy` 中的字段缺省 / `null` 表示不限制，`0` 返回 `config` 错误且当前策略不变；运行时策略同样不持久化。
  公开类型 `SetQuotaPolicyParams`；`EngineCommand::{GetQuota, SetQuotaPolicy}`，`EngineReply::{Quota, QuotaPolicySet}`。
  `PROTOCOL_VERSION` 2 → **3**；协议包 `agfm-core-protocol` 0.2.0 → **0.3.0**（仍 `publish = false`）。
  v1 / v2 请求 / 响应被明确拒绝（`unsupported_protocol_version`）；按协议版本规则这是破坏性线升级，不静默兼容。

#### 兼容性 / 迁移

- 核心 `agfm-core` Cargo 版本仍为 **0.2.1**、磁盘 `SCHEMA_VERSION` 仍为 **6**；`QuotaPolicy` 字段未变（仍是五项），
  所以 `Config` / 已有配额策略无需迁移；新增的是核心方法与 `QuotaUsage` 类型。
- 协议 v1 / v2 客户端必须升级到 `protocol_version = 3`；除了 v2 已有的 `write_batch` / `quota_exceeded`，
  还需识别新增两个命令的结果。旧版本请求会被拒绝，不存在多版本协商。
- 运行时 `set_quota_policy` 与协议 `set_quota_policy` 都只在当前句柄生效，不写入 `meta.json`；重启 / 重开由宿主重新应用。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**223** 项（core 217 项：54 单元 + 162 集成 + 1 文档；协议 crate 6 项集成）。
  新增 2 项 `tests/quota_runtime.rs`（运行时改限 / 取消 / 再收紧与用量、文件一致性；非法 `Some(0)` 不改变当前策略），
  以及协议第 6 项集成测试（`get_quota` / `set_quota_policy` 回读、运行时限额与非法策略）。

### 0.8 配额补齐：知识 + Episode 合计状态字节上限

来源：0.8 配额覆盖审计——此前只有每命名空间计数与单条字节上限，没有“状态体积”的合计约束。
本次补上 `QuotaPolicy::max_total_record_bytes`，仍只提交、不发版。

#### 新增

- `QuotaPolicy.max_total_record_bytes: Option<u64>`（builder `with_max_total_record_bytes`，默认 `None` 不限制；
  `Some(0)` 被 `Config::validate` 拒绝）：限制**知识文档 + Episode** 的合计持久化 JSON 字节数
  （实际落盘格式 pretty JSON + 换行，与单条 / 文件内容一致）。
- `quota::RecordBudget` 共享账本：知识 Store 与 Episode Store 共用一个内部原子计数。加载时按已加载记录重新序列化的
  字节求和；两个 upsert 在写盘前以“旧记录大小 → 新记录大小”检查，写盘成功才提交差值；`remove` 释放对应字节。
  批量回滚后的两个 Store 重建、检查点恢复重建 `LoadedStores`、`clear_all` 后的内存重置，以及 `load` 内部重载，
  都按当前知识 + Episode 重新计算账本，不沿用陈旧计数。
- 配额超限仍统一返回 `MemoryError::QuotaExceeded`；已有超限状态可 `open` / 读取 / 检索 / 导出 / 删除，
  只有写入后结果不超过对应上限才接受（更新也按更新后的完整记录与合计字节检查）。
- 范围仍是知识 + Episode：`max_total_record_bytes` 不是全局 workspace 磁盘配额，不计 `access/`、事务备份、
  检查点副本、staging、archival、snapshots、graph、workflow、上下文、日志或外部向量。

#### 兼容性 / 迁移

- 不改变磁盘格式（`SCHEMA_VERSION` 仍为 **6**）、核心 Cargo 版本仍为 **0.2.1**、协议仍为 **v2 / 0.2.0**。
  `Config` 增加公开字段 `quotas.max_total_record_bytes`（Rust struct literal 下游需补字段）；默认不限制，旧行为不变。
  协议没有配额配置命令：`EngineMemory::open_with_config` 传入的 `Config.quotas` 同样包含新字段，
  超限由现有 v2 `quota_exceeded` 错误码返回；没有新增命令或线字段，因此不提升 `PROTOCOL_VERSION`。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**220** 项（core 215 项：54 单元 + 160 集成 + 1 文档；协议 crate 5 项集成）。
  本次新增 4 项 [`tests/quota_aggregate.rs`](tests/quota_aggregate.rs)：跨两个 Store 计数与删除释放、更新拒绝与释放后成功、
  检查点恢复 / `clear_all` 后重算账本、批量写中第二项触发聚合上限时整批回滚并重载预算；
  `quota` 单元测试补充 `max_total_record_bytes=0` 的配置拒绝。

### 协议 v2：批量写与 quota_exceeded（协议包 0.2.0，未发版）

来源：0.8 完成后的覆盖审计——协议 v1 只有 18 个命令，既不能调用 `write_batch`，又把核心配额拒绝藏在
`invalid_input` 中。按协议自身的版本规则提升 ABI；这是协议包的变更，核心 `agfm-core` 实现、Cargo 版本与磁盘
schema 均未改变。契约见 [`docs/PROTOCOL.md`](docs/PROTOCOL.md)，设计见 [`docs/DESIGN.md`](docs/DESIGN.md) §3.15 / §3.16。

#### ABI 变更

- `PROTOCOL_VERSION` 1 → **2**；协议包 `agfm-core-protocol` 0.1.0 → **0.2.0**（仍 `publish = false`，未发版）。
  v1 请求 / 响应被明确拒绝（`unsupported_protocol_version`）；不提供多版本协商，不静默按新语义执行。
- 新命令 `write_batch`：`params.writes` 为按序执行的操作数组，每项 JSON 为
  `{"op":"remember","params":{...}}`（同 `remember` 参数）或 `{"op":"record_episode","params":{...}}`（同 `record_episode` 参数）。
  公开类型 `WriteBatchParams` / `BatchWriteParams`；成功 `result.kind = "batch_written"`，带 `report: BatchReport { outcomes }`
  （`remembered { result }` / `episode_recorded { episode }`，与输入同序）。空 `writes` 成功返回空 `outcomes` 且不落盘。
  命令直接调用核心 `MemoryHub::write_batch`：单条仍走冲突闸门 / 命名空间 / 因果校验 / 配额；失败（含配额）整批回滚并返回普通错误信封；
  受 `Config.quotas.max_batch_operations` 限制；只覆盖知识 / Episode，不是全 workspace 事务。
- 新错误码 `ErrorCode::QuotaExceeded` → `"quota_exceeded"`；`MemoryError::QuotaExceeded` 在协议层现在单独映射到该码
  （之前 v1 映射到 `invalid_input`），并覆盖批量写中的配额拒绝。`ErrorCode` 新增该枚举值。
- 协议 v2 的命令数从 18 增至 **19**；其余 18 个命令、字段与语义不变。`EngineMemory::open_with_config` 仍把
  `Config.quotas` 交给核心；`QuotaPolicy` 的修改本身仍通过 Rust 配置（协议不新增配额配置命令）。

#### 兼容性 / 迁移

- **线协议破坏性升级**：协议 v1 客户端必须把 `protocol_version` 改为 2，并处理新增的 `quota_exceeded` 错误码；
  不升级的 v1 请求会被拒绝。核心 `SCHEMA_VERSION` 仍为 6、核心 Cargo 版本仍为 0.2.1，未发布 0.2.1 不受影响。
- 0.7 / 0.8 的历史 CHANGELOG 条目描述当时的状态（v1 18 个命令、配额映射 `invalid_input`）；当前契约以本条目与
  [协议参考](docs/PROTOCOL.md) 为准。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**216** 项（core 211 项不变 + 协议 crate **5** 项集成测试；core 含 1 个文档测试）。
  `protocol/tests/protocol.rs` 新增 v2 `write_batch` 测试：成功顺序结果、失败整批回滚、空批、缺 `writes` 的
  `invalid_command`、v1 拒绝、配额 `quota_exceeded`；其余协议测试更新到 `protocol_version=2`。

### 0.8 写侧配额、批量写事务与 poisoned 加固（`main` 预览，未随 0.2.1 发布）

来源：路线图 0.8（游戏线有界状态 / 恢复隔离经验在 core 的通用化）。设计见 [`docs/DESIGN.md`](docs/DESIGN.md) §3.16，
使用说明见 [`docs/USAGE.md`](docs/USAGE.md) 第 14 节。

#### 新增

- `src/quota.rs`：`QuotaPolicy`（`lib.rs` 重新导出），通过 `Config.quotas` / `Config::with_quota_policy` 设置；
  默认四个字段全部 `None`（不限制），`Some(0)` 被 `Config::validate` 拒绝：
  `max_knowledge_docs_per_namespace / max_episodes_per_namespace / max_record_bytes / max_batch_operations`。
- 配额在 `KnowledgeStore::upsert_doc` 与 `EpisodeStore::upsert_episode` 的 `write_json_atomic` 之前检查：
  新建知识 / Episode 时按同命名空间计数（含软归档 / 已撤回 / 已被更正的旧记录），更新已有记录不增加计数；
  单条字节上限按实际持久化 JSON 文件内容（pretty JSON + 换行）检查新建与更新；批量长度在准备事务前检查。
  超限新增 `MemoryError::QuotaExceeded`（“超出配额: …”），拒绝时不写盘、不改内存。已有超限旧状态仍可 `open` /
  读取 / 检索 / 删除；配额只覆盖知识与 Episode，不是全局 workspace 磁盘 / 速率 / 租户配额。
- `src/batch.rs`：`BatchWrite::{Remember(RememberRequest), RecordEpisode(EpisodeRequest)}`、
  `BatchOutcome::{Remembered { result }, EpisodeRecorded { episode }}`、`BatchReport { outcomes }`；
  `lib.rs` 重新导出 `BatchWrite / BatchOutcome / BatchReport`。
- `MemoryHub::write_batch(Vec<BatchWrite>) -> Result<BatchReport>`：批内按输入顺序调用核心 remember / Episode 记录语义
  （命名空间、冲突闸门、因果校验、配额全部保留），结果与输入同序；空批返回空报告且不落盘。
- 批量写事务 `.agfm-batch-tx`：批前把 `knowledge/` 与 `episodes/` 完整复制到 `<id>/backup`，备份完成后才原子写
  `preparing` 清单；任一条失败（含批内后续触发 `QuotaExceeded`）恢复两个目录并重建这两个 Store，返回原始错误，
  不暴露部分写入；全部成功后写 `committed` 清单再清理备份。下次 `open` 在加载 Store 前回滚 `preparing` 或保留
  `committed` 结果并清备份；`doctor` 将 `.agfm-batch-tx` 残留报告为 `transactions`。回滚 / 重建 Store 失败时进入 poisoned。
  该事务只覆盖这两个 Store 的知识 / Episode 写入，不是全 workspace WAL 或任意操作事务。
- poisoned 加固：`close()` 也经过 `ensure_usable`；连同既有所有公开变更入口，poisoned 后 stage、remember、更新 / 删除、
  上下文、批写、检查点、clear_all 与 close 都返回错误，必须 drop 后重新 open；读取 / 统计 / doctor 仍可诊断。
- 0.7 协议 v1 不增加命令或错误枚举值：`QuotaExceeded` 在协议层映射为已有 `invalid_input`（消息保留“超出配额”文本），
  `PROTOCOL_VERSION` 仍为 1。`EngineMemory::open_with_config` 会把 `Config.quotas` 交给核心，协议命令同样受限。

#### 兼容性 / 迁移

- 不改变磁盘格式：`SCHEMA_VERSION` 仍为 **6**；核心 Cargo 版本仍为 **0.2.1**；协议 crate 仍是 0.1.0 / protocol v1。
  不新增持久目录（`.agfm-batch-tx` 只是运行时事务目录，恢复后清理）。
- 新增公开字段 `Config.quotas`、新增 `MemoryError::QuotaExceeded`、新增 `quota` / `batch` 模块与导出类型；
  `Config` 的 struct literal 下游需要补字段（推荐继续用 builder）。默认配额不限制，旧行为不变。
- 批量写只支持知识与 Episode；上下文、访问审计、归档、快照、图、决策、行为与检查点不在批事务内。

#### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**215** 项（core 211 项：54 单元 + 156 集成 + 1 文档；协议 crate 4 项集成）。
  本轮新增 9 项：`quota` 单元 1、`batch` 单元 2（preparing / committed 恢复）、`tests/quota_batch.rs` 6
  （计数与隔离、超限旧数据可读可删、单条字节与更新拒绝、批成功 / 失败回滚、批长度 / 配额回滚后继续使用、doctor 报告）；
  `hub::poison_tests` 扩展到 close / clear_all / write_batch。

---

## agfm-core 0.7.0 — 2026-12-27 · 版本化宿主协议

来源：游戏线 `bridge` 的 `EngineEnvelope` / 命令适配器经验在 core 的通用化（路线图 0.7）。
设计见 [`docs/DESIGN.md`](docs/DESIGN.md) §3.15，协议契约见 [`docs/PROTOCOL.md`](docs/PROTOCOL.md)。

### 新增

- 根 manifest 变为 workspace：新增独立成员 `protocol/`（包 `agfm-core-protocol` 0.1.0，`publish = false`），
  `default-members = [".", "protocol"]`；根包 `exclude = ["protocol"]` 隔离核心发布物。依赖方向只有
  `agfm-core-protocol → agfm-core`，核心不依赖、不导出协议包；没有第二套存储 / 业务校验。
- `agfm_core_protocol::PROTOCOL_VERSION = 1`；类型化 `EngineCommand`（18 个 `op`）、`EngineReply`、各 `*Params`，
  JSON `EngineEnvelope { protocol_version, ok, result?, error? }`、`EngineError { code: ErrorCode, message }`。
  `ErrorCode` 是稳定 snake_case：`io / json / config / invalid_input / locked / not_found / permission_denied /
  corrupt / unsupported_format` 映射自 `MemoryError`，协议另加 `invalid_command / unsupported_protocol_version /
  serialization / invalid_response`；`message` 不稳定。
- `EngineMemory` 安全 Rust 句柄：`open` / `open_with_config` 打开并独占 `MemoryHub`；`hub()` 只读访问；
  `execute(EngineCommand)` 类型化执行；`execute_json(&str) -> String` 线入口；`encode_command` 规范编码（加入顶层
  `protocol_version`）；`parse_envelope` 严格解包。方法需要 `&mut self`，没有内部线程安全 / 异步 / C ABI 承诺。
- v1 的 18 个命令覆盖宿主闭环：`status`、`stage`、`archive`、`remember`、`recall`、`get_knowledge`、`list_knowledge`、
  `confirm_knowledge`、`create_namespace`、`record_episode`、`search_episodes`、`context_add`、`context_clear`、
  `checkpoint_create`、`checkpoint_list`、`checkpoint_restore`、`checkpoint_branches`、`checkpoint_delete`。
  所有冲突闸门 / 命名空间 / 生命周期 / 检查点语义仍由核心执行，协议不偷偷确认、不复制规则；检查点仍不包含 `access/`。
- JSON 请求必须显式带整数 `protocol_version` + snake_case `op` + 按需的 `params`；缺失 / 非整数版本、坏 JSON、未知 op、
  缺少 / 错误类型参数 → `invalid_command`；版本不等 → `unsupported_protocol_version`（都在反序列化业务命令 / 执行前检查）。
  响应（包括错误响应）总回报当前版本且成功 / 失败字段互斥；`parse_envelope` 拒绝伪造 `ok:true`、版本不匹配、错误码无法解析等。
  `RememberResult.status = "needs_confirmation"` 与 `checkpoint_delete.deleted = false` 是成功业务结果，不是协议错误。

### 兼容性 / 迁移

- 不改变磁盘格式：`SCHEMA_VERSION` 仍为 **6**；核心包 Cargo 版本为 **0.7.0**；协议包 0.1.0 是独立包版本，
  且 `publish = false`（协议 crate 0.1.0 不单独发布到 crates.io；核心 0.7.0 发布物不包含 `protocol/`）。
- 根目录 `Cargo.toml` 新增 `[workspace]` / `members` / `default-members` / `resolver = "2"`；根 `cargo test` / clippy
  现在同时验证两个 workspace 成员。`Cargo.lock` 加入 `agfm-core-protocol`。
- 协议 v1 只镜像闭环所需子集；概念图 / 生命周期 / 决策 / 行为 / 普通快照 / Episode 更正撤回巩固 / 能力令牌 / doctor
  继续使用原生 Rust API 或 CLI。`EngineMemory` 是宿主全权入口，不含能力令牌作用域，**不是安全沙箱**。

### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**206** 项（core 202 项 + 协议 crate 4 项集成测试；core 含 1 个文档测试）。
  协议测试 `protocol/tests/protocol.rs` 覆盖类型化与 JSON 入口、全链路写入 / 检索 / 上下文 / 检查点分支恢复 / 重开、
  坏请求与稳定错误码不产生部分写入、严格信封解析、规范编码与 workspace 锁归属。

## agfm-core 0.6.0 — 2026-12-27 · 全量记忆检查点与时间线分支

来源：游戏线 `checkpoint.rs` 的通用化（路线图 0.6）。设计见 [`docs/DESIGN.md`](docs/DESIGN.md) §3.14，
使用说明见 [`docs/USAGE.md`](docs/USAGE.md) 第 13 节，命令见 [`docs/CLI.md`](docs/CLI.md)。

### 新增

- `src/checkpoint.rs`（公开模块）：`MemoryCheckpoint`、`MemoryBranch`、`MemoryRestoreOptions`、`MemoryRestoreReport`、
  `MemoryCheckpointStore`；`lib.rs` 重新导出这些类型。
- 全量检查点包含 staging、archival、普通 snapshots、knowledge、episodes、graph、workflow/behaviors、
  workflow/reviews、workflow/transitions.log 与 `context_state.json`；**不包含** `checkpoints/` 自己、
  `access/` 保护域、`meta.json`、锁和 clear / restore 事务目录。每个检查点保存完整副本，不做增量去重或压缩。
- `checkpoints/<id>/manifest.json` 记录格式 / 版本 / `MemoryCheckpoint` 元数据与每个文件的相对路径、大小、
  SHA-256；非 UTF-8 路径保留原生编码。复制只允许固定业务路径的普通相对路径并拒绝符号链接逃逸。
- 分支注册表 `checkpoints/registry.json`：`active_branch`（默认 `main`）、`next_sequence`、各分支头与分叉起点。
  检查点记录所属分支、父检查点与全局序列；`MemoryRestoreOptions::branch(new)` 从目标状态创建并切换到尚不存在的新分支；
  `branch=None` 恢复目标所属分支并把该分支头设回目标；其它分支检查点保持不动。删除拒绝仍是分支头或父节点的 ID。
- `MemoryHub` API：`create_memory_checkpoint`、`list_memory_checkpoints`、`get_memory_checkpoint`、
  `list_memory_branches`、`current_memory_branch`、`delete_memory_checkpoint`、`restore_memory_checkpoint`。
  默认 `save_current=true` 先自动保存当前状态为 `before-restore-<目标名>`；`.save_current(false)` 关闭。
- 恢复事务（`.agfm-restore-tx`）：先校验 manifest 中每个文件的大小 / SHA-256，再备份旧 live、安装 incoming、
  在局部变量构建全部新 Store、写计划注册表与 `committed`，最后替换内存并清备份。普通失败回滚旧文件、旧注册表和原内存；
  回滚也失败时 `MemoryHub` 进入 poisoned（`poisoned_reason()`），所有变更 API 拒绝直到 drop 后重新 open。
  下次 open 会自动恢复 `preparing` 或清理 `committed` 事务；旧的 clear 事务恢复仍独立生效。
- `SCHEMA_VERSION` 5 → **6**；`meta.json` 打开旧 schema 自动升级到 6，0.6 之前的二进制拒绝打开 v6。
  `clear_all` 把 `checkpoints/` 纳入 rename 事务并在提交后重置为仅 `main` / 空头；
  `doctor` 新增 `memory_checkpoints` 层并检查 `.agfm-restore-tx` / `.agfm-clear-tx`；
  `HubStats` 新增 `memory_checkpoints / memory_branches / memory_branch`，`CleanupReport` 新增 `memory_checkpoints`。
- CLI 新增 `checkpoint create|list|restore|branches|delete`（`restore` 支持 `--branch` / `--no-save`）；
  作为宿主命令拒绝 `--token` / `AGFM_TOKEN`。CLI `stats` / `cleanup` 人类输出同步新增检查点摘要。
- `access/` 保护域不进入检查点：恢复不会回滚命名空间、能力令牌或审计；检查点不是安全配置的备份。

### 兼容性 / 迁移

- **磁盘 schema 5 → 6**：workspace 新增 `checkpoints/` 目录；旧业务文件形状不变，`open` 自动升级 meta。
  升级前备份整个 workspace，升级和回退都先关闭所有 `MemoryHub` 实例；0.6 之前的二进制不能打开 v6。
- 新增公开字段（`HubStats`、`CleanupReport`）会破坏下游的 struct literal 构造；builder 用法与已有方法不变。

### 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1）。
- `cargo test --locked`：**202** 项（51 单元 + 150 集成 + 1 文档）；本轮新增 13 项：
  `tests/memory_checkpoints.rs` 7 + `tests/cli_checkpoint.rs` 2 + `checkpoint` 单元 3 + `hub::poison_tests` 1。
- 覆盖全层恢复与索引重建、默认自动保护、分支切换 / 独立 / 删除保护、损坏副本与损坏 manifest、
  schema 5→6、prepare / committed 中断事务恢复、非 UTF-8 manifest 路径、poisoned hub 与 CLI 端到端。

## agfm-core 0.5.0 — 2026-12-27 · 概念关系图

来源：游戏线 `graph.rs` 与插件关系图经验的通用化（路线图 0.5）。设计见 [`docs/DESIGN.md`](docs/DESIGN.md) §3.13，
来源取舍见 [`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md) §6 的 0.5。

### 新增

- `src/graph.rs`：概念节点 + 有类型 / 权重的有向关系 + 有界多跳联想。
  - `Concept { concept_id, namespace, name, aliases, description, created_at, updated_at }`；
    `ConceptRequest::new(concept_id, name)` + `.namespace / alias(es) / description`；
    `GraphStore::upsert_concept` 保留 `created_at`、完整替换 name / aliases / description；别名按规范化文本去重（丢弃空别名），描述 trim 后空 → `None`；
    同一 `concept_id` 全 workspace 唯一，已属于其它命名空间时 `InvalidInput`（不能跨命名空间复用 / 移动）；
  - `Relation { relation_id, namespace, from, to, kind, weight, note, created_at, updated_at }`；
    `RelationRequest::new(from, to, kind)` + `.weight / note`（默认权重 1.0）；
    `relate` 要求两端概念已存在且在同一命名空间、非自环、kind 非空、weight 有限且在 `(0, 1]`；
    同一 `(from, kind, to)` 再次提交是更新 weight / note（保留 `relation_id` 与 `created_at`）；
    `relation_id = rel_<sha256(namespace, from, kind, to)[..24]>`；方向不同 / kind 不同是另一条边；
  - `remove_concept(concept_id)` 级联删除所有引用它的关系，删除不存在的概念返回 `false`；知识文档上的字符串引用保持不变（变为不可达）；
    `unrelate(relation_id)` 只删关系、返回是否存在；
  - 持久化 `graph/graph.json`：`{ format: "agfm-concept-graph", version: 1, concepts: {...}, relations: {...} }`，单文件原子写；
    写入 / 删除先克隆状态、写盘成功后才替换内存；结构损坏、格式 / 版本不匹配、键与内嵌 ID / 派生 relation_id 不一致、
    关系端点不存在 / 命名空间不一致时 `open` 返回 `Corrupt`（fail-closed）；`doctor` 的 `graph` 层只读报告同一套校验；
  - `GraphStore::{get_concept, list_concepts(namespace), relate, unrelate, get_relation, list_relations(namespace),
    concept_count, relation_count, namespace_stats}`。
- `AssociationOptions`（`Default` + 链式 builder）：`max_hops`（默认 2，1..=8）、`top_k`（默认 10，>0）、
  `hop_decay`（默认 0.5，`(0,1]`）、`min_score`（默认 0.05，`[0,1]`）、`relation_kinds`（只允许这些 kind 参与遍历，空 = 全部）、
  `seeds`（显式种子概念 ID）、`namespace`（只在单个命名空间内联想，概念与最终知识都受限）、`include_archived`（最终知识是否含 Archived，默认 false）。
  `validate()` 校验全部参数，失败 `InvalidInput` 且不遍历。
- 有界多跳联想（`GraphStore::associate` / `associate_scoped`，`MemoryHub::associate`）：
  - 文本种子：概念名 / 概念 ID / 别名 / 描述与查询规范化后完全相等 = 1.0；查询包含长度 ≥2 的词（term） = 0.9；
    查询 token 全在词 token 内 = 0.75；显式种子固定 1.0，可与文本种子同时使用；不存在的种子 → `NotFound`；
  - 遍历：边按**双向**走（方向保留在 `Relation.from/to` 中供解释）；每条边 `score ×= weight × hop_decay`；低于 `min_score` 的路径剪枝；
    同一节点保留最高分路径；最多 `max_hops` 跳；`relation_kinds` 过滤遍历但不遮蔽种子本身；
  - `ConceptHit { concept, score, hops, path: Vec<String> }`（种子 hops=0、path=[seed]；分数四舍五入到 4 位，按分数降序、概念 ID 升序）；
    `GraphAssociation { query, seed_concepts, concepts }`；
  - `associate_scoped(..., readable: Option<&BTreeSet<String>>)`：只有可读命名空间里的概念 / 关系能成为种子 / 路径节点；
    范围外显式种子与不存在同样返回 `NotFound`，不泄露存在性。
- 知识引用概念：`KnowledgeDoc.concepts: Vec<String>`（`#[serde(default, skip_serializing_if = "Vec::is_empty")]`）；
  `RememberRequest.concept / concepts`、`KnowledgeUpdate.concepts / clear_concepts`（完整替换，空集合清空）。
  `remember` 新写入按 `clean_tags` 规范化；确认覆盖按完整写入语义重置 concepts（与 tags 相同）；`unchanged` 的元数据补丁走 `KnowledgeUpdate`。
  未知概念 / 其它命名空间概念的引用可以保存在文档里，但不参与联想（关联时只匹配与文档**同命名空间**且已到达的概念）。
- `MemoryHub::associate(query, &options) -> AssociationResult`：
  - 最终知识过滤：`options.namespace`（如设置）/ 生命周期 `include_archived`（默认只要 Active）/ （会话层）令牌可读命名空间；
  - 每条知识的分数 = 它引用且已到达的同命名空间概念的最高路径分；`matched_concepts` 按分数降序、ID 升序；
    知识按分数降序、doc_id 升序，最后截断到 `top_k`；
  - `AssociatedKnowledge { doc, score, matched_concepts }`；
    `AssociationResult { query, seed_concepts, concepts, knowledge }`。
- `MemoryHub` 包装：`upsert_concept / get_concept / list_concepts / remove_concept / relate / unrelate / get_relation /
  list_relations / concept_count / relation_count / concept_stats / associate`；`HubStats` 新增 `concepts`、`relations`、`concepts_by_namespace`；
  `clear_all` 的 `CLEAR_TARGETS` 加入 `graph` 并在提交后清空 / 重建目录；schema 升到 **5**。
- 访问控制扩展到概念图：`MemorySession::{upsert_concept, get_concept, list_concepts, remove_concept, relate, unrelate,
  get_relation, list_relations, associate}`；按概念 / 关系自身的 `namespace` 检查 `read` / `write`（`relate` 需起点的写权并拒绝跨命名空间端点）；
  `list_*` 静默过滤到可读命名空间；`get_*` 越权 `PermissionDenied`；受限 `associate` 只在可读命名空间内播种 / 遍历并只返回可读命名空间的最终知识，
  不提供隐藏命中计数（与 `search` / `search_episodes` 的 `hidden` 不同，关联结果不包含未授权内容也不列其数量）。
- CLI：`agfm graph concept upsert <id> <name> [--namespace NS] [--alias A]... [--description D]`、
  `graph concept get <id>` / `list [--namespace NS]` / `remove <id>`；
  `graph relation add <from> <to> --kind K [--weight W] [--note N]`、`graph relation get <relation_id>` / `list [--namespace NS]` / `remove <relation_id>`；
  `graph associate <query> [--top-k N] [--max-hops N] [--hop-decay F] [--min-score F] [--seed ID]...
  [--relation-kind K]... [--namespace NS] [--include-archived]`；
  `remember ... --concept ID`、`knowledge update <doc_id> --concept ID... / --clear-concepts`。
  全局 `--token` 现在也适用于 `graph` 命令（走 `MemorySession`）；`stats` 人类输出列出概念 / 关系数量。
- doctor：新增 `graph` 层（概念键 / namespaced 名称、规范 relation_id、权重、端点存在与同命名空间检查）；只读。

### 兼容性 / 迁移

- **磁盘 schema 4 → 5**：`SCHEMA_VERSION = 5`，新增 `graph/` 目录与知识文档的 `concepts` 字段。旧 workspace 打开自动升级 meta；
  0.4 之前的二进制会拒绝 v5，避免忽略图或丢失知识的概念引用。`clear_all` 现在也清空 `graph/`。
- `KnowledgeDoc` 新增默认空字段，旧知识 JSON 无需迁移；`RememberRequest` / `KnowledgeUpdate` 新增字段（builder 用法，旧 struct literal 需补 `concepts`）。

### 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过。
- `cargo test`：**189** 项（47 单元 + 141 集成 + 1 文档）；本轮新增 9 项：`tests/graph.rs` 7 + `tests/cli_graph.rs` 2。

---

## agfm-core 0.4.0 — 2026-12-27 · 通用事件记忆

来源：游戏线 `episode.rs` / `caused_by` / `participant_roles` / `consolidation.rs` 的通用化（路线图 0.4）。
设计见 [`docs/DESIGN.md`](docs/DESIGN.md) §3.12，来源取舍见 [`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md) §6 的 0.4。

### 新增

- `src/episode.rs`：通用 `Episode { episode_id, namespace, occurred_at, summary, kind, participants,
  participant_roles, caused_by, location, importance, tags, source, details, status, status_reason,
  status_changed_at, superseded_by, supersedes, revision, recorded_at }`。
  - `occurred_at: i64` 是宿主定义的逻辑时钟刻度（不是 `game_time`）；`recorded_at` 仍是实际保存的 RFC 3339 时间；
  - `namespace` 就是 core 的命名空间（与知识共用保护域与过滤），不再是普通的 `scope` 标签；
  - `EpisodeRole { Actor, Patient, Target, Beneficiary, Witness }`（含 `FromStr` / `Display`）与
    `EpisodeParticipantRole { participant, role }`；角色指派者自动并入 `participants`；
  - `EpisodeRequest::new(occurred_at, summary)` + `.episode_id / namespace / kind / participant(s) / role /
    caused_by / location / importance / tag(s) / source / details`；
  - 规范化：摘要 / kind 非空、`importance` 1..=5、参与者 / 角色 / 标签 / 因果引用不得为空；
    参与者与标签按规范化文本去重，角色指派按 (participant, role) 去重；`caused_by` 只能引用**同命名空间里已存在**的事件，不能引用自己；
  - 只追加：`episode_id` 已存在返回 `InvalidInput`，绝不覆盖；自动 ID 为 `ep_<16hex>`；
    `episodes/<hashed_stem(episode_id, "episode")>.json`，逐条原子写盘、内存索引增量维护。
- `EpisodeStore`：`record / get / list / search / search_scoped / retract / correct / remove /
  namespace_stats / reset_after_clear`；加载时 JSON 损坏、ID 与文件名不匹配、重复 ID 的路径进入
  `protected_paths`，永不覆盖（`remove` 也拒绝只删受保护路径）。
- `EpisodeStatus { Active, Retracted, Superseded }`：
  - `retract_episode(id, reason, at) -> EpisodeCorrection`：原文 / 参与方式全部保留，只追加
    `status=retracted, status_reason, status_changed_at, revision+=1`；重复撤回相同原因幂等（不改写第一次的审计时间），
    不能把已撤回改成别的原因、不能撤回已更正的旧事件；
  - `correct_episode(id, replacement: EpisodeRequest, reason, at) -> EpisodeCorrection`：记录新事件
    （`supersedes = Some(旧 ID)`），旧事件 `status=superseded`、`superseded_by = Some(新 ID)`、`status_reason / status_changed_at / revision+1`，旧原文不覆盖；
    替代事件强制落在旧事件的命名空间；旧事件必须是 Active；可以继续更正替代事件形成链式历史；
    相同参数重试幂等（含上次只写了一半的窗口：先找内容相同、`supersedes` 指向旧事件的替代事件再完成旧事件标记）；
  - `EpisodeCorrection { episode_id, superseded_by: Option<String>, reason, at }` 是撤回 / 更正的审计结果。
- `EpisodeSearchOptions`（全部条件 AND）：`top_k`（默认 10）、`namespace`、`participants`（全部出席）、
  `participant_roles`（全部匹配）、`location`、`kind`、`from_occurred_at / to_occurred_at`（闭区间）、
  `min_importance`、`include_withdrawn`。`EpisodeHit { episode, score, snippet }`。
  - 空查询是浏览：按 `occurred_at` 倒序，其次 importance / recorded_at / ID；非空查询做词面 BM25
    （摘要、kind、参与者、地点、标签），只在同一查询内可比；
  - 默认只返回 Active；`include_withdrawn(true)` 才纳入已撤回 / 已更正的旧事件；`get / list` 始终包含旧事件；
  - `search_scoped(query, options, readable)` 返回 `EpisodeSearchOutcome { hits, hidden }`：
    `hidden` 是未授权命名空间里本应命中的数量（截断前统计，只给数量不泄露正文）。
- `MemoryHub` 包装：`record_episode / get_episode / list_episodes / search_episodes / retract_episode /
  correct_episode / remove_episode / episode_count / episode_stats`；`HubStats` 新增 `episodes` 与
  `episodes_by_namespace`；`clear_all` 的 `CLEAR_TARGETS` 加入 `episodes` 并在提交后重置（空目录保留）；
  schema 升到 **4**，旧 workspace 打开自动升级 meta。
- 访问控制扩展到 Episode：`MemorySession::record_episode / get_episode / list_episodes / search_episodes /
  retract_episode / correct_episode / remove_episode`，按事件自身的 `namespace` 检查 `read` / `write`；
  只读令牌不能写 / 撤回 / 更正 / 删除；`search_episodes` 返回带 `hidden` 的 `EpisodeSearchOutcome`。
- `src/consolidation.rs`：`ConsolidationPolicy { min_importance（默认 4）, category, namespace: Option<String>,
  episode_kinds, from_occurred_at, to_occurred_at, max_items（默认 20） }` + `new(category)` + 链式 builder + `validate()`；
  `ConsolidationOutcome { Created, LinkedExisting, Updated, NeedsConfirmation }`、
  `ConsolidationItem { episode_id, outcome, doc_id, similarity, conflict_reason }`、
  `ConsolidationReport { scanned_episodes, skipped_withdrawn, skipped_by_policy, already_linked, deferred_by_limit,
  created, linked_existing, updated, needs_confirmation, items }`。
- `MemoryHub::remember_from_episode(episode_id, RememberRequest)`：要求请求与事件同命名空间、事件仍 Active；
  把 `Evidence { kind: "episode", reference: episode_id, at: Some(recorded_at) }` 放入请求证据；
  走既有 `remember` 冲突 / 确认规则；`Unchanged` 且缺证据时通过 `KnowledgeUpdate::evidence` 补齐；
  按 `kind + reference` 幂等（不重复追加同一条证据）。
- `MemoryHub::consolidate_episodes(&policy)`：显式把重要 Active Episode 摘要**原样**巩固为知识（不调用 LLM、不自动生成新事实）：
  - 只处理 Active；已撤回 / 已更正的一律跳过并计入 `skipped_withdrawn`；
  - 按 `min_importance / namespace / kind / 发生时间` 过滤；`max_items` 只限制本次未关联的尝试条数；
  - 知识 namespace 永远等于来源事件的 namespace，`source = "episode:<id>"`，`importance = episode.importance`，
    tags 沿用，`last_reinforced_at` 保持 `None`（不伪造知识生命周期锚点）；
  - 已有关联（任意知识以 `kind=episode` 引用它）计入 `already_linked` 不再尝试；
    相同正文复用既有知识并补证据（`linked_existing`）；相似 / 冲突只报告 `needs_confirmation`，不自动确认、不改已有知识、
    不写证据；证据链就是幂等账本，重复调用 / 重启后不重复创建。
- CLI：`agfm episode record|get|list|search|retract|correct|remove|consolidate`。
  - `record <summary> --occurred-at N [--episode-id ID] [--namespace NS] [--kind K] [--participant P]...
    [--role P:ROLE]... [--caused-by ID]... [--location L] [--importance 1..5] [--tag T]... [--source S] [--details JSON]`；
  - `search <query> [--top-k N] [--namespace NS] [--kind K] [--participant P]... [--role P:ROLE]... [--location L]
    [--from N] [--to N] [--min-importance N] [--include-withdrawn]`（空 query 为浏览；带令牌的 `--json` 输出 `{hits, hidden}`）；
  - `retract <id> --reason R --at N`、`correct <id> [--new-id ID] --reason R --at N <summary> --occurred-at N ...`
    （更正用与 record 相同的事件字段）、`get <id>`、`list [--namespace NS]`、`remove <id>`；
  - `consolidate --category C [--min-importance N] [--namespace NS] [--kind K]... [--from N] [--to N] [--max-items N]`；
  - 全局 `--token` 现在也适用于 episode 的读写（走 `MemorySession`，按事件命名空间授权）；
    `episode consolidate` 是宿主批量命令，带令牌直接拒绝；`lifecycle` 仍是宿主命令。
- doctor：新增 `episodes` 层，检查 `episode_id` 非空 / 与文件名一致 / 不重复，并报告越界 `importance` 与非法 `namespace`（只读）。

### 兼容性 / 迁移

- **磁盘 schema 3 → 4**：`SCHEMA_VERSION = 4`，新增 `episodes/` 目录。旧 schema 打开时自动升级 meta；
  0.2.x / 0.3.x 二进制会因 `schema_version > 自身` 拒绝打开，避免旧版本忽略新目录或新字段。
  `clear_all` 现在也清空 `episodes/`（命名空间 / 能力令牌仍保留）。
- `HubStats` 与 `ConsolidationReport` 等新增公开结构字段；`SearchOutcome` / 知识 API 不变。

### 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1）。
- `cargo test`：**180** 项（47 单元 + 132 集成 + 1 文档）；本轮新增 13 项：`tests/episode.rs` 11 + `tests/cli_episode.rs` 2。

---

## agfm-core 0.3.0 — 2026-12-27 · 生命周期与回收

来源：游戏线 `lifecycle` + 插件的重要度 / TTL（路线图 0.3）。设计见 [`docs/DESIGN.md`](docs/DESIGN.md) §3.11，
来源取舍见 [`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md) §6 的 0.3。

### 新增

- `src/lifecycle.rs`：`LifecycleStatus { Active, Archived }`、`LifecyclePolicy { stale_after, archive_at_or_below, archive_expired }`
  （`new(stale_after)` 默认 `archive_at_or_below = 1`、`archive_expired = true`，`validate()`）、
  `LifecycleArchiveReason { TtlExpired, Decayed }`、`LifecycleArchivedItem { doc_id, namespace, reason, effective_importance, decay_steps }`、
  `LifecycleReport { now, applied, archived, skipped_pinned, active, archived_total }`、`validate_importance` / `validate_ttl` 与
  `MIN/DEFAULT/MAX_MEMORY_IMPORTANCE`（1/3/5）。库入口 `agfm_core::lifecycle` 与顶层 re-export。
- `KnowledgeDoc` 新字段（全部有 serde 缺省，旧文档读为默认值）：`importance: u8`（1..=5，默认 3）、`pinned: bool`、
  `status: LifecycleStatus`、`reinforcement_count: u32`、`last_reinforced_at: Option<i64>`（衰减 / TTL 的唯一锚点，无锚点不衰减、TTL 不生效）、
  `ttl: Option<i64>`（逻辑时钟单位、必须 > 0；`anchor + ttl <= now` 到期，每次强化续期）。
  `KnowledgeDoc::is_active / effective_importance_at / ttl_expired_at`。
- `RememberRequest::importance / pinned / ttl / last_reinforced_at`（非法 importance / ttl → `InvalidInput`；`remember` 是完整写入请求：
  确认覆盖按请求写回生命周期字段、重置强化计数、锚点并复活为 Active；同文 `Unchanged` 不复活，请用 reinforce）。
- `KnowledgeUpdate::importance / pinned / archive() / activate() / ttl / clear_ttl`：手动软归档对 pinned 也生效；无变化不涨 revision。
- `KnowledgeStore::reinforce` / `MemoryHub::reinforce_knowledge(doc_id, now)`：重要度 +1（封顶 5）、`reinforcement_count +1`、
  `last_reinforced_at = now`、`status = Active`、`revision +1`、`changes += "reinforced"`；`now` 早于原锚点 → `InvalidInput` 且不改状态。
- `MemorySession::reinforce(doc_id, now)`：按**文档所在命名空间**要求 `write`（read / confirm 不够）；越权 `PermissionDenied` + denied 审计，
  反馈只落文档自身（不跨命名空间记账）。
- `KnowledgeStore::sweep_lifecycle(now, &policy, apply)` / `MemoryHub::sweep_lifecycle`：按显式逻辑时钟 `now` 预览 / 应用回收：
  - `steps = floor((now - last_reinforced_at) / stale_after)`（无锚点 / `now <= anchor` → 0），`effective = max(1, importance - steps)`（不回写原字段）；
    `archive_at_or_below > 0 && steps > 0 && effective <= 阈值` → `Decayed`；`0` 关闭衰减归档；
  - `archive_expired` 且 TTL 到期 → `TtlExpired`；`archive_expired(false)` 不按 TTL 归档；
  - `pinned` 的 Active 跳过自动归档（计入 `skipped_pinned`）；已 Archived 的不重复处理；
  - `apply=false` 只读预览（不改盘 / 内存）；`apply=true` 逐条原子写盘：只改 `status / revision / updated_at / changes`
    （`lifecycle_decayed` / `lifecycle_expired`），不删除文件、不改正文 / 向量 / 原 `importance`；中途失败已归档的保持归档，重试只处理剩余候选（幂等）。
- `SearchOptions::include_archived(bool)`（默认 false）/ `SearchHit` 新增 `importance / pinned / status`：默认检索跳过 Archived，
  `include_archived(true)` 可查；`get / list / knowledge_stats / list_namespaces` 仍包含归档；归档仍参与同命名空间 + 同分类冲突闸门。
- CLI：`agfm lifecycle <now> --stale-after N [--archive-at-or-below 0..5] [--keep-expired] [--apply]`（默认只预览；支持 `--json`）；
  `agfm knowledge reinforce <doc_id> --now N`（带令牌走受限会话）；`recall --include-archived`；
  `remember --importance / --pinned / --ttl / --last-reinforced-at`；`knowledge update --importance / --pinned / --archive / --activate / --ttl / --clear-ttl`；
  `knowledge list` 显示 `imp= / pinned / status=`；`lifecycle` 是宿主命令，不接受 `--token`。
- doctor：知识层新增报告越界 `importance`（不在 1..=5）与非正 `ttl`（不会生效）；只读、不自动改写。

### 兼容性 / 迁移

- **磁盘 schema 2 → 3**：`SCHEMA_VERSION = 3`。新生命周期字段均有缺省，旧 v1 / v2 文档读取后为
  `importance=3 / pinned=false / status=active / reinforcement_count=0 / last_reinforced_at=None / ttl=None`；打开旧 workspace 时 meta 自动升到 3，
  0.2.x 二进制会拒绝 v3（避免旧二进制读后写丢字段）。升级前请备份并关闭所有 `MemoryHub`。
- 取消 `SearchHit` / `KnowledgeDoc` 纯字面量构造的外部兼容（新增公开字段）；`RememberRequest::new` / `KnowledgeUpdate::new` / `SearchOptions::default` 用法不变。

### 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1）。
- `cargo test`：**167** 项（47 单元 + 119 集成 + 1 文档）；本轮新增 18 项：`tests/lifecycle.rs` 12 + `tests/cli_lifecycle.rs` 2 + `lifecycle` 单元 4。

---

## agfm-core 0.2.1 — 2026-12-27 · 共同底座对齐：从游戏线回灌通用加固

> **发布状态**：已发布至 GitHub（tag / release `agfm-core-v0.2.1`，提交 `d2b3ee0`）与 crates.io（`agfm-core 0.2.1`，2026-12-27）。`main` 上 0.2.1 之后的 0.3–0.8 及协议 v2 / v3 开发内容不包含在本发布内。

`agfm-core` 与游戏线 `ai-game-for-memory` 同源派生、共用十几个引擎模块。本轮逐文件对账游戏线 `df075b2`（0.8.1 之后）
与 core 0.2.0 的共享模块，把**不带游戏语义**的通用修复回灌 core。共享模块清单、回灌约定与未跟进差异见
[`docs/SHARED_CORE.md`](docs/SHARED_CORE.md)，发布说明见
[`docs/release-notes-agfm-core-v0.2.1.md`](docs/release-notes-agfm-core-v0.2.1.md)。

### 文件与持久化安全

- `util::read_json_file`、snapshot / context / staging / hub 的读取只把 `NotFound` 当不存在（不再用 `Path::exists()` 吞元数据错误）。
- `safe_stem` 有界（≤223 字节）/ `hashed_stem` 有界（≤250 字节，+`.json` ≤255）；Windows 设备名（CON/PRN/AUX/NUL/COM1–9/LPT1–9）
  自动哈希；原子写临时文件名不再拼接目标文件名。
- 新增内部工具 `path_identity`（Windows / macOS 大小写不敏感）、`has_json_extension`、`path_entry_exists`。
- 知识 / 行为写入前检查路径身份碰撞与已占用 / 受保护文件，命中返回 `Corrupt`（不再覆盖）。
- 损坏 / 错绑 / 重复的知识文件进入 `protected_paths`（加载跳过、永不覆盖、`clear_all` 解除）；行为文件遇错绑 / 重复 ID 整组 `blocked_ids` 失败关闭。
- 快照新旧改为 `(绝对秒, 纳秒, 名称冲突序号, id)`，`_2` 不再压过毫秒更晚的快照；损坏候选 ID 本地钟面 DST 回拨取较晚、gap 返回 None。
- staging `close()` 返回 `Result`：`flush` 失败向上报错并丢弃失败句柄；滚动 / `clear_all` 的关闭失败不再静默；`rollback_last` 关闭失败保留 `last_append`。
- `fs4` 0.13 → **1.1.1**（`TryLockError`，仅 `WouldBlock` 映射 `Locked` / 诊断占用）；只读诊断共享锁改为只读打开锁文件（只读锁文件不再阻断 doctor）；
  `sha2` 0.10 → **`=0.11.0`**；新增 SHA-256 已知答案向量测试。

### 知识 / 检索 / 上下文

- 外部向量维度：确认覆盖可用新维度替换条目自己的向量（`validate_vector_dimension_except(..., Some(doc_id))`）；新建才与全库比较；
  `search` 对 `query_vector` 的维度校验在空查询与 `Bm25` 下也生效。
- 检索先校验选项：`top_k == 0` / 非法 `namespace` / 空或非有限 `query_vector` 在空查询早退之前返回 `InvalidInput`。
- 确认覆盖保留旧证据并与请求证据去重合并（清空请显式 `KnowledgeUpdate::evidence(vec![])`）。
- `update_metadata` 改分类不能再绕过相似闸门：目标分类 + 同命名空间内再做 Jaccard 相似检查；同文检查补上同命名空间约束。
- 恢复的超限上下文在下一次 `add` 先按当前上限规范化（淘汰 / 截断），调用后严格 `current_tokens <= max_tokens`；
  新条目被立即淘汰时 `add` 返回 `Ok(false)` 并回滚本次淘汰。

### doctor / 恢复

- doctor 扩展名大小写不敏感；新增 `check_bound_json_files`（知识 `doc_id` / 行为 `behavior_id` 必须非空、与 `hashed_stem` 文件名一致、不重复）；
  新增 `check_transactions`（遗留 `.agfm-clear-tx` 目录以 `transactions` 层报告不健康，只读）。
- `recover_clear_transactions` / `rollback_clear_moves` 用 `file_type()` / `symlink_metadata` 区分 `NotFound` 与其它错误；`manifest.json` 只有 `NotFound`
  才当作尚未移动；已提交事务清理失败不再忽略；`meta.json` 读取用 `NotFound` 分支；`clear_all` 的 staging 关闭失败清理事务壳并返回错误；
  `MemoryHub::close` 向上返回 staging 的 `flush` 错误。

### 未跟进（有意）

- `config.rs` 默认值调参（60_000 / 0.55 / 0.1）——会改变 0.2.0 默认行为，留作单独决定。
- 游戏线 `poisoned` 状态机——归路线图 0.8；`chrono → jiff` 迁移（`util::now_local` 返回类型变更）——0.3.0 破坏性变更候选。
- 游戏语义（scope/holder/perspective/有效期/生命周期字段、Episode、graph、checkpoint、consolidation、GameMemory）不搬。

### 兼容性 / 验证

- 磁盘格式不变（`SCHEMA_VERSION` 仍为 2）；依赖变更见上。
- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1 stable）。
- `cargo test`：**149** 项（43 单元 + 105 集成 + 1 文档）。新增 16 项：`tests/shared_core_regressions.rs` 12 项 + `util`/`staging` 单元 4 项；既有 133 项全通过。

---

## agfm-core 0.2.0 — 2026-12-26 · OS 方向第一版：保护域（命名空间、能力令牌、访问审计）

从插件线 `dsh-ai-for-memory`（对话隔离 / 单向授权 / hidden 提示 / 模型自述不是事实）与游戏线
`ai-game-for-memory`（宿主声明的 scope 不是权限边界、fail-closed、带版本的持久格式）反哺通用内核。
为什么是这些、接下来按 OS 职责排的路线图见 [`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md)，
发布说明见 [`docs/release-notes-agfm-core-v0.2.0.md`](docs/release-notes-agfm-core-v0.2.0.md)。

### 新增

- **命名空间**：`MemoryHub::create_namespace / list_namespaces`、`NamespaceInfo`、`DEFAULT_NAMESPACE`、
  `validate_namespace_name`、`RememberRequest::namespace`、`KnowledgeDoc.namespace`、
  `SearchOptions::namespace`、`SearchHit.namespace`。`default` 总是存在（旧数据全部归入）；
  名字 1–64 字节、小写字母 / 数字开头、仅含 `a-z0-9_-.`；命名空间只增不删。
- **能力令牌**：`GrantRequest`（`rights` × `namespaces`，可选 `expires_at`）、`AccessRight::{Read, Write, Confirm}`、
  `GrantedCapability`、`CapabilityInfo`、`MemoryHub::grant_capability / revoke_capability / list_capabilities`。
  用 `getrandom` 签发 `cap_<12hex>.<64hex>`；明文只在返回值出现一次，磁盘只保存 secret 的 SHA-256；
  `write` / `confirm` 蕴含 `read`，`confirm` 不随写入权下发；可撤销、可过期。
- **受限会话**：`MemoryHub::session(&token) -> MemorySession<'_>`，提供 `remember / search / get / list /
  confirm / update_metadata / remove`。越权一律返回新增的 `MemoryError::PermissionDenied`，不写盘；
  `SearchOutcome { hits, hidden }` 对未授权且本应命中的文档只报告数量。
- **访问审计**：`access/audit.log` JSONL（`AccessAuditKind::{NamespaceCreated, CapabilityGranted,
  CapabilityRevoked, Denied}`）、`AccessAuditEvent`、`MemoryHub::access_audit()`。旁路记录，不含 secret 与知识正文。
- **CLI**：`agfm namespace create|list`、`agfm capability grant|list|revoke|audit`；
  全局 `--token` / `AGFM_TOKEN`（`hide_env_values`）使 `remember / recall / knowledge ...` 以令牌身份运行，
  其它命令带令牌被拒绝；`--namespace` 过滤；带令牌 `recall --json` 为 `{"hits":[...],"hidden":N}`（不带令牌保持原数组）。
- **统计与体检**：`HubStats` 新增 `namespaces / active_capabilities`；`doctor` 新增 `access` 层检查，
  能力 / 命名空间文件损坏时 `open` fail-closed 返回 `Corrupt`；审计坏行按行报告。

### 行为变化

- **冲突闸门按命名空间隔离**：同文 / 相似文本只在同命名空间 + 同分类内去重或要求确认；
  `doc_id` 仍全 workspace 唯一，跨命名空间复用返回 `InvalidInput` 且不泄露另一侧正文。
- **`clear_all` 不清保护配置**：命名空间与能力令牌保留；清空后旧令牌继续有效但读不到已删文档。
- **schema 1 → 2（破坏性）**：`SCHEMA_VERSION = 2`；旧知识缺 `namespace` 读为 `default`；
  打开 v1 workspace 时自动把 `meta.json` 升为 2 并补建 `access/`。0.1.0 二进制会拒绝 v2。
  默认命名空间的自动 `doc_id` 派生不变。新增依赖 `getrandom = "0.2"`。
- **`HubStats` / `SearchHit` / `KnowledgeDoc` 的 JSON 输出**增加字段（`namespaces`、`active_capabilities`、
  `namespace` 等），旧读取方需容忍未知字段。

### 验证

`cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`、
`cargo run --example demo` 在 Windows + Rust 1.100.1（stable）通过（CI 仍固定 1.85.1，本版未用高于 MSRV 的语法 / API）。
测试 **133** 项（39 单元 + 93 集成 + 1 文档）；
新增 `tests/access_control.rs` 13 项（命名空间校验与持久化、跨命名空间冲突隔离、读写确认权利分离、
撤销 / 过期 / 篡改 / 无效令牌、重开与 secret 不落盘、审计、`clear_all` 保留保护状态、doctor fail-closed、
v1 → v2 迁移）与 `tests/cli_access.rs` 1 项端到端。

---

## agfm-core 0.1.0 — 2026-12-18 · 通用内核初版

首个以 `agfm-core` 发布的版本，从 `ai-game-for-memory 0.1.2` 的通用引擎派生。
原仓库与原包继续保留，两条线并行开发，不是替代或下线关系；本包名重新从 `0.1.0` 编号，不代表能力或磁盘格式回退。

### 品牌与定位

- 包名改为 `agfm-core`，Rust 库导入名改为 `agfm_core`；CLI 仍为 `agfm`，沿用 `AGFM_WORKSPACE`
  与既有子命令 / JSON 输出。仓库、文档、crate 徽章与发布说明统一指向 `agfm-core`。
- crate 描述、关键词和分类去掉游戏定位，改为本地优先的分层记忆引擎；README 的宿主、流程图和能力说明
  改为通用 AI 应用 / Agent 叙事，游戏不再作为默认场景。
- crate 文档、`--help`、默认数据目录名、示例与设计文档中的游戏专属措辞改为中性示例；公开 API 与算法未改。
  行为三态、证据来源、知识分类等 API 本就不要求游戏专属值，仍由宿主自由填写。

### 兼容性

- 新 workspace 的 `meta.json` 写 `"format": "agfm-core"`；读取时继续接受旧标识
  `"ai-game-for-memory"`，打开旧 workspace 不会改写它，旧二进制仍可回退读取。
  `doctor` 同样接受两种标识；其他业务文件布局与 schema v1 不变。
- 默认 workspace 目录由 `ai_game_for_memory_data` 改为 `agfm_core_data`。旧目录不自动搬移；
  从原包接入已有 workspace 时可显式 `-w ai_game_for_memory_data` 或先备份再改名。README 新增兼容说明。
- 新增“旧 workspace 标识可读、可写且体检健康”的回归测试；测试总数 119（39 单元 + 79 集成 + 1 文档）。

---

以下条目为共同历史中 `ai-game-for-memory` 0.1.0–0.1.2 的发布记录，保留当时的技术内容与包名。

## 0.1.2 — 2026-12-18 · 元数据更新、清理事务与诊断协调

### 新增

- **知识元数据更新 API**：新增 `KnowledgeUpdate`、`KnowledgeStore::update_metadata` 与 `MemoryHub::update_knowledge_metadata`。可显式设置 `category / source / provenance / verified / confidence / tags / evidence / vector`，支持清空可选字段；无变化不升 revision，有变化才原子写盘、`revision + 1`、追加 `metadata_updated` 并重建分类 / 标签 / 向量索引。非法输入与写盘失败不改内存；移入已有同文条目的分类会被拒绝。CLI 新增 `agfm knowledge update`（标量、标签及清空 flags；evidence / vector 通过 Rust API）。
- **可恢复的 `clear_all` 事务**：所有业务数据路径先原子 rename 到 `.agfm-clear-tx` 备份，清单从 `preparing` 提交为 `committed` 后才清内存并删除备份。提交前移动 / 清单写入失败会全部移回原位、内存不变；提交点之后立即重置内存。进程中断后下次打开会自动回滚未提交事务或完成已提交清理。事务目录由打开 workspace 时自动恢复，不删除 `meta.json` / 锁。
- **诊断与写者协调**：`DoctorReport` 新增 `busy: bool`。独立 `diagnose_workspace` 对已存在的 `.agfm.lock` 取共享锁；有活跃写者时返回 `healthy=false, busy=true, checked_files=0` 的未扫描报告，不再把写入中的 JSONL 尾行误报为损坏。已持锁的 `MemoryHub::doctor` 仍直接扫描。

### 加固

- `clear_context` 在上下文清空保存失败时删除本次自动创建的 `before_context_clear` 快照，避免失败后留下无用快照。
- 归档扫描在写入前对 `(category, dedup_id)` 做同批去重：同一 staging 文件里重复的合法行只写一条 `ARCHIVE_ENTRY`，重复项计入 `skipped`。
- 决策审查 ID 从 32 位 `decision_<8hex>` 加长到 64 位 `decision_<16hex>`，并在写盘前检查目标文件未占用，避免覆盖历史审查记录。

### API / 行为变化

- 新增公开导出 `KnowledgeUpdate`；`DoctorReport` 增加 `busy` 字段（JSON 输出同步增加）。
- `MemoryHub::clear_all` 返回的删除文件数现在统计事务移动的全部数据文件（含 `context_state.json`），并保留空目录结构与空上下文文件。
- 新增 7 项回归测试；测试总数 118（39 单元 + 78 集成 + 1 文档）。README / DESIGN 同步更新。

## 0.1.1 — 2026-12-17 · 数据安全与体检修复

### 修复

- **只读体检**：新增 `diagnose_workspace(path)`；`agfm doctor` 不再先创建 / 打开 `MemoryHub`，不会创建目录、写 meta 或抢独占锁。`meta.json` / `context_state.json` 损坏、workspace 不存在、目录不可读都会进入 `DoctorReport`，`--json` 输出报告并退出 2。
- **清理保护**：归档扫描把无法解析的坏行计入 `failed`；`full_cleanup` 在有坏行时不再删除过期 staging 文件。
- **崩溃尾巴**：staging / archival 的 JSONL 改为按字节切行，单行截断的 UTF-8 只算该行损坏；staging 写失败会关闭并重置行数缓存，`stage` 随后写上下文失败会截断回滚刚追加的行。
- **失败回滚**：`ContextWindow` 保存失败回滚内存；知识删除改为先删文件后更新内存，`clear_all` 失败后从磁盘重建视图；`append_json_lines` 写入 / flush 失败时截断回原长度。行为状态变化改为 `pending_transition` 写前意图 + 带 `transition_id` 的迁移日志，普通失败回滚旧状态并返回组合错误，进程在状态与日志之间中断则由下次打开补写或清除，不重复、不静默丢失审计。
- **知识检索**：`conflict_threshold=0` 仍保留同分类完全同文的幂等去重；`query_vector` 校验非空 / 有限 / 同维，写入端也拒绝混入不同维度的外部向量；`text::cosine` 不再截断比较不同长度向量；hybrid 向量权重为 0 不再返回零分向量命中；摘要对整串做与索引相同的规范化，再用前缀二分映射回原文（覆盖全角、组合字符与小写扩张）。
- **快照**：按快照内嵌创建时间和数值序号排序 / 取最新，不再依赖文件 mtime；损坏候选只在按 ID 时间/序号可能比当前最佳有效快照更新时才报告错误，不静默恢复旧快照，较旧损坏或仅共享前缀的其它名称不阻断查询。
- **边界**：极小正的 `context_eviction_ratio` 不会导致窗口突破上限；`meta.json` 校验 `format` 和整数 `schema_version`，缺失 / 类型错误按 `Corrupt` 拒绝。
- **CLI**：`remember` 需确认退出 3，`decide` 需更多信息退出 3、拒绝退出 4，`archive` / `cleanup` 有失败退出 2，`clear-all` 缺 `--yes` 的 JSON 输出统一为结构化对象；`--json` 下的运行期错误输出 `{"ok":false,"error":...}`。

### API / 行为变化

- 上层 Store 的构造器（`StagingLog::new`、`KnowledgeStore::new`、`SnapshotStore::new` 等）改为 crate 内部可见；外部统一通过持有 workspace 锁的 `MemoryHub` 使用。`SnapshotStore::create/delete/clear_all`、`MemoryHub::delete_snapshot` 要求 `&mut self`。
- `MemoryHub::close` 改为 `&mut self`，与“关闭后还可继续使用”的文档一致。
- `Behavior` 新增 `pending_transition: Option<BehaviorTransition>`（序列化时 `None` 省略，旧行为 JSON 仍可读），并导出 `BehaviorTransition`；迁移日志每行新增 `transition_id` 字段。
- 新增回归测试；测试总数 108（37 单元 + 70 集成 + 1 文档）。README / DESIGN 同步更新。

## 0.1.0 — 2026-12-17 · 首个 Rust 版本

Python 原型重构为独立的 Rust 记忆引擎（库 `ai_game_for_memory` + CLI `agfm`）。

### 新增 / 重构

- **类型化配置、错误与枚举**：`Config` + `with_*` builder 校验；`MemoryError`；`RiskLevel / VerifyStatus / CoarseType / ArchiveCategory / ReviewOutcome / Provenance / BehaviorStatus / SearchMode`。
- **持久化硬化**：所有整文件 JSON 原子写（临时文件 + `sync_all` + rename）；workspace 级操作系统独占锁（`fs4`），二次打开返回 `MemoryError::Locked`；staging 半行修复；`doctor()` 只读体检报告（坏行 / 坏文件 / 未知归档记录）。
- **知识治理**：知识卡片新增 `source / provenance / verified / confidence / tags / evidence / revision / changes`；默认“模型自述、未确认”；`confirm_knowledge` 升级为已验证；检索按 trust 权重降权未确认模型自述。
- **冲突 / 更新闸门**：`remember` 支持 `needs_confirmation`（显式 `doc_id` 已存在且不同 / 同分类 Jaccard ≥ 阈值）；`confirm` 才覆盖，旧正文入 `changes`，`revision + 1`；显式新 `doc_id` + `confirm` 创建独立条目。
- **检索重做**：NFKC 归一化、CJK 单字 + bigram、拉丁词 / 数字；tags 与 category 入索引；BM25 (k1=1.5, b=0.75) 与 128 维 CRC32 哈希向量用 **RRF** 融合（K=10，向量权重默认 0.5）；命中带 ranks / trust / snippet；支持外部向量 + `query_vector`；去除原型 min-max 线性混合。
- **决策审查改版**：废弃“理由长度决定结果”；改为结构闸门（`irreversible=true` 一律拒绝；低 / 配置范围内中风险自动放行；缺理由 / 缺可逆性声明 / 可逆但缺恢复路径 → `needs_more_info`；可逆 + 有恢复路径 → 批准）。长度占比仅作 `audit.advisory_only = true` 的审计字段。
- **上下文窗口**：结构化 `ContextEntry / ContextState`；严格 token 上界 + 截断标记；空上下文快照可恢复并清空窗口；兼容读取原型旧纯文本上下文格式。
- **快照**：完整 JSON state + 结构化上下文；名称 / 前缀 / ID 解析；同秒同名自动序号；删除接口路径穿越防护。
- **行为三态**：重新 `register` 更新定义并在状态变化时写审计；`transitions.log`；幂等的同状态调用。
- **CLI `agfm`**：stage / log / archive / snapshot / remember / recall / knowledge / decide / behavior / context / cleanup / stats / doctor / clear-all，全部支持 `--json`；`doctor` 损坏退出码 2；`clear-all` 需 `--yes`。
- **工程**：`examples/demo.rs`、README 重写、`docs/DESIGN.md`、CI（fmt / clippy / test / demo）、89 项测试。
- **兼容性**：旧 `context_state.json`、快照纯文本 `context`、旧 staging / archival / behaviors 字段形状可读；旧 `rag_index/documents` 知识不自动迁移；旧决策记录字段不同不读取。

### 移除

- Python 包 `ai_game_for_memory/`、`pyproject.toml`、Python 示例与测试（完整保留在 `prototype` 分支，已冻结、不再更新；也在 git 历史中）。
