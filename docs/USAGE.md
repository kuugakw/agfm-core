# AGFM Core 使用手册

> 面向集成者：每一层解决什么问题、常用 API、行为与边界。本文对应最新发布 **0.11.3**（2027-01-02）。
> 第一次接入先读[根 README](../README.md)；0.11.3 的安全、擦除、审计与 guard 升级见[发布说明](release-notes-agfm-core-v0.11.3.md)，0.11.2 的检索预算、宿主协作与限制见[上一版发布说明](release-notes-agfm-core-v0.11.2.md)。命令行见 [CLI 参考](CLI.md)，
> 协议见[协议参考](PROTOCOL.md)，配置与运维见[运行与数据](OPERATIONS.md)。精确字段、方法和错误类型以
> [docs.rs 的 Rust API 文档](https://docs.rs/agfm-core)或本地 `cargo doc --workspace --no-deps --open` 为准。

## 1. 先选对层

| 你要记住的东西 | 用哪层 | 不要拿它当什么 |
|---|---|---|
| 刚刚发生的过程、工具调用、思考轨迹 | staging，按分类整理到 archival | 不是经过确认的事实 |
| 当前模型马上要看的短文本 | context | 不是永久知识或有来源保证 |
| 可检索、可确认、可更正的结论与事实 | knowledge | 不是事件原始记录或自动推断器 |
| 谁在何时做了什么、撤回与更正 | episodes | 不是任意 SQL 事件库；更正需显式记录 |
| 概念之间的有类型关系 | graph | 不自动抽实体，不是通用图数据库 |
| 某个小状态 / 上下文的精确存档 | snapshots | 不是全量记忆备份 |
| 全部业务记忆的版本与试分支 | checkpoints | 不包含权限 / 令牌，不是加密备份 |
| 一次高风险选择的审查、行为所处状态 | decisions / behaviors | 不是安全边界或权限控制 |

所有层都通过 `MemoryHub` 使用。它打开 workspace 时取得独占锁；`open` 的路径默认是 `agfm_core_data`。
所有写方法需要 `&mut self`，只读方法用 `&self`；没有多写者协调。错误统一为 `MemoryError`，超时、参数、权限、配额、损坏、锁冲突等可分支处理。

## 2. 最短的 Rust 流程

```rust,no_run
use agfm_core::{MemoryHub, RememberRequest, SearchOptions};

fn example() -> Result<(), agfm_core::MemoryError> {
    let mut hub = MemoryHub::open("project_memory")?;
    hub.remember(
        RememberRequest::new("项目默认端口是 8080", "project_facts")
            .source("dialogue")
            .tag("network"),
    )?;
    for hit in hub.search("默认端口", &SearchOptions::default().top_k(3))? {
        println!("{:.4} {} {}", hit.score, hit.doc_id, hit.snippet);
    }
    Ok(())
}
```

`MemoryHub` 是原生 API 的全权入口；`MemorySession` 是带令牌权利的受限视图（见第 10 节）。非 Rust 宿主用 `EngineMemory` /
`ScopedEngineMemory` 的版本化 JSON 协议（见[协议参考](PROTOCOL.md)）。

## 3. 过程与工作记忆

### staging：追加过程

`stage_action` / `stage_decision` 等 `stage_*` 方法把一条过程记录追加到按 `staging_roll_hours` 滚动的 JSONL，同时加入上下文。
`StageOptions` 可覆盖风险、验证与任意 `metadata`。每条记录有 `dedup_id`，用来在归档重放时去重；按小时文件可搬迁且仍保持同一 ID。
读取时坏行跳过并由 `doctor` 报告；doctor 流式校验 JSONL，单行超过 8 MiB 会明确报告未校验。追加 I/O 失败会丢弃当前句柄以便
重开恢复，不把半写记录当成功。

### archival：分类与清理

`hub.process_archival(None)` 按粗分类归档待处理流水，`archive_to_category` 可显式指定分类；重复处理不会重复追加同分类记录。
归档是逐行追加与幂等重放的组合，不是跨文件事务；存在解析失败时 `full_cleanup()` 不会删除相关过期文件。归档文件是历史，不应随意编辑。

### 找回被淘汰或归档的原始历史

`MemoryHub::search_raw_history(query, limit)`（底层自由函数 `agfm_core::search_raw_history(workspace, query, limit)`；CLI
`history-search QUERY --limit N`）只读检索 staging 与 archival 的原始正文，
用于旧轮次已离开上下文但原文仍在日志里的回找。它在本次已扫描流水语料上计算 BM25 词面分，返回 `match_count`、截断到 `limit`
的 `items` 以及已检查前缀里的 `corrupt` 坏行；搜索不会收敛成知识，也不会自动把记录塞回模型，宿主须按自己的预算显式选择哪些原文重注。
`scanned_records` 包含重复副本，`searched_records` 是去重后的数量；非空 `dedup_id` 跨层／重复行只留一条并优先引用 archival 副本，
空 ID 不合并。每条引用的 `file` 相对 workspace、`line` 从 1 开始，另有原始来源文件与序号的 `original_source_file` /
`original_entry_index`，可直接回查 JSONL。空查询或零 `limit` 报错；已检查的坏行逐条报告但其它命中仍返回，文件读取错误则整次失败。

扫描有默认硬预算：`max_scan_bytes=32 MiB` 与 `max_records=50000` 条**非空历史行**（有效、重复、损坏与归档 marker 都计数，因此
`corrupt` 列表也受边界约束）。`limit` 只限制输出，不限制扫描。Rust 可用
`search_raw_history_with_options(workspace, query, &RawHistorySearchOptions::new(limit).with_max_scan_bytes(n).with_max_records(n))`
或同名 `MemoryHub` 方法覆盖；CLI 是 `--max-scan-bytes N` / `--max-records N`，零值报错。报告含 `bytes_read`、`examined_lines`、
`scan_complete` 与可选的 `incomplete_reason`（`byte_budget` / `record_budget`）。任一预算耗尽时只搜索已读前缀，命中与计数都是
局部值；CLI 仍返回带前缀命中的报告但退出码为 **2**，不能把不完整的零命中当成归档中不存在。为预算截开的半行不解析、不算损坏行；
因预算没检查到的坏行也不会出现在报告里。默认扫描不再随归档大小无限读取／保留全部正文，但仍是逐次 BM25，不是持久索引。
它不修补日志、不写盘、不调用模型、不改知识。自由函数与 CLI 搜索在 `MemoryHub::open` 之前直接读盘，因此不拿写锁、也不触发
打开 hub 时可能的尾部恢复；旧日志末尾若是半行，只报告为损坏而不写入换行。并发写入时末尾可能是瞬时半行，需要在独占边界内
查看时由已打开的 hub 调用方法。该 API 只在全权 `MemoryHub`、自由函数与宿主 CLI 提供，能力令牌即使有 Read 也被拒绝；
线协议 v10 没有增加该命令。检索是词面 BM25，不能代替 embedding／rerank 的同义召回。

0.11.1 新增 `Config::sync_jsonl_writes`，默认 `true`：每次 staging / archival / 审计 / 行为迁移 JSONL 追加都会在
flush 后执行 `sync_data`，再返回成功；小时文件格式与轮转规则不变。可用 `.with_sync_jsonl_writes(false)` 或 CLI
`--no-sync-jsonl-writes` 显式关闭。关闭后仍逐条 flush 到 OS，不等于每条已到物理介质；真实断电风险与目录项 / 硬件
边界见 [持久化与失败语义](OPERATIONS.md#4-持久化与失败语义)。

### context：有界短期窗口

`add_to_context(text, source)` 追加条目；超过 `context_max_tokens` 时淘汰最旧部分，单条过大则截断。当前 token 数是近似估算，不是模型
tokenizer。每次变更原子写入 `context_state.json`。`clear_context(None)` 默认先创建 `before_context_clear` 快照再清空，可显式关闭。
上下文是宿主的提示窗口，不是知识库；不要把长期事实只放在这里。

0.11.1 还给 CLI 的全局参数增加了 `--context-max-tokens` / `--context-eviction-ratio`（环境变量 `AGFM_CONTEXT_MAX_TOKENS` /
`AGFM_CONTEXT_EVICTION_RATIO`）：只覆盖本次打开窗口的两个 `Config` 值，不持久化成 workspace 默认，缺省保持 128000 / 0.5。
真实模型宿主必须自行把窗口限制到服务预算内并留出系统提示 / 输出余量；Core 的 token 是正文估算，不是 Qwen 的真实 tokenizer。
无条件把这两个值改小不是扩容或长期存储方案；完整历史仍依赖 `stage_*`、归档或快照。

<a id="snapshots"></a>
### snapshots：精确回到一个小状态

`create_snapshot(name, state, include_context, metadata)` 中 `state` 是调用方 JSON 对象，不是内核自动抓取的全库状态。快照按名称时间命名，
同秒同名自动序号，不覆盖。`restore_snapshot` 返回保存的 state，并在快照包含 context 时精确替换当前窗口。`delete_snapshot` 只接受精确 ID。
需要恢复整个知识 / Episode / 图 / 工作流等业务记忆时，用第 12 节的 **checkpoint**，不要混用。

## 4. 可运行示例与扩展

仓库示例都放在 `examples/`：`demo` 遍历主要 API；`memory_quality` 是 0.11.0 的固定质量基准；`retrieval_bench` 是检索延迟冒烟，不是性能保证。
直接看源码比文档伪代码可靠：`cargo run --example demo`。下游项目从 crate 根重导出的类型接入，不要复制 `src/` 的内部模块。

<a id="5-知识"></a>
## 5. 知识

### 写入与信任

每条知识是一张 JSON 文档（`knowledge/<stem>_<hash>.json`），包含正文、分类、命名空间、来源、验证、证据、修订和生命周期等字段。
`RememberRequest::new(text, category)` 默认 `provenance=model`、`verified=false`、`source=unknown`。模型写入的是“模型自述”，不是已验证事实。
确认用 `confirm_knowledge(doc_id)`，或宿主确实知道来源时在请求中显式设 `provenance` / `verified`。检索最终分数乘 trust 权重：
已确认最高，其次用户、可追溯导入、未确认模型自述；它影响排序而不偷偷删除未确认知识。

`RememberRequest` 支持 `doc_id`、`namespace`、来源、置信度、标签、概念引用、证据、外部向量、重要度、`pinned`、TTL 与锚点。
`list_knowledge(category)` / `get_knowledge(doc_id)` 可查看（含归档条目），`knowledge_stats()` 汇总。

### 改写与元数据修改

默认冲突阈值 0.6：同命名空间、同分类的正文按规范化文本与 token Jaccard 判断。完全同文返回 `unchanged`；文本不同且已有 `doc_id`
返回 `needs_confirmation(existing_doc_id)`；相似新文本返回 `needs_confirmation(similar_text)`。确认 `confirm(true)` 才覆盖并保留旧正文于
`changes`。显式给新 `doc_id` 的相似知识是独立条目，不会自动覆盖旧条目。冲突结果可能带结构化差异提示（数字、URL、开关、命名属性），
只是提示，不是语义等价证明。被拦下的写入不改盘；`unchanged` 不会应用本次来源 / 标签等修改。

只改元数据用 `update_knowledge_metadata(doc_id, KnowledgeUpdate::new()...)`：分类、来源、provenance、verified、confidence、tags、concepts、
evidence、vector、重要度、`pinned`、状态、TTL 等。未设置字段保持；空的 `clear_*` 或空集合表示显式清除。实际变化才增加 `revision` 并写
`changes`。正文变更仍走 `remember`，不要用元数据入口伪装改写。`remove_knowledge(doc_id)` 是单条硬删除；需要连带擦除引用 / 副本时用
0.11.0 的 `erase_knowledge`。

### 生命周期字段

`importance`（1–5，默认 3）、`pinned`、`status`（`active` / `archived`）、`reinforcement_count`、`last_reinforced_at`、`ttl` 主要服务生命周期
与解释，不改变检索基础排名。生命周期归档保留全文与向量；默认检索跳过，`include_archived(true)` 可查。归档条目仍参与同文 / 相似冲突闸门。
详见第 6 节。

## 6. 生命周期：软归档与强化

没有后台线程；宿主把逻辑时钟 `now: i64` 传给 API。`LifecyclePolicy::new(stale_after)` 指定每多少单位衰减一级，默认
`archive_at_or_below=1`、`archive_expired=true`。`sweep_lifecycle(now, &policy, false)` 只预览，`true` 才逐条原子写入归档；
CLI 为 `lifecycle NOW --stale-after N [--apply]`，默认只预览。

- **衰减**：从 `last_reinforced_at` 起算步数，普通重要度逐级下降但最低到 1；只有达到归档阈值才因衰减归档。有效重要度不回写普通字段。
- **TTL**：`ttl > 0`，从锚点起 `now >= anchor + ttl` 到期；没有锚点时不衰减、TTL 不生效。可由宿主按 important 设置不同 TTL。
- `pinned` 跳过自动生命周期归档；手动 `archive` 或删除仍可执行。已归档条目不会重复归档。
- `reinforce_knowledge(doc_id, now)`：重要度 +1（封顶 5）、次数 +1、刷新锚点并续 TTL、若已归档则复活为 Active，追加修订。
  `now` 不能早于原锚点，否则 `InvalidInput`。受限会话强化按文档所在命名空间要求 `write`。
- `KnowledgeUpdate` 的 `.importance` / `.pinned` / `.ttl` / `.clear_ttl` / `.archive` / `.activate` 可显式调整。
- 生命周期是逻辑回收，不自动删除、不读真实时间、不提供到期即消失。需要真正删除用 `remove_knowledge` 或 0.11.0 的 `erase_knowledge`。

<a id="7-检索"></a>
## 7. 检索、passage 与证据回忆

### 7.1 整篇知识检索

`SearchOptions` 的 `mode`：`bm25`、`vector`、`hybrid`（默认）。`hybrid` 把 BM25 排名与向量排名用 RRF 融合，BM25 权重 1、向量默认 0.5。
本地向量是固定维度的词袋哈希，不是语义 embedding；可给文档和查询传同维外部向量，按余弦比较。同一知识库只允许一种外部向量维度；
错误不会泄露隐藏对象的 ID 或维度。本地哈希向量只对共享 token 的文档给分。

分词对文本做 NFKC / 小写；拉丁字母数字按词，CJK 产出单字与相邻双字。索引正文、tags、category。`top_k` 默认取 `rag_top_k`，0 非法。
`required_tags` 是 trim 后大小写敏感 AND 过滤；`namespace`、`category`、`include_archived` 同样先过滤候选。`SearchHit` 提供分数分解、trust、
状态、摘要与全文，最终分乘 trust 权重。查询上下文有独立进程内缓存，写删失效；不是持久索引，也不改变结果语义。

<a id="15-预算证据回忆090"></a>
### 7.2 passage：固定字符窗口

`search_passages(query, &options, passage_chars, overlap_chars)`（默认常用 400 / 80）把正文切成 Unicode 字符窗口，相邻重叠、每个窗口
按 BM25 评分；只支持 `mode=Bm25` 且无 `query_vector`。`PassageHit` 给 `passage`、`byte_start / byte_end` 与分数；`top_k` 限窗口数，同一文档
可返回多个窗口。窗口是词面切片，不是语义分块，向量 / hybrid 不适用于该入口。

`build_passage_index`（CLI `knowledge build-passage-index`）可显式预构建持久派生词频缓存；之后符合条件的新增 / 改写自动 refresh，
删除清理。缓存带正文 / 参数 / 自身校验；无效或缺失会回退用当前正文在内存重建，不改变答案。它是宿主增长性操作，不接受令牌。

### 7.3 recall_evidence：预算内的跨层证据包

`hub.recall_evidence(query, &EvidenceOptions::new(token_budget))`（`token_budget > 0`）是只读组合层。它从四路取候选：
Knowledge 整条、BM25 passage、Active Episode、图关联知识；每路默认最多 `candidate_limit=32`。可按 `namespace`、`required_tags`、
`include_archived` 过滤，可关闭后三路。`now` + `recency_half_life` 才启用新鲜度；`as_of` 是 0.11.0 字段，只作用于知识及其派生候选。

**0.11.1 新增：** `EvidenceOptions::min_trust(0.0..=1.0)` 设置候选的最低 trust 权重（含端点）。默认 `0.0` 保持原行为；
例如 `min_trust(1.0)` 只保留已确认知识及其 passage / 图关联，排除未确认的 user / authored / model 说法与中性 trust 的 Episode。
过滤发生在评分、`top_k` 与 token 预算选择之前，低信任候选不会占名额；若要回答“只依据已确认事实”，应由宿主显式选择该下限。
目前只有 Rust 库与 CLI `evidence --min-trust N` 提供该选项，线协议 v10 尚未扩展。

每路相关度先除以本路最高原始分，再按权重
`EvidenceWeights { relevance=.65, importance=.15, trust=.10, confidence=.05, recency=.05 }` 得总分（权重可改，非负、和 > 0，最终归一化）。
Episode 的 trust / confidence 中性为 0.5；知识缺省 confidence 也中性。`EvidenceItem` 返回原始 / 归一化信号、总分、稳定引用、理由与图路径，
让宿主检查“为什么选了它”。

候选按总分、来源优先级（Knowledge → Graph → Episode → Passage）、ID 与偏移排序，单趟装入 `top_k=12` 与预算。同一文档只取一个粒度，
同一 Episode 一次；超预算的大项可让位给较小 passage。`used_tokens` 默认使用偏保守的启发式估算（CJK 约 1.4 字符/token，
ASCII 字母串约 3 字符/token，数字、标点和符号分别计入），不会像旧公式那样把 JSON、路径与长数字按每 4 个 ASCII 字符一个 token
计算。它仍不是模型真实 tokenizer，也不保证严格上界；估算值明显高于旧版，同样预算可能装入更少证据。`used_tokens` 不含引用 /
标签 / JSON 包装、系统提示和输出，结果是确定性贪心，不是背包最优、不会调用模型或写盘；不生成摘要、不改知识、不按历史命中强化。

Rust 宿主有真实计数器时，可调用 `MemoryHub::recall_evidence_with_token_counter(query, options, counter)`，受限会话使用同名的
`MemorySession` 方法。候选先按分数、来源、稳定引用排序；被已选中的同组重复或 `top_k` 已满排除的项不会调用计数器，只有仍需
判断是否装入预算的候选才把最终正文交给 `counter(&str) -> Result<usize>`。超预算被跳过的项已经调用过（否则无法知道它放不放得下），
所以调用数可能大于最终条数。选中的 `token_estimate` 与 `used_tokens` 都使用同一结果；非空正文返回 0 按 1 处理，被计数候选返回
错误会终止整次回忆而不降级成估算或返回半包。计数器只覆盖正文，
宿主仍须为模板、引用、分隔符和输出留出余量；逐条计数之和也不保证等于拼接后整段提示的精确 BPE token 数。该接口只在 Rust API
提供，CLI `evidence --token-budget` 与线协议 v10 仍使用默认估算；本地 Basalt 实测见
[真实模型闭环观测](../benchmarks/README.md#本地-token-预算与同义召回反例2026-12-31)。

需要把证据交给模型时，Rust 宿主可调用 `MemoryHub::render_evidence_for_model(&pack)`（受限会话有同名方法），CLI 使用
`evidence QUERY ... --prompt`。它保留原 `EvidencePack` 的 ID 供审计，但展示文本把图路径解析为概念主名称、关系实际存储方向、
类型、权重和备注，逐一放在每条证据下方。正向／反向遍历只决定路径，显示箭头始终按关系的真实方向；缺少当前关系时退化为名称或
ID 的箭头。名称、类型和备注按 JSON 字符串转义，避免嵌入换行伪造新的证据标题。该渲染不写盘、不调用模型，会话失效仍拒绝。
受限会话即使收到手工构造／反序列化的证据包，也只解析令牌可读命名空间的概念和关系；隐藏空间的名称、关系类型、权重与备注不会出现在输出。
渲染不替代宿主的安全提示：证据文字和关系备注依然只能当数据。`used_tokens` 只计正文，模型可读渲染新增的标题、图解释以及外层
系统提示和输出都需另留预算；线协议 v10 的 JSON 没有增加这些展示字段。

需要同义扩展时，Rust 宿主可把自生成的额外查询传给
`MemoryHub::recall_evidence_with_query_variants(query, &variants, &options)`，受限会话同名；CLI 用重复的
`--query-variant QUERY`。每个不同查询独立按原 `top_k` 收集（同一过滤、模式、命名空间与信任下限），Core 将文档 / Episode
跨查询去重，保留最高 `score.total`，同分优先原始查询与稳定来源顺序，然后只按原始预算装入一次。空变体报错、重复变体和与主查询
相同的变体被忽略，原始查询始终保留。融合包的 `candidates_considered` 是各查询入选项的总出现次数，`omitted_duplicates` 是
跨查询重复次数，其余省略计数来自最后一次预算／条数选择；保证使用量不超预算。它是确定性融合，不生成查询也不调用模型。
注意每个变体本身仍受原 `top_k` 限制，因此融合不会枚举所有可能候选；默认融合入口使用估算。Rust 宿主需要真实计数时用
`MemoryHub::recall_evidence_with_query_variants_and_token_counter(query, &variants, &options, counter)`，受限会话同名。
每个不同查询仍独立取原 `top_k`，收集阶段只用本地占位计数，不调用宿主计数器；跨查询去重、比较最高分并排序后，只有未被最终
`top_k` 排除且仍需做预算判定的候选才调用 `counter`。超预算候选仍须计数；最终被跳过的重复项、排名在 `top_k` 之后的项不计数。
入选候选的 `token_estimate`、`used_tokens` 与最终预算判定来自该计数器，同一正文对应多个不同最终候选组时只计数一次。非空正文
返回 0 按 1 处理，任一被计数项返回错误立即终止整次融合而不退回估算或返回半包。调用数减少不改变 `candidates_considered`、
`omitted_duplicates`、`omitted_by_limit`、`omitted_by_budget`，它们仍按候选位置而不是回调次数统计。
它只计正文，模板、引用、图解释、系统提示与输出仍须另留；CLI `--query-variant` 与线协议 v10 没有回调，继续用保守估算。

`EvidencePack` 回显预算、用量、权重与 `omitted_by_budget / omitted_by_limit / omitted_duplicates`；它们与入选条数相加等于候选数。
CLI `agfm evidence QUERY --token-budget N ...`，协议 `recall_evidence`（v8 起；v10 增加 `as_of`）；多查询精确计数回调目前只在 Rust API。

## 8. Episode：事件、更正与显式巩固

Episode 保存“发生过什么”，与知识结论分开。`EpisodeRequest::new(occurred_at, summary)` 可带 `episode_id`、`namespace`、`kind`（默认
`event`）、参与者与角色（Actor / Patient / Target / Beneficiary / Witness）、`caused_by` 直接前置事件、地点、重要度、标签、来源和 details。
`occurred_at` 是宿主逻辑时钟；`recorded_at` 是实际保存时间。ID 只追加，已存在返回 `InvalidInput`，不覆盖原文；`caused_by` 必须是同命名空间
已存在事件且不能自指。

`search_episodes(query, &options)`：空查询按发生时间浏览，非空做摘要 / kind / 参与者 / 地点 / 标签的词面 BM25。可按 namespace、
participants（全部）、roles、location、kind、发生时间闭区间、最低重要度、required_tags 过滤。默认只返回 Active；`include_withdrawn(true)`
才纳入历史。`get_episode` / `list_episodes` 一直可取历史。

- `retract_episode(id, reason, at)` 只标记 `retracted`，保留原文并记原因 / 时间 / revision。
- `correct_episode(id, replacement, reason, at)` 保存新的替代事件，旧事件标记 `superseded` 并指向新 ID；新事件 `supersedes=旧ID`。
  可以不覆盖原文地连续更正。相同参数重试是幂等设计，中断后可以安全再调用；旧事件非 Active 或复用旧 ID 会被拒绝。
- `consolidate_episodes(&ConsolidationPolicy::new(category))` 只处理 Active 且达到阈值的 Episode，把 `summary` **原样**写为知识，
  附 `kind=episode` 证据，namespace 与来源事件相同，默认 provenance=model、verified=false；不调用 LLM、不自动确认冲突。
  完全同文可关联已有知识并补证据；相似但不同只报告 `needs_confirmation`。`already_linked` 防止重复巩固；`max_items` 只限本轮未关联尝试数。
- `remember_from_episode(id, RememberRequest)` 是手工单条版本，要求同命名空间且来源 Active，再走普通 remember 闸门并补证据。
- Episode 没有知识式 TTL / archived 生命周期清扫；重要度只服务排序和巩固阈值。撤回到源头不会自动修改带旧证据的知识：用下一节的审计和隔离处理。

## 9. 概念图与有界联想

`graph` 是宿主显式维护的概念与关系，不是自动知识抽取器。`ConceptRequest::new(concept_id, name)` 可带 namespace、aliases、description；
ID 全 workspace 唯一，同 ID 不能跨命名空间移动；`upsert_concept` 是完整替换。`RelationRequest::new(from, to, kind).weight(...).note(...)`
创建有向加权关系；weight 在 `(0,1]`，端点必须存在且同命名空间，无自环。`relate` 对同一 from/kind/to 更新 weight/note；`unrelate` 删除。
删除概念会级联删除相关关系，但知识里的 `concepts` 字符串引用保留为不可达，需宿主自行清理。

知识通过 `RememberRequest::concept(s)` 或 `KnowledgeUpdate::concepts` 引用概念；引用不校验当下存在，联想时只匹配合法且同 namespace 的概念。
`hub.associate(query, &AssociationOptions)` 从显式 `seeds` 或文本匹配概念出发，最多 8 跳做加权遍历（默认 2 跳、hop_decay=.5、
min_score=.05，可按关系类型过滤），每个结果带分数、`hops` 与最佳 `path`。最终知识分是它引用的已到达同命名空间概念中的最高分，
可用 `top_k`（默认 10）限知识、`include_archived` 决定是否含归档知识。文本匹配是词面规则，不是语义相似或图数据库查询。

## 10. 决策审查与行为三态

`DecisionRequest::new(text, RiskLevel::High|Medium|Low)` 可提供 thesis / antithesis、`irreversible` 与恢复路径。结构规则：

1. 声明不可逆即拒绝，即使风险标为低；
2. 低风险，或中风险且 `review_high_risk_only=true`（默认），自动批准，不把模型长理由当证据；
3. 需要审查但缺正 / 反理由、未声明可逆性、或声明可逆却没恢复路径，返回需补信息；
4. 可逆且给出恢复路径才批准。理由长度和加权分只做建议审计，不参与闸门。

每次审查原子写入 `workflow/reviews`。这只是流程约束：风险、不可逆性、恢复路径都是调用方声明，真正危险操作仍要权限、备份或人工授权。

`register_behavior(id, pattern, description, status)` 与 `get/list_behavior` 维护 `in_progress / done / retired`；`activate / complete / retire`
改变状态并追加 `workflow/transitions.log`，重复同状态幂等，未知 ID 的转换返回 `Ok(false)`。中断的迁移日志由下次打开补齐 / 清理。

## 11. 命名空间、令牌与受限会话<a id="11-保护域"></a>

`default` 始终存在，`create_namespace(name)` 只增不删（`clear_all` 不清）。名字最多 64 字节，小写字母 / 数字开头，仅小写字母、数字、`_`、`-`、`.`。
知识、Episode、概念和关系都属于命名空间；同文 / 相似冲突按同 namespace 隔离，但 `doc_id`、概念 ID、外部向量空间在全 workspace 仍唯一。
`SearchOptions::namespace` / `EpisodeSearchOptions::namespace` / `AssociationOptions::namespace` 可缩小范围。

| 权利 | 允许 | 备注 |
|---|---|---|
| `read` | 检索、get、list | `write` / `confirm` 蕴含 read |
| `write` | remember、更新、强化、记录 / 更正 Episode、图写入与删除 | 不含确认已可信字段 |
| `confirm` | confirm、写入 verified / user-confirmed 等确认字段 | 不随 write 默认下发 |

`hub.grant_capability(GrantRequest::new(label).right(...).namespace(...))` 返回明文 `cap_...`，只显示这一次；磁盘只存 secret 摘要，`list_capabilities`
无明文。可设 RFC 3339 `expires_at` 并 `revoke_capability(token_id)`。`hub.session(&token)` 得 `MemorySession<'_>`，每次业务操作重新检查
当前令牌记录和权利，过期 / 撤销立即生效。`session.search` 返回 `SearchOutcome { hits, hidden }`：hits 仅可读范围，hidden 是未授权范围本应命中的计数；
不返回隐藏正文 / 归属。越权 `get` / 写返回 `PermissionDenied` 并记拒绝审计，错误正文不泄露隐藏命名空间。`session.write_batch` 写盘前逐项预检权限。
列表优先使用可失败的 `try_list / try_list_episodes / try_list_concepts / try_list_relations`：过期或撤销返回 `PermissionDenied`。
旧的无 `try_` 同名列表保留兼容签名，失效时返回空表，无法与真实空表区分，不应用于鉴权结论。

保护域仅覆盖知识、Episode、图；staging / context / snapshot / decision / behavior 仍宿主私有。令牌是能力句柄，不是用户认证，也不阻止持有
全权 `MemoryHub` 的宿主。`access/audit.log` 记录命名空间创建、令牌签发 / 撤销与拒绝，不记 secret 或正文。`MemoryHub::access_audit`
返回全部事件并随日志增长；只需最近事件且不想整份载入时用流式 `access_audit_tail(limit)`，CLI `capability audit --limit N` 使用后者。

## 12. 检查点、分支与有限事务

### 12.1 全量检查点

`create_memory_checkpoint(name, message)` 保存**全部业务层**：staging、archival、snapshots、knowledge、episodes、graph、workflow 与 context_state。
不包含 `checkpoints/` 自己、`access/`、meta、锁、事务目录；是带 manifest、大小与 SHA-256 的不可变明文完整副本，不做增量或压缩。
`list_memory_checkpoints` / `get_memory_checkpoint` / `list_memory_branches` 查看；`delete_memory_checkpoint` 拒绝删除分支头或其它检查点的父节点。
默认分支 `main`，`MemoryRestoreOptions::new().branch("what-if").save_current(false)` 可基于目标创建新分支。普通恢复默认先保存当前状态，
再恢复并重建所有 Store。没有合并、rebase、cherry-pick 或按层选择恢复；权限和令牌不会随检查点回滚。

检查点恢复使用 `.agfm-restore-tx`，先逐文件校验副本再换入 live，并保留可回滚备份。恢复 / 清空 / 批事务若连回滚都失败，句柄 poisoned；
应丢弃旧句柄和旧会话后重新打开完成恢复。`doctor` 报告未完成事务但不会自动清理。

### 12.2 写侧配额、批量与 poisoned

`QuotaPolicy::new().with_max_knowledge_docs_per_namespace(...).with_max_episodes_per_namespace(...).with_max_record_bytes(...)
.with_max_total_record_bytes(...).with_max_batch_operations(...)` 是可选写账本；默认不限制，`Some(0)` 非法，超限映射 `QuotaExceeded`。
计数含归档 / 撤回的历史记录；单条与合计字节是规范持久化 JSON 大小，不含检查点、索引、日志等，所以不是整个目录的磁盘上限。
`quota_policy()` / `quota_usage()` 可查；`set_quota_policy` 运行时替换当前句柄，默认不持久化；`Config::with_quota_policy_persistence(true)`
时写 `quota_policy.json` 并在重开时优先加载。更新 `Config.workspace_admission_bytes` 或 CLI 环境变量是另一层入口闸门，见运行与数据。

`hub.write_batch(vec![BatchWrite::...])` 支持 `Remember`、`RecordEpisode`、`RemoveKnowledge`、`RemoveEpisode`、`UpsertConcept`、`Relate`、
`RemoveConcept`、`Unrelate`，结果 `BatchReport.outcomes` 与输入同序。批内按顺序生效，后项可见前项；业务状态 `needs_confirmation` /
`unchanged` 是成功结果，不自动确认。任一条错误尝试恢复三个目录到批前，成功回滚后只看到批前状态；回滚失败则 poisoned。
事务只覆盖这三个目录，成本是备份其当前内容；不是全 workspace WAL，包含上下文、归档、审计等或跨进程并发不在保证内。

## 13. 可运行示例与进一步阅读

- `cargo run --example demo`：常用层与 API 的最小完整流程。
- `cargo run --example memory_quality --locked -- --json`：0.11.0 的固定长期记忆回归基准，详见[质量基准](release-notes-agfm-core-v0.11.0.md#3-可重复的记忆质量基准)。
- `cargo run --release --example retrieval_bench --locked`：临时合成语料上的冷查询延迟冒烟，不是 SLA。
- `cargo doc --workspace --no-deps --open`：每个公开类型的字段、默认值、返回状态与错误；本手册不复制整份 rustdoc。

<a id="16-派生记忆证据审计与显式隔离0100"></a>
## 14. 从 Episode 到知识：派生证据审计（0.10.0）

`audit_derived_memory()` 只读扫描所有知识（含归档）里 `Evidence { kind: "episode" }`，检查来源 Episode 是否 Active；把
撤回、已被更正、缺失分别报告为 `Retracted / Superseded（带 superseded_by）/ Missing`。它不是事实核查器，也不检查其它 evidence kind。
`quarantine_invalid_derived_memory()` 只把仍 Active 的受影响知识软归档，保留原正文、证据、verified / confidence；幂等可重试。也可用
`KnowledgeUpdate::archive` 手动处理。源头更正不会自动传播：用 `correct_episode` 留历史，审计后选择隔离、重建知识或
`remember_from_episode`。详见[0.10.0 发布说明](release-notes-agfm-core-v0.10.0.md)。

<a id="17-0110-未发布增量主张时间维护质量与擦除"></a>
<a id="15-0110-新增时间维护质量与擦除"></a>
## 15. 0.11.0 新增：时间、维护、质量与擦除

以下为 0.11.0 新增能力；0.10.0 不提供这些字段 / 方法：

- **主张级时间**：知识可选 `claim_key / valid_from / valid_until / supersedes`；同槽位单链、区间左闭右开、过期不复活旧版。
  `SearchOptions::as_of` / `EvidenceOptions::as_of` 过滤知识及派生候选，`MemoryHub::claim_timeline` 读完整版本链。规则和示例见[主张时间](release-notes-agfm-core-v0.11.0.md#1-主张级时间语义)。
- **显式确定性维护**：`MemoryHub::run_maintenance(&MaintenancePolicy)` / `MaintenanceReport`，固定顺序派生隔离 → Episode 巩固 →
  生命周期软归档；步骤可关、无全局事务、无后台线程 / LLM。见[维护说明](release-notes-agfm-core-v0.11.0.md#2-显式确定性维护)。
- **质量基准**：`run_memory_quality_suite(&empty_workspace)` / `MemoryQualityReport` 用固定语料检查注入、遗漏、过时复用、复发、
  噪声与投毒排序；是黑盒回归基准，不是语义裁判或生产 SLA。
- **定向硬擦除**：`MemoryHub::erase_knowledge(doc_id)` / `ErasureReport`。删活知识、证据引用与 `supersedes` 反向引用；命中副本时
  保护性清除快照 / 检查点 / 日志 / Episode / 图等，最后给 `residual_files` 与 `verified_clean`，不假装清掉 workspace 外数据。见[擦除边界](release-notes-agfm-core-v0.11.0.md#4-定向硬擦除与残留报告)。
  标识探测按 64 KiB 块流式读取，以 KMP 状态跨块匹配原始 UTF-8 或 JSON 转义后的 ID，不再把整份普通文件读入内存再转码；
  单次打开只保留固定读取缓冲与与 ID 等长的匹配状态。没有命中时仍要读完该文件的每个字节，命中可提前结束；总 I/O 仍随文件
  与扫描次数增长，不表示大文件免费或被跳过。检测是字面匹配（含 JSON 转义），不识别压缩、加密或其它编码后的秘密。
  `residual_files` 也包含**文件名或目录名命中目标 ID** 的未知路径；命中目录本身会列入，其内部文件仍继续扫描但只有自身名称或内容命中才另列。
  擦除不会删除这些未知导出。擦除后 `context_entries_cleared` 报告清空的上下文条目数（不是 token 数）；快照文件的内嵌 `snapshot_id` 必须与文件名一致，
  不一致文件会被拒绝用于恢复或擦除并由 `doctor` 报告，擦除不会转而删除 ID 指向的另一个有效快照。

Core 仍不能控制任意模型引擎。对 Basalt 0.12 的已验证宿主协作在 `scripts/erase-with-basalt.mjs`：调用方先暂停全部引擎流量并用
`--i-own-engine` 确认独占、引擎只有一个 loaded 模型；首次部署或状态丢失后，必须先确认引擎处于可放行的干净、空闲状态，再由宿主
显式运行 `node scripts/erase-with-basalt.mjs --init-guard --workspace DIR`（或 `--state-file FILE`）写入初始化完成标记。
脚本确认擦除前提后，**先在 workspace 外**原子写入待处理意图（默认
`<workspace>.agfm-host-erase.json`，可用 `--state-file` 指定），再执行 Core `erase`、Basalt `POST /v1/cache/clear`、
`POST /v1/unload`，并核对控制面报告 `loaded=false`；传 `--reload` 时再 `POST /v1/load` 并核对重新 loaded。每推进一个阶段才持久
更新意图；全部确认并清除模型状态后，把意图替换为不含目标 ID、模型名或引擎／CLI 路径细节的 `completed` 初始化标记
（只保留 workspace 初始化元数据）并允许放行。
**单独 clear 不够**：
Basalt 文档和实测都表明它只清 parked conversation cache，活动 slot 的 KV 与实时 checkpoints 保留；本机 clear 后继续对话仍
`reused=134` 且复述了合成口令，确认 unload 后重载的引擎对同一问题 `reused=0` 并答“不知道”。卸载后不自动恢复服务；不加
`--reload` 就保持 unloaded。Core 与引擎不是一个事务，失败须继续持闸和重试，不能把 `ErasureReport.verified_clean` 当引擎遗忘证明。
宿主流量闸必须在每个推理请求前运行 `node scripts/erase-with-basalt.mjs --guard --workspace DIR`（或显式 `--state-file FILE`）。
只有状态已显式初始化、无 pending 且文件可读时才退出 0；**未初始化、pending、状态丢失、不可读或损坏都退出 2，必须拒绝流量**。
`--status` 只查看并如实报告 `initialized / pending / guard`；`--resume --workspace DIR`（或 `--state-file FILE`）从最后确认阶段继续，
不会重复已持久确认的 Core／clear／unload，并能从 loaded 状态识别“操作已成功但响应丢了”的 unload 或 reload。默认状态文件删除不
会再被当作空闲放行，而是由 guard 失败关闭；待处理状态存在时 `--init-guard` 拒绝覆盖，确认引擎已清理且状态确实丢失后才可重新显式
初始化。`--guard` 只检查这个文件，不知道被绕过闸门的客户端。宿主必须把 guard 真正接到推理入口，并在失败时继续
持闸。进程崩溃后恢复有故障注入测试，未声称断电／文件系统丢失元数据的保证。
该适配器只针对被测 Basalt endpoint、模型与服务；`models[].created` 重载后不变，不是新引擎 ID，控制面确认也不等于对显存或硬件
做过取证清零。其它引擎、副本、备份、系统日志与 trace 仍由各自宿主治理。实测见[宿主引擎擦除](../benchmarks/README.md#宿主引擎缓存与-core-擦除协作2026-12-31)。

完整指南、兼容与升级步骤见[AGFM Core 0.11.0 发布说明](release-notes-agfm-core-v0.11.0.md)。
