# AGFM Core 使用手册

> 面向使用者。本文说明已发布 **0.10.0** 各层的能力与行为；命令与参数速查见 [CLI 参考](CLI.md)，
> 配置、数据目录、持久化与兼容性见 [运行与数据](OPERATIONS.md)。文档总索引见 [docs/README](README.md)。

## 版本范围

- **0.2.1（历史发布）**：crates.io 与 GitHub Release `agfm-core-v0.2.1`（磁盘 schema 2）。见第 1–9 节。
- **0.3.0–0.7.0（历史发布）**：生命周期、Episode、概念关系图、全量记忆检查点与时间线分支。各版 schema 分别为 3、4、5、6、6（只有 0.6.0 起是 schema 6）。见第 10–13 节；0.7.0 同时提供独立协议 crate `agfm-core-protocol` v1 的源码（`protocol_version = 1`，`publish = false`）。
- **0.8.0（历史发布）**：写侧资源配额、知识 / Episode / 概念关系图的原子批量写 / 删事务、poisoned 加固、固定窗口 passage 与持久索引、精确外部向量倒排与命名属性诊断；见第 14 节及检索 / 冲突章节。该版不包含下面的 0.8.1 安全 / 门禁修正。
- **0.8.1（历史发布，安全与一致性补丁）**：`MemorySession` 的确认字段必须持 `confirm`；已有会话每步重检过期 / 撤销；
  单条会话增长写、自动快照与归档增长纳入 poisoned / 高水位门禁；`correct_episode` 在首写前按两份最终记录预检配额。
  不改变磁盘 schema（仍为 6），线协议为 v6；核心 Cargo 版本为 **0.8.1**，随源码的协议 crate 为 0.8.1（`publish = false`）。
- **0.8.2（历史发布，协议与错误边界补丁）**：线协议提升为 **v7**（v1–v6 请求拒绝；无新字段 / 命令），正式纳入 0.8.1 的确认字段
  语义收紧；隐藏命名空间名、跨命名空间 ID 归属与向量维度错误脱敏；poisoned 早退、批事务自身备份准入与 staging 补偿失败隔离补强。
  核心 Cargo 版本为 **0.8.2**，随源码的协议 crate 为 0.8.2（`publish = false`），磁盘 schema 仍为 **6**。
- **0.9.0（历史发布，预算证据回忆）**：新增只读 `recall_evidence`，跨知识整条、固定窗口 passage、Active Episode 与图关联组织
  可解释证据包；核心与协议 crate 为 **0.9.0**（协议仍 `publish = false`），线协议为 **v8**，磁盘 schema 仍为 **6**。
- **0.10.0（当前发布，派生证据审计与显式隔离）**：新增只读 `audit_derived_memory` 与显式可重试的
  `quarantine_invalid_derived_memory`；沿既有 Episode 证据引用识别撤回、更正或缺失来源，不新增存储字段。
  核心与协议 crate 为 **0.10.0**（协议仍 `publish = false`），线协议为 **v9**，磁盘 schema 仍为 **6**。
- **0.11.0（当前本地开发，未发布）**：新增主张级有效区间 / 取代链 / `as_of` 时间点查询与完整主张时间线；
  显式确定性的派生隔离 + Episode 巩固 + 生命周期软归档维护；固定语料记忆质量基准；定向知识硬擦除及统一残留报告。
  本地源码 Cargo 版本为 **0.11.0**，磁盘 schema 升为 **7**（schema 6 自动升级），线协议为 **v10（28 个命令）**。
  **未推送 tag、未发布 crates.io、未创建 GitHub Release**；发布前收口与边界见 [0.11.0 开发说明](release-notes-agfm-core-v0.11.0.md)。

| 能力 | 状态 | 章节 |
|---|---|---|
| 临时流水、归档、快照、知识、检索、决策、行为、上下文、保护域 | 0.2.1 已发布 | 第 1–9 节 |
| 生命周期与回收 | 0.3.0 已发布 | 第 10 节 |
| 通用事件记忆 Episode 与显式巩固 | 0.4.0 已发布 | 第 11 节 |
| 概念关系图与有界多跳联想 | 0.5.0 已发布 | 第 12 节 |
| 全量记忆检查点与时间线分支 | 0.6.0 已发布 | 第 13 节 |
| 宿主 JSON 命令协议 | 0.7.0 发布 v1；0.8.0 v6；0.8.2 v7；0.9.0 协议 crate 0.9.0（`publish = false`）为 **v8**，23 个命令 | [协议参考](PROTOCOL.md) |
| 资源配额、批量写 / 删事务与 poisoned 隔离 | 0.8.0 已发布；0.8.1 补齐会话 / 门禁 / 配额边界；0.8.2 补齐协议与错误 / 补偿边界 | 第 14 节 |
| 预算证据回忆 | 0.9.0 已发布；跨层候选、五信号评分、引用 / 理由 / 图路径、确定性预算装入 | 第 15 节 |
| 派生证据审计与隔离 | 0.10.0 已发布；Retracted / Superseded / Missing 审计、只读预览、显式幂等软归档 | 第 16 节 |
| 主张时间、确定性维护、质量基准、定向硬擦除与残留报告 | 0.11.0 本地开发，未发布 | 第 17 节 |

**目录**：0.2.1–0.8.2 已发布 — [1 临时流水](#1-临时流水-staging) · [2 分类归档](#2-分类归档-archival) ·
[3 精确快照](#3-精确快照-snapshot) · [4 知识库与来源治理](#4-知识库与来源治理) · [5 本地检索](#5-本地检索) ·
[6 决策审查](#6-决策审查正反合--结构闸门) · [7 行为三态](#7-行为三态) · [8 上下文窗口](#8-上下文窗口) ·
[9 保护域](#9-保护域命名空间与能力令牌020)

已发布能力 — [10 生命周期与回收](#10-生命周期与回收030) ·
[11 通用事件记忆](#11-通用事件记忆-episode-与显式巩固040) ·
[12 概念关系图](#12-概念关系图与有界多跳联想050) ·
[13 检查点与分支](#13-全量记忆检查点与时间线分支060)

0.8.0 已发布、0.8.1 收紧门禁与确认字段、0.8.2 提升协议与错误边界 — [14 配额与批写](#14-资源配额批量写与-poisoned-隔离080)

0.9.0 已发布 — [15 预算证据回忆](#15-预算证据回忆090)

0.10.0 已发布 — [16 派生记忆证据审计与显式隔离](#16-派生记忆证据审计与显式隔离0100)

---

## 分层能力

| 层 | 磁盘位置 | 作用 |
|---|---|---|
| 临时流水 | `staging/staging_<YYYYMMDDTHH00>.jsonl` | 每一步过程原样追加；按小时滚动；崩溃最多坏最后一行 |
| 分类归档 | `archival/<category>.jsonl` | 幂等、可重放的事务整理结果；每批带 `START_MARKER` 审计 |
| 快照 | `snapshots/<id>.json` | 全量 JSON 状态 + 可选上下文；精确恢复 |
| 知识库 | `knowledge/<stem>_<hash>.json` | 一条一句的结构化知识；JSON 是唯一事实来源 |
| 事件记忆（0.4.0） | `episodes/<stem>_<hash>.json` | 一条事件：发生时间、命名空间、参与者角色、直接因果、来源；撤回 / 更正保留历史与审计 |
| 概念关系图（0.5.0） | `graph/graph.json` | 概念节点 + 有类型 / 权重关系；知识文档的 `concepts` 引用；多跳联想 |
| 决策 | `workflow/reviews/<decision_id>.json` | 正反理由、可逆性声明、结论与审计 |
| 行为三态 | `workflow/behaviors/<stem>_<hash>.json` | `in_progress / done / retired` + `transitions.log` |
| 上下文 | `context_state.json` | 有 token 上界的当前窗口 |
| 保护域（0.2.0） | `access/*.json`、`audit.log` | 命名空间 + 能力令牌 + 访问审计 |
| 生命周期（0.3.0） | `knowledge/*.json` 的 `importance / pinned / status / ttl …` 字段 | 逻辑时钟驱动的衰减与 TTL、不删除的软归档、强化复活 |

### 1. 临时流水 Staging

- 追加到按 `staging_roll_hours` 对齐的 JSONL 文件；`entry_index` 从 0 递增；`dedup_id = sha256(相对路径 + 换行 + 序号 + 换行)[:40]`；
- 相对路径使整个数据目录搬家后 `dedup_id` 不变；
- 每行写完 `flush`；读到坏行跳过，`doctor()` 报出路径与行号；
- JSONL 按字节切行，单行损坏（包括被截断的 UTF-8 中文字符）只影响该行；打开文件时若末尾没有换行（上次写了一半崩溃），先补 `\n` 再追加，避免两条记录粘成一行；
- 追加中途 I/O 失败会关闭并丢弃当前句柄，下次从文件字节行数恢复序号；`stage` 若随后写上下文失败，会截断回滚刚追加的流水行，避免调用方重试产生重复记录；
- 重启后从已有文件恢复序号；
- **与原型一致**：`MemoryHub::stage_*` 在写流水的同时把 `[ACTION] …` 这样的条目加入上下文窗口；
- `error` 默认 `verify_status=fail`、`risk_level=medium`，其余默认 `pending/low`；可用 `StageOptions` 覆盖；`metadata` 为任意 JSON。

### 2. 分类归档 Archival

- `CoarseType → ArchiveCategory` 路由：`action→action_logs`、`decision/reasoning→decisions_reasoning`、`error→errors_fixes`、`screenshot→ui_facts`、`state→behavior_tristate`、`unknown→action_logs`；`ui_maps`、`snapshots` 是保留分类，可用 `process_archival(Some(..))` 或 `archive_to_category` 显式写入；
- 幂等按“目标分类 + `dedup_id`”去重；同一记录可以被显式归档到多个分类，各自独立去重；
- 只有确实有待归档条目时才会写 `START_MARKER`（含 `batch_id / timestamp / source_files / category`）；真正防重复靠 `dedup_id`；
- 批次写入后更新内存已处理集合；I/O 失败会丢弃该分类缓存，下次从磁盘重读，避免内存与磁盘不一致；
- 崩溃后重新调用 `process_archival` 即补齐缺失条目，不会重复；无法解析的坏行计入 `failed`，且会阻断 `full_cleanup` 删除过期 staging 文件。

### 3. 精确快照 Snapshot

- `create_snapshot(name, state, include_context, metadata)`：`state` 必须是 JSON 对象；`state=None` 记录当前上下文统计；
- 快照 ID = `safe_stem(name) + "_" + 本地时间(YYYYMMDD_HHMMSS)`，同一秒同名自动 `_2`、`_3`… 不覆盖；
- `name` 只影响文件名（脱敏 + 哈希），原始名称保存在内容里；查找支持精确 ID → 名称（取最新）→ ID 前缀（取最新），“最新”按快照内嵌创建时间与同秒数值序号判断，不依赖文件 mtime；若损坏候选按 ID 时间/序号可能比当前最佳有效快照更新则返回错误，不会静默回退；较旧的损坏文件或仅共享名称前缀的其它快照不会阻断查询；
- `restore_snapshot` 返回保存的 `state`；若快照带上下文，则**精确替换**当前上下文窗口；保存的“空上下文”也会把当前窗口清空；
- `delete_snapshot` 只接受精确且安全的 `snapshot_id`，路径穿越字符串返回 `false`；
- 快照的 `context` 字段新版是结构化 [`ContextState`]，同时能读取 Python 原型写出的纯文本 `context`。

### 4. 知识库与来源治理

每条知识是一张 JSON 卡片。下例只示意常用字段，不是完整落盘结构：`namespace` 实际总会写出，默认值如 `pinned=false`、空可选字段等可能被省略。

```json
{
  "doc_id": "k_921036f3a1b2",
  "text": "项目默认端口是 8080",
  "category": "project_facts",
  "namespace": "default",
  "source": "dialogue",
  "provenance": "model",
  "verified": false,
  "confidence": 0.8,
  "tags": ["network"],
  "evidence": [{ "kind": "dialogue", "reference": "turn-42" }],
  "importance": 3,
  "status": "active",
  "revision": 1,
  "created_at": "2026-12-17T19:30:00.000+08:00",
  "updated_at": "2026-12-17T19:30:00.000+08:00"
}
```

**来源与确认**

- `RememberRequest::new(...)` 的默认值：`provenance = model`、`verified = false`、`source = unknown`；
- 模型 / Agent 自己写入 ≠ 事实。首次确认调用 `confirm_knowledge(doc_id)`：把未确认条目设为 `verified=true`、`provenance=user`、`source=user-confirmed`、`revision+1`，并记一条 `changes`；已经是 `verified=true + provenance=user` 时是幂等返回，不改 `revision / source / changes`；
- 宿主明确知道是用户 / 文档事实时，也可以在请求上 `.verified(true).provenance(Provenance::User)`，或使用 `Provenance::Authored` 表示可追溯的导入；
- 检索时最终分数会乘可解释的 **trust 权重**：已确认 `1.00`；未确认 `user 0.95`、`authored 0.85`、`model 0.70`。这只影响排序，不删结果；命中里带 `verified / provenance / trust_weight`，方便调用方自行过滤。

**元数据更新**

正文没变但元数据要改时，用独立入口 `hub.update_knowledge_metadata(doc_id, KnowledgeUpdate::new()...)`：

- 可更新 `category / source / provenance / verified / confidence / tags / evidence / vector`；未设置的字段保持原值；
- `clear_confidence()`、`tags(Vec::<String>::new())`、`evidence(vec![])`、`clear_vector()` 用于显式清空可选值；空 `[]` 对泛型 `tags` 缺少元素类型推断，复制示例时要用带元素类型的空 Vec；
- 没有实际变化时原样返回且不增加 `revision`；有变化时原子写回、`revision + 1`、追加一条
  `changes.reason = "metadata_updated"`，并重建分类 / 标签 / 向量索引；
- 校验全部在写盘前完成：空分类、越界置信度、空 / 非有限 / 错维外部向量、无此 `doc_id` 都返回错误且不改内存；
  把条目移入已有规范化同文条目的分类会被拒绝；移入后与目标分类已有条目相似度 ≥ 阈值（同命名空间内）同样拒绝，改分类不能绕过相似闸门；
- 正文、`doc_id`、`created_at` 不变；改正文仍走 `remember` 的冲突确认 / 覆盖路径。

**冲突与更新闸门**（默认 `conflict_threshold = 0.6`，按同命名空间 + 同分类 token 集合的 Jaccard 相似度）

| 情况 | 未 `confirm` | `confirm = true` |
|---|---|---|
| 显式 `doc_id` 已存在，文本不同 | `needs_confirmation`（`existing_doc_id`），不改盘 | 覆盖该条：`revision+1`，旧正文写入 `changes`，`previous_text` 保留 |
| 显式 `doc_id` 已存在，规范化后文本相同 | `unchanged` | 同左 |
| 新 `doc_id` / 无 `doc_id`，同分类存在相似度 ≥ 阈值且文本不完全相同的条目 | `needs_confirmation`（`similar_text`），不改盘 | 无显式新 `doc_id`：更新那条相似条目；**显式给了新的 `doc_id`：按调用方意图新建独立条目** |
| 同分类文本规范化后完全相同 | `unchanged` | 同左 |
| 不同分类文本相同 | 不冲突，正常新建 | 正常新建 |

规范化比较使用 NFKC + 小写 + 压缩空白；相似度只管“像到需要问一下”，被拦下的写入不会留任何痕迹。
冲突结果另有可选的 `structured_conflicts: Vec<StructuredConflict { kind, before, after }>`（空时 JSON 省略）：
`kind` 为 `number`（ASCII 数字 / 小数点 / 可选负号与尾随 `%`）、`url`（`http://` / `https://` / `www.` token）、
`switch`（显式 `key=value` / `key:value` 布尔赋值，统一成 `key=true` / `key=false`）或 `attribute`
（非布尔命名属性，如 `默认端口 = 8080` / `timeout:1500`，统一成小写 `key=value`；值保留内部的
`.` / `-` / `_` / `%` / `/`，去掉外围标点）。每类 before / after 排序去重，只在值集合不同时出现；它只是已有
`existing_doc_id` / `similar_text` 冲突的附加差异提示，不改变闸门 / 确认语义。它不把单位语义换算成标准单位，
但显式 `key=value` 的带单位字符串仍按文本比较（如 `timeout=1500ms → timeout=1500s` 会作为 `attribute` 差异提示）；
带引号 / 空格的多词值目前可能只取首个 token，提示可能不完整，不能当作语义等价或完整结构解析的证据。没有显式 key
赋值的普通布尔词不归 `switch` / `attribute`。布尔赋值只归 `switch`，不会重复出现在 `attribute`；纯数字左值（如 `12:30`）、
URL 里的冒号 / 斜杠和没有分隔符的普通数字不会当作属性。CLI human 输出会以“属性”列出这些差异。
`conflict_threshold = 0` 只关闭“相似但不相同”的拦截，同分类规范化完全相同仍然去重。
`Unchanged` 只按正文判断：它不会应用本次请求里的 `verified / provenance / source / tags / evidence` 等元数据修改。
`confirm = true` 的覆盖会按请求写回其它元数据，但已有 `evidence` 保留并与请求证据去重合并；
要清空证据请用 `update_knowledge_metadata(doc_id, KnowledgeUpdate::new().evidence(vec![]))`。
已有条目要升级确认状态可用 `confirm_knowledge`（只改验证状态与确认来源），或通过上面的
`update_knowledge_metadata` 显式更新任意受支持的元数据。
`confirm` 的语义是“批准覆盖冲突报告里返回的那条已有知识”，不是跳过所有校验：空文本、空分类、越界
`confidence`、空 / 非有限 `vector` 依然返回错误。`RememberResult` 的 `doc` 字段在四种状态下都会返回
对应文档（新建的、更新后的、或冲突 / 未变更时磁盘上已有的）。

**其它**

- `remove_knowledge(doc_id)` 删除知识并同步移除内存索引，不会留下“幽灵命中”；
- `list_knowledge(Some(category))`、`knowledge_stats()` 查看内容；
- 文件名用 `hashed_stem`（ASCII 脱敏 + 8 位哈希）**总是带哈希**，因此 `Foo` 与 `foo` 在大小写不敏感文件系统上也不会互相覆盖。

### 5. 本地检索

| 模式 | 行为 |
|---|---|
| `bm25` | 仅词面 BM25（`k1=1.5, b=0.75`） |
| `vector` | 仅余弦相似度（本地 128 维哈希向量，或外部向量） |
| `hybrid`（默认） | BM25 排名与向量排名做 **RRF**：`Σ weight / (10 + rank)`，BM25 权重 1.0，向量权重 `hybrid_vector_weight`（默认 0.5） |

- **分词**：先 NFKC 归一化并转小写；拉丁字母 / 数字按连续词（允许内部 `.`，如 `127.0.0.1`）切分；
  CJK 连续片段产出**单字 + 相邻双字 bigram**，兼顾单字查询和词组精度；标点切断片段；
- **索引内容**：正文 + `tags` + `category`；所以按标签或分类词检索也能命中；
- **标签过滤**：`SearchOptions::default().require_tag("network")` / `.require_tags(["network", "retry"])`
  只保留带有全部指定标签的文档（AND；trim 后大小写敏感精确匹配，空标签报 `InvalidInput`）；CLI 写作
  `recall ... --tag network --tag retry`，协议 `RecallParams.required_tags` 同义。过滤在评分前生效，三种模式一致。
- **BM25**：IDF 使用整个语料（分类过滤只限制候选，不改变 IDF）；文档长度 = 所有索引 token 数（含标签 / 分类）；
- **哈希向量**：128 维，token 的 CRC32 取模落到某一维，词频累加后 L2 归一化；本质是词袋哈希向量，**不是语义 embedding**。同一段文本在任何进程 / 平台都得到同一向量；
- **防碰撞误命中**：本地哈希向量通道只给“与查询至少共享一个 token”的文档打非零分；未传外部 `query_vector` 时，没有共同词的哈希检索为空。
  传入 `query_vector` 后，Vector / Hybrid 可按外部向量的正相似度命中，即使正文与查询没有共同 token；空或纯标点查询仍会在分词为空时提前返回空；
- **可信度加权**：各通道原始得分排名后，最终 `score` 再乘 trust 权重；命中返回 `score / bm25_score / vector_score / bm25_rank / vector_rank / trust_weight / verified / provenance / category / snippet / text`；
- **摘要片段**：`snippet` 是围绕最佳命中 token 的约 160 字符窗口（超长加 `…`），全文仍在 `text`；
- **长文档 passage 检索（Rust API）**：`hub.search_passages(query, &options, 400, 80)` 或
  `session.search_passages(...)` 把正文按 `passage_chars` 个 Unicode 字符切成固定窗口，相邻窗口重叠
  `overlap_chars` 个字符，每个窗口独立按 BM25 打分，返回 `PassageHit { doc_id, namespace, category, bm25_score,
  score, passage, byte_start, byte_end }`。`top_k` 限制窗口条数（同一文档可返回多个窗口），`passage` 可用
  `doc.text[byte_start..byte_end]` 与原文核对。它只支持 `mode = SearchMode::Bm25` 且不带 `query_vector`，
  沿用 category / namespace / required_tags / include_archived 过滤。窗口的词频与长度只取自正文 `text`，但 BM25 的 IDF / df
  复用全量知识索引的语料统计（包含 tags / category，且不随 category / namespace 等候选过滤重算）；其他文档的标签或分类
  也可能改变 passage 的 IDF / 排序，命中正文本身仍限于窗口文本。平均窗口长度按本次过滤后的文档计算。重复查询命中与整篇检索分开的
  `search_cache_entries` passage LRU（默认 32，0 关闭，知识写入 / 删除 / 清空失效）。结果 LRU 未命中时，同参数的
  不同查询会复用按 doc_id 懒构建的进程内窗口词频索引（按当前过滤文档构建、`passage_chars` / `overlap_chars` 变化
  会重建，同一变更失效；`search_cache_entries=0` 时也不保留），避免每查一次就重新切窗分词。检索本身**只读**，
  不创建或改写持久索引，也不会因缓存文件缺失 / 损坏而失败。
  - **可选持久化**：`MemoryHub::build_passage_index(passage_chars, overlap_chars) -> Result<PassageIndexReport>`
    显式把当前全部知识（含软归档）的窗口词频原子写到 `knowledge/.agfm-passage-index/<safe_doc_id>_<hash>.json`，
    最后原子写 `manifest.json { format, version, passage_chars, overlap_chars }` 激活自动维护，报告
    `{ passage_chars, overlap_chars, documents, built, reused }`，恒有 `built + reused == documents`。每篇文档只保留
    最近一次预构建的参数；再次调用会复用有效索引。后续进程首次 passage 查询按需加载；正文 SHA-256、参数、格式版本、
    索引 SHA-256 或窗口结构任一不符就忽略缓存、用当前正文在内存重建。损坏缓存不会改变答案，下一次显式构建会修复它。
  - **已激活后的自动维护**：活动清单存在且合法时，正常准入的知识新增或正文改写会在知识文件写成功之后，按清单参数
    重新分词并原子刷新该篇索引；删除继续清理对应文件，仅改标签 / 分类 / 确认状态等不改正文的更新保留原索引。
    显式 `build_passage_index(8, 3)` 会重写全部单篇索引并把活动参数切到新值，之后新增文档跟新参数。缓存写入是
    best-effort 派生维护，失败不回滚已成功的知识写入；清单或缓存损坏只关闭 / 回退自动复用，显式重建可修复。
    批量写事务回滚会随整个 `knowledge/` 目录恢复自动维护产生的索引，不留下未提交文档的缓存。
  - 该预构建是增长性宿主操作，受 poisoned 与 `workspace_admission_bytes` 高水位约束，不接受能力令牌；普通
    passage 查询不写盘。缓存文件是派生数据，不计入 `QuotaPolicy` 的持久化记录字节，但计入 `workspace_usage` 的
    `knowledge` 区域；知识删除会清理对应索引，清空知识删除缓存目录。它不是语义分块，也不是向量 chunk index。
  受限 session 只返回令牌可读
  命名空间，且不提供 hidden 计数。CLI 可用 `agfm recall <query> --passages --mode bm25 [--passage-chars N]
  [--passage-overlap N]`，也可用独立的 `agfm passage <query> [--top-k N] [--category C] [--namespace NS]
  [--tag TAG]... [--include-archived] [--passage-chars N] [--passage-overlap N]`；两者默认 400 / 80，
  `--json` 输出顶层 `PassageHit` 数组，`--top-k` 限窗口数。独立命令固定走 BM25，带 `--token` 时经受限 session
  只返回可读窗口（不报告 hidden）；协议 v7 `recall`
  用可选 `passages=true / passage_chars / passage_overlap` 返回同一 `PassageHit`（`hits=[]`，仅 BM25），C ABI 经通用
  `execute_json` 透传。默认 `search` 的整篇评分 / snippet 不变。
  CLI 显式预构建为宿主命令 `agfm knowledge build-passage-index [--passage-chars 400] [--passage-overlap 80]`
  （`--json` 输出上述报告；带能力令牌会被拒绝）。
- **外部 embedding**：`RememberRequest::vector(vec![...])` 存的向量只与 `SearchOptions::query_vector(...)` 的查询在向量通道比较；没有 `query_vector` 时这些文档不参与向量通道。一个知识库只接受一种外部向量维度：写入维度不一致的第二个向量会返回 `InvalidInput`；查询向量也必须是同维度的非空有限数字列表（不比较部分维度）。同一空间内仍请使用同一模型；
  外部向量评分按维度倒排只累加共享的非零维度并复用预计算范数，精确等价于原余弦（f64 分数不变），零贡献文档不进入候选；Hybrid 仍并上 BM25 候选，因此没有外部向量的词面命中不会丢。稠密向量仍是随非零维度 / 文档数增长的精确计算，不是 ANN。
- 结果只保留分数 > 0 的文档，按 `score` 降序（同分按 `doc_id`）；空 / 纯标点查询返回空；`top_k` 默认取 `rag_top_k`，显式传 0 返回 `InvalidInput`；
  `hybrid_vector_weight = 0` 表示 hybrid 不启用向量通道，不会泄漏零分向量命中；
  进程内同一检索选项（含 required_tags、query_vector、归档开关、过滤与可读命名空间）重复查询可命中 `search_cache_entries`
  指定的 LRU（默认 32 条）；任何知识写入 / 删除 / 清空立即失效，缓存不持久化且不改变返回结果。
- 内存索引由文档构建，写入 / 覆盖 / 删除时增量维护；启动时从 `knowledge/*.json` 重建。单篇 JSON 损坏会被跳过，`doctor()` 报告。

### 6. 决策审查：正反合 + 结构闸门

```rust,no_run
use agfm_core::{DecisionRequest, RiskLevel};

fn example(hub: &mut agfm_core::MemoryHub) -> Result<(), agfm_core::MemoryError> {
let review = hub.review_decision(
    DecisionRequest::new("删除全部项目数据", RiskLevel::High)
        .thesis("释放磁盘空间")
        .antithesis("可能丢失未备份的用户内容")
        .irreversible(false)
        .recoverable_via("从 before_config_change 快照回滚"),
)?;
assert!(review.approved);
Ok(())
}
```

规则按顺序：

1. **`irreversible = true`** → 一律 `rejected`（`gate = irreversible`），即使风险标为 `low`；
2. **`low`**，或 **`medium` 且 `review_high_risk_only = true`**（默认）→ 自动 `approved`，`reviewed = false`（`gate = auto`）；
3. 需要审查但**缺少正面或反面理由** → `needs_more_info`（`missing_sides`）；
4. 没有声明 `irreversible`（`None`）→ `needs_more_info`（`missing_irreversible`）；
5. 声明 `irreversible = false` 但 `recoverable_via` 为空 → `needs_more_info`（`missing_recovery`）；
6. 声明可逆且给出恢复路径 → `approved`（`gate = recoverable`）。

`thesis_weight / antithesis_weight / risk_adjusted_score / risk_multiplier / thesis_length / antithesis_length`
仍然会被计算并保存在 `audit` 里，但 `audit.advisory_only` 恒为 `true`，**不参与任何判定**——把理由写长不能改变结论。
每条审查（包括自动放行）都会原子写入 `workflow/reviews/<decision_id>.json`；ID 为 `decision_` + 16 位十六进制（64 位），写盘前还会检查文件名未占用，避免覆盖已有审查记录。

> ⚠️ 这是**流程约束**，不是安全边界：`risk_level`、`irreversible` 都是调用方声明的。宿主（尤其
> 暴露给 LLM 工具时）必须确保声明诚实；真正的不可逆操作仍应配合备份 / 权限 / 人工授权。

### 7. 行为三态

```rust,no_run
use agfm_core::BehaviorStatus;

fn example(hub: &mut agfm_core::MemoryHub) -> Result<(), agfm_core::MemoryError> {
hub.register_behavior(
    "handle_timeout",
    "重试 3 次 → 记录错误 → 通知用户",
    "处理 API 超时的标准行为模式",
    BehaviorStatus::InProgress,
)?;
hub.complete_behavior("handle_timeout")?;   // → done
hub.activate_behavior("handle_timeout")?;   // → in_progress
hub.retire_behavior("handle_timeout")?;     // → retired
Ok(())
}
```

- 重新 `register` 同一 ID 会更新 `pattern / description / status`；
- 状态发生变化（包括 `register` 时状态不同）追加一行 `workflow/transitions.log`：`{transition_id, timestamp, behavior_id, from, to}`；状态文件在提交期间会临时带 `pending_transition`，下次打开据此补齐或清理日志（正常完成后该字段不写出）；
- 状态相同的重复调用是幂等的，不追加日志；未知 ID 的 `complete/activate/retire` 返回 `Ok(false)`，`get_behavior` 返回 `None`。

### 8. 上下文窗口

- `add_to_context(text, source)` 把 `[source] text` 作为一条 `ContextEntry` 追加；`text` 为空返回 `Ok(false)`；
- `current_tokens` 是各条目估算之和（条目正文 + 换行）：中文约 1.5 字符 / token，其他约 4 字符 / token；只是估算，不是 tokenizer；
- 超过 `context_max_tokens` 时按 `context_eviction_ratio`（默认 0.5）淘汰最旧的条目，直到装得下；始终保证 `current_tokens <= max_tokens`；
- 单条内容本身超过整个窗口时截断为最长可行前缀 + `…[truncated]`（窗口小到连标记都放不下时直接硬截断）；整条也算上换行符，上界严格成立；
- 每次变更原子保存到 `context_state.json`，重启后可恢复；旧原型的 `{context_window: "...", context_tokens: N}` 格式会被容忍读取并按行转成条目；
- `clear_context(None)` 按配置 `snapshot_on_context_clear`（默认 `true`）先创建 `before_context_clear` 快照（含上下文）再清空；`clear_context(Some(false))` 不创建；返回被清掉的 token 数；
- `restore_snapshot` 恢复的上下文是**原样恢复**（包括快照里保存的空上下文）；若历史快照比当前 `max_tokens` 大，会先完整恢复，下一次 `add_to_context` 时再按新上限淘汰。

### 9. 保护域：命名空间与能力令牌（0.2.0）

这是 OS 方向的第一块：**隔离**与**最小授权**。同一个 workspace 里的知识可以划成互不越权的命名空间；
宿主签发能力令牌，把“某张令牌能对哪些命名空间做什么”显式写下来。默认拒绝，越权不会返回“空结果”。

- **命名空间**：`default` 总是存在（0.1.0 的旧知识全部归入）；`create_namespace(name)` 新建、`list_namespaces()` 列出并带当前文档数。
  名字 1–64 字节，小写字母 / 数字开头，只含小写字母、数字、`_`、`-`、`.`。命名空间只增不删（`clear_all` 也不清）。
- **知识归属**：`RememberRequest::namespace("...")` 指定目标；`KnowledgeDoc.namespace` / `SearchHit.namespace` 回显；
  `SearchOptions::namespace("...")` 只在某个命名空间内检索。未创建的命名空间写入返回 `InvalidInput`。
- **冲突闸门按命名空间隔离**：同文 / 相似文本只在“同命名空间 + 同分类”内去重或要求 `confirm`；另一个命名空间里是独立条目。
  `doc_id` 仍全 workspace 唯一；全权 `MemoryHub` 的跨命名空间复用返回 `InvalidInput`，不会泄露另一侧正文。受限会话若该 ID 已由
  **令牌范围外**的命名空间占用，则返回正文不含隐藏 namespace 的 `PermissionDenied`（见下）；范围可通过 `namespace` 过滤自行选择。
  默认命名空间的自动 `doc_id` 派生与 0.1.0 相同。
- **能力令牌**：`hub.grant_capability(GrantRequest::new("agent:reader").right(AccessRight::Read).namespace("alpha"))`。
  令牌明文形如 `cap_<12hex>.<64hex>`，**只在签发返回值中出现一次**；`access/capabilities.json` 只保存 secret 的 SHA-256。
  可选 `.expires_at("2030-01-01T00:00:00Z")`（RFC 3339，必须晚于当前时间）与 `hub.revoke_capability(token_id)`；
  `hub.list_capabilities()` 只返回公开元数据（`active` 为是否未撤销且未过期）。令牌跨重启有效。
  **过期检查时机（0.8.1）**：`hub.session(&token)` 建立原生 `MemorySession` 时核验令牌并保存权利 / 命名空间快照；
  此后每次读取 / 写入都重新检查当前能力记录。墙钟越过 `expires_at` 后，已有会话的检索、读取与写入立即返回
  `PermissionDenied` 并记 `expired` 审计，不再需要另开新会话才生效；撤销检查同样在每个业务操作前生效。
  无 `Result` 的 `list / list_episodes / list_concepts / list_relations` 在失效后返回空；`token_id / label / rights / namespaces`
  是会话公开元数据快照，不返回业务数据。`ScopedEngineMemory` 每条命令重建核心会话，同样逐条检查。
- **权利**：

  | 权利 | 允许的操作 | 备注 |
  |---|---|---|
  | `read` | `search` / `get` / `list` | `write` 与 `confirm` 也蕴含 `read` |
  | `write` | `remember` / `update_metadata` / `reinforce` / `remove` | 含新建、普通元数据更新、使用反馈（强化）、删除；使用反馈按**文档所在命名空间**检查与记账 |
  | `confirm` | `confirm_knowledge` 与确认字段 | 不随 `write` 默认下发；写入已验证 / 用户确认来源同时需要 `write` 与它 |

  **确认字段边界（0.8.1 起）**：`remember`、`update_metadata`，以及 `write_batch` 的 `Remember` 预检，若请求设置
  `verified=true`、`provenance=user` 或 `source=user-confirmed`，除目标命名空间的 `write` 外还必须持有 `confirm`。
  只有 `write` 的会话仍可写普通未确认 / `authored` 记录、更新标签等元数据或显式降为未验证；不能借请求字段声明“用户已验证”。
  同时有 `write + confirm` 时可一次写入确认字段；专用 `confirm_knowledge` 仍只要求 `confirm`。批次中任意一项缺确认权会在写盘前整批拒绝。

- **受限会话**：`let mut session = hub.session(&token)?;` 得到 `MemorySession<'_>`（借用 hub）。
  `session.search(q, &opts)` 返回 `SearchOutcome { hits, hidden }`：`hits` 只含令牌可读命名空间；
  `hidden` 是按同一检索模式本应命中、但因命名空间未授权被排除的条数（截断前统计，只给数量、不泄露正文）。
  `session.get(doc_id)` 读到未授权命名空间的文档返回 `PermissionDenied`（不存在的 doc 仍是 `Ok(None)`）；
  `session.list(...)` 只列出可读命名空间。越权的 `remember / confirm / update_metadata / remove` 返回
  `MemoryError::PermissionDenied`（退出码 1），磁盘不变。`SearchOptions::namespace(...)` 指向未授权命名空间同样拒绝。
  `session.write_batch(writes)` 先对批内每项做 `write` 预检：写入按目标命名空间与 ID，删除按批开始前已存在目标的
  实际命名空间（不存在与单条删除同为 `Ok(removed:false)`、不要求权限）；任一项越权就在写盘前整批返回
  `PermissionDenied`，不产生部分写入；全部通过后调用同一个 `MemoryHub::write_batch` 事务，仍受配额、长度、冲突、
  因果与回滚 / 恢复约束。`write` 已包含删除；空批只检查会话仍有效与 hub 可用（失效会话或 poisoned hub 会拒绝），
  不检查逐项权限，也不落盘。
- **错误正文不泄露隐藏命名空间（0.8.2）**：范围外目标（`get`、`get_episode`、`get_concept`、`get_relation` 或写 / 删目标）
  返回的 `PermissionDenied` 只说明无权限，不拼接隐藏命名空间名；完整的真实目标只在宿主可读的 `access/audit.log`。
  知识 / Episode ID、Episode `caused_by`、概念 ID 与关系端点若已被令牌不可见的命名空间占用，写请求在核心 `InvalidInput` 之前
  就按脱敏 `PermissionDenied` 拒绝；单条与 `write_batch` 一致，批次不产生任何部分写入。若另一命名空间本来就在令牌范围内，
  它仍是可见诊断，核心的跨命名空间 `InvalidInput` 保留。
- **向量维度错误也不泄露对象（0.8.2）**：外部向量空间仍全 workspace 唯一，维度不一致仍为 `InvalidInput`（协议 `invalid_input`），
  但只报告调用方提供的请求维度，不再包含已有文档 ID 或已有向量维度。因此 `search` / 协议 `recall` 或带向量的写入 / 更新
  不能从错误正文得知隐藏对象是谁或其维度。全 workspace 共用一个向量空间意味着某种维度是否被接受本身仍可观察，
  调用方可能据此推断“存在某个维度的外部向量”；这是已声明的全局约束，不返回隐藏文档身份。`hidden` 的计数语义仍是公开计数、无正文 / 归属。
- **审计**：`access/audit.log` 追加 JSONL，`hub.access_audit()` 可读。
  `kind` 为 `namespace_created / capability_granted / capability_revoked / denied`；`denied` 记录令牌公开 ID、标签、
  尝试的权利、目标命名空间（若已知）与 `detail`（`right_not_granted / namespace_not_granted / invalid_token / revoked / expired`）。
  **永不记录 secret 与知识正文**；审计是旁路记录（写失败不改变授权结果），坏行由 `doctor` 报告。
- **边界**：令牌是宿主签发的**句柄**，不是用户身份认证——库只能证明“调用方持有哪张令牌”，不能证明“谁在调用”；
  宿主必须像保管文件描述符一样保管明文。宿主直接拿 `MemoryHub` 就是全权；`MemorySession` 才是受限入口。
保护域在 0.2.0 只覆盖**知识层**；0.4.0 把它扩到 Episode（§11），0.5.0 扩到概念图（§12）。
staging / 上下文 / 快照 / 决策 / 行为仍是宿主私有的工作记忆。
  保护域本身不提供加密、速率限制或配额；0.8.0 另有 opt-in 的 `QuotaPolicy`，可按命名空间限制知识 / Episode 条数及单条 / 合计字节。
  不支持多写者并发。

反哺来源（插件线的对话隔离 / 单向授权 / hidden 提示；游戏线的“scope 不是权限边界”、fail-closed 与格式版本门槛）
与后续 OS 路线图见 [`OS_DIRECTION.md`](OS_DIRECTION.md)。

### 10. 生命周期与回收（0.3.0）

OS 的“页回收”：旧记忆要能退场，但不是删除。来源是游戏线 `lifecycle`（重要度衰减 / `pinned` / 强化 / 逐条报告）
与插件的重要度 / TTL 经验。**没有后台线程、没有自动调度**：宿主在合适的时候把自己的**逻辑时钟**
（`i64`，单位由宿主定义，内核不解释成秒 / 回合）传给 API。

**知识文档新增字段**（都可缺省；0.2.x 的旧文档读取时默认 `importance=3 / pinned=false / status=active / count=0 / 无锚点 / 无 TTL`）：

| 字段 | 默认 | 含义 |
|---|---|---|
| `importance` | `3` | `1..=5`。只参与生命周期计算与报告，**不改变** BM25 / RRF 排名与 trust 权重 |
| `pinned` | `false` | 跳过**自动**生命周期归档；手动 `archive()` / `remove` / `clear_all` 不受影响 |
| `status` | `active` | `active` 或 `archived`（软归档：文件、全文、向量、原 `importance` 全部保留） |
| `reinforcement_count` | `0` | 强化次数（`reinforce_knowledge` 递增） |
| `last_reinforced_at` | 无 | 逻辑时钟锚点：衰减与 TTL 都从它起算；没有锚点就不衰减、TTL 不生效 |
| `ttl` | 无 | 显式 TTL（逻辑时钟单位，必须 > 0）：`last_reinforced_at + ttl <= now` 时到期；每次强化续期 |

**写入 / 更新**

- `RememberRequest::importance(n).pinned(b).ttl(n).last_reinforced_at(now)`；`importance` 越界或 `ttl <= 0` 返回 `InvalidInput`。
  `remember` 是完整写入请求：确认覆盖会按本次请求写回生命周期字段、重置次数 / 锚点并复活为 `active`（与其它元数据同一语义）；
  同文 `remember` 仍是 `unchanged`，**不会**复活已归档文档——复活请用 `reinforce_knowledge`。
- `KnowledgeUpdate::new().importance(n).pinned(b).archive().activate().ttl(n).clear_ttl()`。
  `archive()` 是手动软归档（不删除、默认检索跳过、对 `pinned` 同样生效）；`activate()` 只改状态不提升重要度。

**衰减与 TTL（显式逻辑时钟）**

```rust,no_run
use agfm_core::{LifecyclePolicy, MemoryHub, RememberRequest, SearchOptions};

fn example(hub: &mut MemoryHub) -> Result<(), agfm_core::MemoryError> {
let doc = hub.remember(
    RememberRequest::new("临时结论", "project_facts")
        .doc_id("tmp_1")
        .importance(2)
        .ttl(100)
        .last_reinforced_at(0),
)?;
let policy = LifecyclePolicy::new(10); // 每 10 个时钟单位衰减 1 级；archive_at_or_below 默认 1，archive_expired 默认 true

let preview = hub.sweep_lifecycle(25, &policy, false)?; // 只读预览：不改盘、不改内存
let report = hub.sweep_lifecycle(25, &policy, true)?;   // 应用：逐条软归档
let archived = hub.search("临时结论", &SearchOptions::default())?; // 默认跳过 archived
let all = hub.search("临时结论", &SearchOptions::default().include_archived(true))?; // 仍可查看
let revived = hub.reinforce_knowledge("tmp_1", 25)?;    // 复活：importance+1、锚点刷新、TTL 续期
Ok(())
}
```

- **衰减**：`steps = (now - last_reinforced_at) / stale_after`（向下取整；`now <= anchor` 或没有锚点则 0），
  `effective_importance = max(1, importance - steps)`；当 `archive_at_or_below > 0 && steps > 0 && effective_importance <= archive_at_or_below` 时因
  `decayed` 归档。有效值只出现在报告里，**不回写**原 `importance`。`archive_at_or_below(0)` 关闭衰减归档。
- **TTL**：`archive_expired(true)`（默认）且 `ttl` 已到期（`now >= anchor + ttl`，两端用 i128 比较防溢出）时因 `ttl_expired` 归档。
  `archive_expired(false)` 或 `--keep-expired` 不按 TTL 归档。TTL 不按重要度自动缩放；需要缩放请由宿主按 `importance` 设置不同 `ttl`。
- **`pinned` 跳过自动归档**（Active 的 pinned 数量计入报告 `skipped_pinned`）；已 `archived` 的不会重复处理。
- **`sweep_lifecycle(now, &policy, apply)` / CLI `lifecycle <now> --stale-after N [--apply]`**：
  `apply=false` 只返回预计值（`LifecycleReport.applied=false`，`archived` 是候选）；`apply=true` 对每个候选**单独原子写盘**，
  仅改 `status / revision / updated_at / changes`（原因 `lifecycle_decayed` 或 `lifecycle_expired`），不删除文件、不改正文与向量。
  候选与报告按 `doc_id` 升序；报告逐条包含 `doc_id / namespace / reason / effective_importance / decay_steps`，
  汇总包含 `skipped_pinned / active / archived_total`。写盘中途失败立即报错：已归档的保持归档，重试只处理剩余候选（幂等）。
- **`reinforce_knowledge(doc_id, now)`**（CLI `knowledge reinforce <doc_id> --now N`）：`importance +1`（封顶 5）、
  `reinforcement_count +1`、`last_reinforced_at = now`（同时续 TTL）、`status = active`、`revision +1`、`changes += "reinforced"`。
  `now` 不能早于原锚点（逻辑时钟不倒退），否则 `InvalidInput` 且不改任何状态。
- **使用反馈按文档所在命名空间记账**：`MemorySession::reinforce(doc_id, now)` 需要**该文档所在命名空间**的 `write` 权利
  （`write` 蕴含 `read`，但 `read` / `confirm` 不能强化）；越权 `PermissionDenied` 并写入 `denied` 审计，文档不变。
  反馈记在文档自身（它所属的命名空间），不会被记到令牌碰巧拥有的另一个命名空间。
- **检索**：`SearchOptions::include_archived(true)` / CLI `recall --include-archived` 才返回 `archived`；`SearchHit` 新增
  `importance / pinned / status`。`get_knowledge` / `list_knowledge` 仍能看到归档文档（含全文），`knowledge_stats` / `list_namespaces` 计数包含归档。
  已归档文档仍参与同命名空间 + 同分类的同文 / 相似闸门（与游戏线一致：归档不是删除，也不让旧结论“隐身”后被重复写入）。
- **边界**：这是逻辑回收，不是后台 GC；不自动删除任何文件，不按真实时间流逝自动运行，不提供“过期即从磁盘消失”的保证；
  `clear_all` 仍清全部业务数据，`remove_knowledge` 仍是硬删除。TTL 起始锚点需要宿主在创建时传 `last_reinforced_at(now)` 或之后调用一次强化，否则 TTL 不生效。

### 11. 通用事件记忆 Episode 与显式巩固（0.4.0）

staging / archival 保存原始过程，knowledge 保存结论；**Episode 补中间那层：宿主明确记录“何时、谁参与、发生了什么、因何而起”的可检索事件**。
它同样是通用结构（不是游戏专属）：示例里的“部署窗口”“工单变更”与游戏里的“角色承诺”用的是同一套字段。来源是游戏线 `episode.rs`，
core 把 `game_time` 改成宿主定义的逻辑时钟 `occurred_at: i64`，把 `scope` 改成 core 的 `namespace`。

```rust,no_run
use agfm_core::{ConsolidationPolicy, EpisodeRequest, EpisodeRole, EpisodeSearchOptions};

fn example(hub: &mut agfm_core::MemoryHub) -> Result<(), agfm_core::MemoryError> {
let episode = hub.record_episode(
    EpisodeRequest::new(10, "用户把部署窗口改到周三")
        .episode_id("evt-1")
        .namespace("alpha")
        .kind("decision")
        .role("user", EpisodeRole::Actor)
        .importance(4)
        .tag("deploy"),
)?;
let hits = hub.search_episodes("部署窗口", &EpisodeSearchOptions::default().namespace("alpha"))?;

// 更正：旧事件保留原文并指向替代；替代事件用新 ID，默认检索只看新事件。
let correction = hub.correct_episode(
    "evt-1",
    EpisodeRequest::new(11, "用户把部署窗口改到周四")
        .kind("decision")
        .role("user", EpisodeRole::Actor)
        .importance(4),
    "日期记错",
    12,
)?;

// 显式巩固：把重要的 Active 事件摘要原样写成知识，证据是 episode；冲突只报告、不自动确认。
let report = hub.consolidate_episodes(
    &ConsolidationPolicy::new("project_facts").min_importance(4).namespace("alpha"),
)?;
Ok(())
}
```

**Episode 卡片**（`episodes/<stem>_<hash>.json`，一条事件一个文件，原子写）：

| 字段 | 缺省 / 含义 |
|---|---|
| `episode_id` | 自动 `ep_<16hex>` 或显式 ID；**只追加**，已存在返回 `InvalidInput`，绝不覆盖 |
| `namespace` | 与知识共用命名空间、能力令牌保护域与过滤；不是普通标签 |
| `occurred_at` | 宿主定义的逻辑时钟 `i64`（与 0.3 的 `now` 同类；内核不解释成秒 / 回合） |
| `recorded_at` | 实际保存时间（RFC 3339），只作审计与排序平局 |
| `summary` / `kind` | 摘要（主要检索正文、显式巩固时就是知识正文）/ 类型（默认 `event`）；均须非空 |
| `participants` / `participant_roles` | 参与者 + `EpisodeRole::{Actor, Patient, Target, Beneficiary, Witness}` 类型化角色；被指派者自动并入 `participants` |
| `caused_by` | **直接**因果前置 Episode ID（不含传递闭包）；必须引用同命名空间里已存在的事件，不能引用自己 |
| `location` / `importance` / `tags` / `source` / `details` | 可选地点；重要度 1..=5（排序、巩固阈值）；标签；来源；任意结构化详情（原样保存、不索引） |
| `status` | `active`（默认）/ `retracted`（已撤回）/ `superseded`（已被更正）；后两者默认检索与巩固都跳过 |
| `status_reason` / `status_changed_at` | 最后一次撤回 / 更正的原因与逻辑时钟值 |
| `superseded_by` / `supersedes` | 旧事件指向替代事件；替代事件回指旧事件 |
| `revision` | 创建为 1；原事件每次撤回 / 更正 +1；**正文从不被覆盖** |

- **`EpisodeRequest::new(occurred_at, summary)`**：可链式 `.episode_id / namespace / kind / participant(s) / role(participant, role) / caused_by / location / importance / tag(s) / source / details`。
  规范化：trim 摘要 / kind / 参与者 / 标签 / 因果引用；参与者、标签、角色按规范化文本去重；任意空字符串、越界 importance、未创建命名空间、已存在 ID → `InvalidInput`（不写盘）。
  `Episode::evidence()` 生成 `Evidence { kind: "episode", reference: episode_id, at: Some(recorded_at) }`。
- **检索**：`hub.search_episodes(query, &EpisodeSearchOptions)` → `Vec<EpisodeHit { episode, score, snippet }>`。
  进程内相同选项重复检索也使用 `search_cache_entries` 的 Episode 独立 LRU；任何 record / retract / correct /
  remove / 重载或清空都会让它失效，连 `hidden` 也按可读命名空间集合隔离，不持久化且不改变返回结果。
  选项全部 AND：`top_k`（默认 10）、`namespace`、`participants`（必须全部出席）、`participant_roles`（必须全部匹配）、
  `location`、`kind`、`from_occurred_at / to_occurred_at`（闭区间）、`min_importance`、`include_withdrawn`、
  `required_tags`（必须全部带有的标签，trim 后大小写敏感精确匹配，多个为 AND，空标签报 `InvalidInput`）。
  标签过滤的 Rust builder 是 `.require_tag("deploy")` / `.require_tags(["deploy", "network"])`；CLI 为重复的
  `episode search ... --tag deploy --tag network`，协议为 `search_episodes` 的可选 `required_tags`。
  空查询 `""` 是按 `occurred_at` 倒序的浏览（同时间看 importance / 记录时间 / ID）；非空查询做词面 BM25（摘要、kind、参与者、地点、标签），
  没有共同 token 的事件不返回；它不是语义检索。默认只返回 `active`；`include_withdrawn(true)` 才纳入已撤回 / 已更正的旧事件；
  `get_episode` / `list_episodes` 始终能取到旧事件与全文。`list_episodes(namespace)` 按发生时间升序。
- **撤回** `hub.retract_episode(id, reason, at)` / CLI `episode retract <id> --reason R --at N`：只把原事件标为 `retracted` 并记录原因 / 时间 / `revision+1`；
  原文、参与者、角色等全部保留。同一原因重试幂等（不改写第一次的审计时间）；不能把已撤回改成别的原因，不能再撤回已更正的事件。
- **更正** `hub.correct_episode(id, replacement: EpisodeRequest, reason, at)` / CLI `episode correct …`：替代事件强制落在旧事件的命名空间，
  旧事件变成 `superseded` 并写 `superseded_by / status_reason / status_changed_at / revision+1`，新事件 `supersedes = 旧 ID`。
  旧事件必须 Active；替代事件不能沿用旧 ID；可以继续更正替代事件形成链式历史。
  相同参数重试幂等，包括“替代已落盘、旧还没标记”的中断窗口：重试复用内容相同、`supersedes` 指向旧事件的替代事件再完成旧标记，不重复追加。
  返回值 `EpisodeCorrection { episode_id, superseded_by: Option<String>, reason, at }`。
- **显式巩固** `hub.consolidate_episodes(&ConsolidationPolicy)`（CLI `episode consolidate …`）：
  `ConsolidationPolicy::new(category)` 默认 `min_importance = 4`、`max_items = 20`、所有 kind / 时间 / 命名空间；可 `.min_importance / namespace / episode_kind(s) / occurred_range / max_items`。
  - 只处理 `status=active` 的事件；`retracted` / `superseded` 一律跳过（`skipped_withdrawn`），不会自动把旧结论沉淀成新知识；
  - 知识的 `namespace` 永远等于来源事件命名空间；`text` 就是 `episode.summary`（不生成新事实、**不调用 LLM**）；`category` 由策略指定；
    `importance = episode.importance`、`tags` 沿用、`source = "episode:<id>"`、`provenance = model`、`verified = false`（默认未确认），
    `last_reinforced_at = None`（不伪造生命周期锚点）；
  - 走既有 `remember` 冲突闸门：新正文 → 新建并带证据（`created`）；完全同文 → 复用既有知识并补证据（`linked_existing`）；
    相似但不同 → 只报告 `needs_confirmation`（带既有 `doc_id / similarity / conflict_reason`），**不自动确认、不覆盖、不添加证据**；
  - 证据 `kind=episode + reference=id` 就是幂等账本：已有任意知识以该证据引用事件 → `already_linked`，不占尝试额度、不再创建；
    重复调用 / 重启后不会重复；单次可能部分成功，I/O 失败重试会跳过已关联条目；
  - `ConsolidationReport { scanned_episodes, skipped_withdrawn, skipped_by_policy, already_linked, deferred_by_limit, created,
    linked_existing, updated, needs_confirmation, items }`；`items` 逐条给出 `ConsolidationItem { episode_id, outcome, doc_id, similarity, conflict_reason }`。
    `max_items` 只限制本次未关联的尝试条数；`already_linked` 与策略不匹配的不占额度。
  - `hub.remember_from_episode(episode_id, RememberRequest)` 是单条版本：要求请求与事件同命名空间、事件 Active；补上 episode 证据后走 `remember`；
    `unchanged` 且缺证据时用 `KnowledgeUpdate::evidence` 补（revision 可能 +1）；按 `kind + reference` 幂等。
- **访问控制**（同样适用于 Episode）：`MemorySession::record_episode / get_episode / list_episodes / search_episodes / retract_episode /
  correct_episode / remove_episode`。按事件自身 `namespace` 检查对应权利：读需要 `read`，记录 / 撤回 / 更正 / 删除需要 `write`；
  只读令牌不能写；越权 `PermissionDenied` + denied 审计、磁盘不变。受限 `search_episodes` 返回 `EpisodeSearchOutcome { hits, hidden }`，
  `hidden` 只给不可读命名空间里本应命中的数量、不泄露正文。`consolidate_episodes` / `remember_from_episode` 与 `lifecycle` 一样是**宿主命令**，不通过 `MemorySession` 暴露，CLI 带令牌会被拒绝。
- **存储 / 体检 / 清空**：`episodes/` 下每条一个 JSON；JSON 损坏、`episode_id` 与文件名不匹配、重复 ID 的文件会被加载跳过并进入受保护路径，写入 / 删除拒绝覆盖，
  `doctor` 的 `episodes` 层报告（并报告越界 `importance`、非法 `namespace`）；`get/list` 仍能看到字段越界但可解析的事件。`clear_all` 把 `episodes/` 纳入同一 rename 事务并在提交后清空；
  `hub.stats()` 新增 `episodes` 与 `episodes_by_namespace`。
- **边界**：Episode 目前没有知识那样的 `pinned / status=archived / ttl` 生命周期清扫（`importance` 只用于排序和巩固阈值；撤回 / 更正是事实性退场，不是软归档）；
  不自动巩固、不自动摘要、不抽取实体或因果；**撤回 / 更正不会自动改写已经巩固的知识**（知识仍带着指向旧事件的证据，是否需要复核 / 归档由宿主决定）；
  没有跨 episode 的因果传递闭包或图查询；0.5 的概念关系图是独立概念层，不会从 Episode 自动建边。
  单篇文件存储，不是大规模事件流数据库。

### 12. 概念关系图与有界多跳联想（0.5.0）

知识是结论，Episode 是事件；**概念关系图补“概念之间怎么联系”**：`Deploy` 是 `Server` 的什么、哪些知识提到了它们。
它是宿主显式维护的概念 / 关系图——**不自动抽取实体、不调用 LLM 发现关系**，只做确定性的词面种子匹配、加权遍历与解释。

```rust,no_run
use agfm_core::{AssociationOptions, ConceptRequest, RelationRequest};

fn example(hub: &mut agfm_core::MemoryHub) -> Result<(), agfm_core::MemoryError> {
hub.upsert_concept(ConceptRequest::new("deploy", "Deploy Service").alias("deploy"))?;
hub.upsert_concept(ConceptRequest::new("server", "Server"))?;
hub.relate(RelationRequest::new("deploy", "server", "runs_on").weight(0.8))?;
// 知识文档用概念引用接入图（remember / update 时也可以传 concepts）：
hub.remember(
    agfm_core::RememberRequest::new("Deploy service runs on server", "ops").concept("deploy"),
)?;

let result = hub.associate("deploy", &AssociationOptions::default().top_k(5))?;
for hit in &result.concepts {
    // score 随跳数与边权衰减，path 给出从种子到该概念的最佳路径
    println!("{} score={} path={:?}", hit.concept.concept_id, hit.score, hit.path);
}
for item in &result.knowledge {
    // 分数 = 文档引用的已到达同命名空间概念中的最高分
    println!("{} score={} matched={:?}", item.doc.doc_id, item.score, item.matched_concepts);
}
Ok(())
}
```

**概念节点**（`graph/graph.json` 的 `concepts`，按 ID 排序）：

- `Concept { concept_id, namespace, name, aliases, description, created_at, updated_at }`；`concept_id` 全 workspace 唯一，
  `namespace` 默认 `default`。同一 ID 不能属于两个命名空间（`upsert_concept` 返回 `InvalidInput`，不能借此移动概念）。
- `ConceptRequest::new(concept_id, name)` + `.namespace(...) / .alias(...) / .aliases(...) / .description(...)`；
  `upsert_concept` 是完整替换（保留 `created_at`），名称非空，别名 trim 后按规范化文本去重并丢弃空串，描述 trim 后空 → `None`；目标 namespace 必须已创建。
- `get_concept(id)` / `list_concepts(namespace)` / `remove_concept(id)`；`remove_concept` 会**级联删除所有引用该概念的关系**，但知识文档 `concepts` 上的字符串引用不动（变成不可达）。

**有类型 / 权重关系**（`graph/graph.json` 的 `relations`，按 `relation_id` 排序）：

- `Relation { relation_id, namespace, from, to, kind, weight, note, created_at, updated_at }`；
  `relation_id = rel_<sha256(namespace + "\n" + from + "\n" + kind + "\n" + to)[..24]>`，所以关系 ID 与命名空间 / 端点 / kind 绑定。
- `RelationRequest::new(from, to, kind)` + `.weight(w) / .note(n)`；`weight` 默认 1.0，必须是有限数且在 `(0, 1]`；`kind` 非空；不能自环。
  两端概念必须已存在且**在同一命名空间**（跨命名空间边拒绝：`InvalidInput`）。
- 关系是**有向**的（`from → to` 与方向一起保存）；同一 `(from, kind, to)` 再次 `relate` 是更新 `weight / note`（保留 `relation_id` 与 `created_at`）；
  kind 不同或方向不同是另一条边。联想遍历时把边按**双向**走（否则只能从根往外），但返回的 `Relation` 保留原方向。
- `get_relation(relation_id)` / `list_relations(namespace)` / `unrelate(relation_id)`；不存在返回 `false`。

**知识引用概念**（`KnowledgeDoc.concepts: Vec<String>`）：

- `RememberRequest::concept(id) / .concepts(...)`；`remember` 新写入时会 trim、去空、按原样字符串去重；
  `KnowledgeUpdate::concepts(...)` 完整替换 / `.clear_concepts()` 清空，`update_metadata` 写入时同样规范化并记录 `metadata_updated`（实际变化才涨 revision）。
- `remember` 确认覆盖是完整写入语义：`concepts` 像 `tags` 一样按本次请求重置（不传就清空）；`unchanged` 不会改已有文档，补引用请用 `knowledge update`。
- 引用 **不要求此刻存在**，也不校验命名空间；未知 / 被删除 / 别的命名空间的概念在关联时被忽略。
  匹配最终知识时只认“已到达且与文档同命名空间”的概念，跨命名空间引用不会让文档被借用匹配。

**有界多跳联想** `hub.associate(query, &AssociationOptions)` / CLI `graph associate`：

| 选项 | 默认 | 含义 |
|---|---|---|
| `max_hops` | 2 | 最多几跳；允许 `1..=8`；种子为 0 跳，结果 `hops` / `path` 与之一致 |
| `top_k` | 10 | 最终知识返回条数（必须 > 0）；不截断概念路径 |
| `hop_decay` | 0.5 | 每跳额外衰减，`(0, 1]`；路径分 = 种子分 × Π(边权 × hop_decay) |
| `min_score` | 0.05 | 低于该路径分的中间 / 结果概念被剪枝，`[0, 1]`（种子本身保留） |
| `relation_kinds` | 空 = 全部 | 只允许这些 kind 参与遍历（按规范化 kind 比较） |
| `seeds` | 空 | 显式种子概念 ID；不存在或在当前范围外 → `NotFound`；可与文本种子并存，显式种子分 1.0 |
| `namespace` | `None` = 所有 | 只在单个命名空间内联想（概念与最终知识都受限） |
| `include_archived` | false | 最终知识是否也包含已软归档（Archived）的文档 |

- **文本种子**：查询与概念名 / 概念 ID / 别名 / 描述规范化后完全相等 = 1.0；查询包含长度 ≥2 的该词 = 0.9；
  查询的 token 全在该词 token 集合内 = 0.75。空查询没有文本种子（除非给 `seeds`）。匹配是词面的，不是语义的。
- **路径**：从种子出发做最多 `max_hops` 轮的加权松弛（同一节点保留更高分路径；分数低于 `min_score` 剪枝）；
  `ConceptHit { concept, score, hops, path }`，分数四舍五入到 4 位；概念按分数降序、ID 升序。`GraphAssociation { query, seed_concepts, concepts }`。
- **最终知识**：按 `options.namespace`（若设置）、生命周期（默认只 Active；`include_archived(true)` 可含归档）、
  （会话层）令牌可读命名空间过滤；文档分数 = 它引用的已到达同命名空间概念的最高分，`matched_concepts` 按分数降序 / ID 升序；
  知识按分数降序、`doc_id` 升序，再截断到 `top_k`。`AssociatedKnowledge { doc, score, matched_concepts }`，`AssociationResult { query, seed_concepts, concepts, knowledge }`。
- **联想缓存**：同一进程内重复的 query / `AssociationOptions` / 可读命名空间集合可命中 `search_cache_entries`
  的图关联独立 LRU（默认 32 条，0 关闭）；缓存随图 upsert / relate / remove / unrelate 或知识 upsert / remove /
  清空自动失配（图与知识各带内存 generation token）。仅进程内，不持久化，不改变结果 / 参数校验，也不与知识 /
  Episode 检索共用队列。
- **保护域**：`MemorySession::upsert_concept / get_concept / list_concepts / remove_concept / relate / unrelate / get_relation / list_relations / associate`。
  概念 / 关系按自身 `namespace` 检查 `read` / `write`；`list_*` 只列可读命名空间；`get_*` 越权 `PermissionDenied`；
  `relate` 需起点命名空间的 `write` 且拒绝跨命名空间端点。受限 `associate` 只在可读命名空间内播种 / 遍历并只返回可读命名空间的最终知识；
  范围外显式种子与不存在一样是 `NotFound`。关联结果**不提供 hidden 计数**（不返回、也不列出未授权命中数量）。
- **存储 / 体检 / schema**：图存 `graph/graph.json`（`format = "agfm-concept-graph"`、`version = 1`），单文件原子写；
  `open` 时格式 / 版本 / 键与内嵌 ID / 派生 relation_id / 端点存在与同命名空间等任一不合法 → `Corrupt`（fail-closed）；
  `doctor` 的 `graph` 层只读报告同一套校验。`clear_all` 把 `graph/` 纳入同一 rename 事务并在提交后清空；`hub.stats()` 新增
  `concepts / relations / concepts_by_namespace`。**磁盘 schema 升为 5**（旧 workspace 打开自动升 meta，0.5 之前的二进制拒绝 v5）；
  0.6 再升到 6，见 §13。
- **边界**：不做自动实体抽取 / LLM 抽关系 / 图嵌入；不是图数据库（整图内存 + 单 JSON，适用于中小规模知识图，不是百万节点压测过的引擎）；
  只做最多 8 跳的加权联想，不提供通用图查询 / 最短路径算法 / 传递闭包；`top_k` 只限制知识，不限制到达的概念数量；
  删除概念不会清理知识里的引用（变不可达）；没有专门的关系生命周期或版本历史（更新关系只改 weight / note，删除不保留旧边）。

### 13. 全量记忆检查点与时间线分支（0.6.0）

普通 `snapshot` 只保存调用方 JSON state 与可选上下文；**全量记忆检查点**复制全部业务记忆层的文件。
为了避免破坏已发布的快照 API / `snapshots/` 目录，本层使用独立的 `checkpoints/` 目录与
`create_memory_checkpoint` / `restore_memory_checkpoint` 等名称。

```rust,no_run
use agfm_core::{MemoryHub, MemoryRestoreOptions};

fn example(hub: &mut MemoryHub) -> Result<(), agfm_core::MemoryError> {
// hub: &mut MemoryHub
let base = hub.create_memory_checkpoint("before_deploy", Some("部署前基线"))?;
let checkpoints = hub.list_memory_checkpoints(); // 按创建序号升序
let current = hub.get_memory_checkpoint(&base.checkpoint_id); // 精确 ID 或精确名称（同名取最新）
let branches = hub.list_memory_branches();

// 默认先自动保存当前状态，再回到目标所属分支 / 检查点
let report = hub.restore_memory_checkpoint(&base.checkpoint_id, MemoryRestoreOptions::new())?;
// 从目标状态创建并切换到一个新分支（不自动保存当前状态）
let fork = hub.restore_memory_checkpoint(
    "before_deploy",
    MemoryRestoreOptions::new().branch("what-if").save_current(false),
)?;

hub.delete_memory_checkpoint(&base.checkpoint_id)?; // 分支头或其它检查点的父节点会被拒绝
Ok(())
}
```

- **完整边界**：包含 staging、archival、snapshots、knowledge、episodes、graph、workflow/behaviors、
  workflow/reviews、workflow/transitions.log 与 `context_state.json`。**不包含** `checkpoints/` 自己、
  `access/` 保护域（命名空间 / 能力令牌 / 审计）、`meta.json`、锁、clear / restore 事务目录。
  恢复不会回滚权限、令牌吊销或审计；检查点也不跨 workspace 迁移权限。
- **不可变完整副本**：每个检查点保存一份完整副本 + `manifest.json`；不做增量去重、压缩或选择性层恢复。
  文件名仍受固定业务路径约束，复制拒绝符号链接逃逸；副本与源数据同样是明文，空间成本与源数据同量级。
- **`MemoryCheckpoint`**：`checkpoint_id`（`ckpt_<8位序号>_<16hex>`）、`name`（可重复；查找同名取最新）、
  `branch`、`parent_checkpoint_id`（该分支上一头，首点为 `None`）、全局 `sequence`、`created_at`、`message`、
  `file_count`、`total_bytes`。`MemoryBranch` 给出 `name / active / head_checkpoint_id /
  forked_from_checkpoint_id / created_at`。
- **分支**：默认分支 `main`。注册表 `checkpoints/registry.json` 保存 `active_branch`、`next_sequence`、各分支头与分叉起点。
  创建检查点会把它接到当前分支头并推进该分支头。恢复 `branch=None` 把目标所属分支的头设回目标并切到该分支；
  `branch=Some(new_name)` 只接受尚不存在的新名字，以目标为分叉起点创建新头。其它分支的检查点保持不动。
  没有合并 / rebase / cherry-pick；删除会拒绝仍是分支头或其它检查点父节点的 ID。
- **自动保护**：`MemoryRestoreOptions::new()` 默认 `save_current(true)`，先在**当前分支**创建
  `before-restore-<目标名称>` 检查点再恢复。恢复同分支旧点时，这个保护点会成为非头节点，分支头回退到目标。
  `.save_current(false)` 可关闭，但库不再保留本次回退副本。目标 / 分支计划在校验通过前不会先产生保护点。
- **恢复事务**：`prepare` 先校验 manifest 中每个文件的大小与 SHA-256，复制到 `.agfm-restore-tx/<id>/incoming`；
  `install` 把 live 业务路径 rename 到 `backup/`，再把 incoming rename 到 live；然后在局部变量中构建全部新 Store
  （不先破坏旧内存），写计划好的分支注册表、写事务 `committed`，最后才替换 `MemoryHub` 字段并清理备份。
  普通失败会恢复旧文件 / 旧注册表 / 旧内存；若回滚也失败，`MemoryHub` 进入 **poisoned** 状态：
  `poisoned_reason()` 给出原因，后续改变状态的调用返回错误，必须 drop 后重新 `open` 完成恢复。
- **中断恢复**：每次 `open` 在加载 Store 前先处理 `.agfm-restore-tx`：`preparing` 恢复旧文件和旧注册表，
  `committed` 保留新状态并清理备份。旧的 `.agfm-clear-tx` 恢复仍然独立有效。
- **体检 / schema / 清空 / 统计**：`doctor` 的 `memory_checkpoints` 层核对注册表、manifest 与每个副本的大小 / SHA-256，
  以及 `.agfm-restore-tx` 残留；损坏检查点不会阻塞正常 workspace 打开，但恢复会在移动 live 数据前返回 `Corrupt`。
  磁盘 schema 升为 **6**。`clear_all` 将 `checkpoints/` 也纳入 rename 事务并在提交后把内存注册表恢复为空 `main`；
  `hub.stats()` 新增 `memory_checkpoints / memory_branches / memory_branch`，`full_cleanup` 报告新增 `memory_checkpoints`。
- **边界**：单 workspace 内使用，不是迁移包或备份压缩格式；全量恢复替换活动状态，没有跨分支合并或真实并发。
  CLI 用法见 [CLI 参考](CLI.md)。

### 14. 资源配额、批量写与 poisoned 隔离（0.8.0）

0.8.0 给写入侧加上显式上限与一个有限范围的批事务；全部是 opt-in，默认不限制，不改变磁盘 schema。

```rust,no_run
use agfm_core::{BatchWrite, Config, EpisodeRequest, MemoryHub, QuotaPolicy, RememberRequest};

fn example() -> Result<(), agfm_core::MemoryError> {
let quotas = QuotaPolicy::new()
    .with_max_knowledge_docs_per_namespace(10_000)
    .with_max_episodes_per_namespace(50_000)
    .with_max_record_bytes(64 * 1024)
    .with_max_total_record_bytes(32 * 1024 * 1024)
    .with_max_batch_operations(256);
let mut hub = MemoryHub::with_config(Config::new("project_memory").with_quota_policy(quotas))?;

let report = hub.write_batch(vec![
    BatchWrite::Remember(RememberRequest::new("部署默认端口是 8080", "ops").doc_id("deploy_port")),
    BatchWrite::RecordEpisode(EpisodeRequest::new(10, "部署窗口改到周三").episode_id("deploy_window")),
])?;
Ok(())
}
```

- **`QuotaPolicy`**（`Config.quotas`，默认所有字段 `None` = 不限制；builder `with_quota_policy`）：

| 字段 | 含义 |
|---|---|
| `max_knowledge_docs_per_namespace` | 每个命名空间最多保存的知识文档数（含软归档）；只在**新建文档**时计数，达到上限拒绝新文档；更新 / 确认覆盖已有文档不增加计数 |
| `max_episodes_per_namespace` | 每个命名空间最多保存的 Episode 数（含已撤回 / 已被更正的旧事件）；新建事件（含更正产生的替代事件）计数，更新已有事件不增加计数 |
| `max_record_bytes` | 单条知识或 Episode 的**持久化 JSON 文件字节数**上限（与 `write_json_atomic` 写出内容一致）；新建与更新都检查 |
| `max_total_record_bytes` | **知识 + Episode 的合计**持久化 JSON 字节上限。两个 Store 共用同一账本，新建按新增字节、更新按新旧差值、删除释放额度；写盘成功后记账。检查点恢复 / 清空 / 批回滚重建 Store 时按新状态重新计算；默认不限制 |
| `max_batch_operations` | 单次 `write_batch` 的操作数上限；在准备工作前检查 |

- 上限为 `Some(0)` 是 `Config` 错误；`None` 表示不限制。**超限返回 `MemoryError::QuotaExceeded`**（展示为“超出配额: …”）。
  单条 Store 的 upsert 在写该条新记录或更新前检查，超限的这条写入不落盘。**0.8.1 起** `correct_episode` 在第一次写盘前
  按两份最终记录（新替代事件与更新后的旧事件）共同预检 `max_record_bytes` 与共享合计账本；任一项超限立即 `QuotaExceeded`，
  不留下替代事件已写入而旧事件未标记的部分状态。合计预算恰好等于两份最终记录时仍成功。磁盘 I/O 失败 / 进程中断仍按
  既有的幂等更正重试与恢复契约处理，不属于配额预检。
  配额是写边界：已有 workspace 即使超过新配置的上限仍可 `open`、读取、检索、导出、
  和删除；写入（含更新）只有在结果不超过对应上限时才接受，删除记录会释放额度。查询 / 检索 / 删除 / 确认等
  不产生新记录的操作不消耗计数（确认等更新仍检查更新后的记录 / 合计字节）。
- **范围边界**：`QuotaPolicy` 配额只覆盖知识文档与 Episode 的上述五项；`max_total_record_bytes` 是这两个 Store 的合计上限，
  不是整个 workspace 的磁盘配额 / 速率限制 / 租户计费，不计 `access/`、`.agfm-*` 事务备份、检查点副本、staging、
  archival、snapshots、graph、workflow、上下文、访问日志或外部向量。已有检查点 / 旧数据不会因新配额被迁移或删除。
  整个 workspace 的可选高水位门见下面的 `workspace_admission_bytes`（独立配置，不并入 `QuotaPolicy` 账本）。
  CLI 没有配额参数；用 Rust `Config`（或 `EngineMemory::open_with_config`）设置，或在运行时调用 `set_quota_policy`。
  当前协议 v7 把核心 `QuotaExceeded` 映射为独立错误码 `quota_exceeded`（v1 曾在 `invalid_input` 中承载配额拒绝；v1–v6 请求现已明确拒绝），
  v3 起提供 `get_quota` / `set_quota_policy` 命令，v4 增加 `get_workspace_usage`，v5 为 `write_batch` 增加删除操作，v6 增加概念图操作，
  并为检索增加 `required_tags` 与可选 passage 参数 / 响应字段；v7 不新增线字段，正式纳入确认字段权限与作用域错误边界。
- **运行时策略与用量观察**（0.8.0，协议 v3 起暴露）：
  - `MemoryHub::quota_policy() -> &QuotaPolicy` 返回当前策略。
  - `MemoryHub::quota_usage() -> Result<QuotaUsage>` 返回只读快照：`knowledge_docs_by_namespace` / `episodes_by_namespace`
    给各命名空间的已加载记录数，`knowledge_bytes` / `episode_bytes` 给两个 Store 的规范持久化 JSON 字节数，
    `total_record_bytes` 为二者合计（与 `max_total_record_bytes` 的账本口径相同）。没有配置任何配额时也能读取。
  - `MemoryHub::set_quota_policy(QuotaPolicy) -> Result<()>` 替换当前策略：先校验新策略，失败（例如 `Some(0)`）时旧策略保持不变；
    成功后立即影响后续写入与批长度检查，但**不重写、不删除已有数据，也不写 `meta.json`**。已有超限状态仍可读 / 删除。
    共享聚合账本会按当前知识 + Episode 重新计算，`set_quota_policy` 返回后 `quota_usage` 与写入检查使用同一口径。
    **默认不持久化**：运行时策略只作用于当前句柄（也不写 `meta.json`），重新 `open` 后以传入的 `Config.quotas` 为准。
    需要跨重开保持时，可在打开时配置 `Config::with_quota_policy_persistence(true)`：
    - 启用后，`set_quota_policy` 先把策略原子写入 `<workspace>/quota_policy.json`，写盘成功后才改内存中的策略 / 账本；
      写盘失败时内存保持旧策略，非法策略（如 `Some(0)`）不会写文件。
    - 下次以启用的配置打开：若策略文件存在，则加载并校验后**优先于** `Config.quotas`（即使两者不同）；
      文件不存在时使用 `Config.quotas`；文件 JSON 损坏返回 `Corrupt`，语法合法但限额非法返回 `Config` 且拒绝打开。
    - 未启用时完全忽略已有的 `quota_policy.json`，`set_quota_policy` 也不会创建或改写它；策略文件按 workspace 元数据
      归入 `workspace_usage().by_area["metadata"]`，不进入 `meta.json`，也不随 `clear_all` 删除。
- **workspace 实际占用观测（非配额）**：`MemoryHub::workspace_usage() -> Result<WorkspaceUsage>` 递归扫描整个 workspace
  的常规文件，返回 `total_bytes` 与 `by_area`。`by_area` 固定含 13 个键：`knowledge` / `episodes` / `graph` /
  `staging` / `archival` / `snapshots` / `checkpoints` / `workflow` / `access` / `context` / `metadata` /
  `transactions` / `other`；`transactions` 是 `.agfm-batch-tx` / `.agfm-restore-tx` / `.agfm-clear-tx` 残留，
  `metadata` 是根 `meta.json`、`.agfm.lock` 与可选 `quota_policy.json`，`other` 是其余未归类文件。它包含检查点副本、事务目录与日志，
  是文件**逻辑长度**之和而非磁盘分配块占用；符号链接不跟随也不计入。该 API 只读、本身不会拒绝写入；
  协议 v7 的 `get_workspace_usage` 与 CLI `agfm usage [--json]` 返回同一快照（CLI 是宿主命令，
  不接受 `--token`；v3 的 `get_quota` 返回 `{policy, usage}`，其中 `usage` 仍只统计知识 + Episode，不包含 `workspace_usage`）。成功扫描的 `DoctorReport.workspace_usage`
  也带同一快照，`agfm doctor` 人类输出末尾打印总字节；`busy` / 无法扫描时为 `None`，占用统计失败进入 `issues`。
- **workspace 高水位写入门槛（0.8.0）**：`Config.workspace_admission_bytes: Option<u64>`（默认 `None`，builder
   `with_workspace_admission_bytes(limit)`；`Some(0)` 是 `Config` 错误）。启用后，受检的增长性入口在写入前重新调用
  `workspace_usage()`；当前 `total_bytes >= limit` 时返回 `QuotaExceeded`，不写盘、不改内存。`MemoryHub` 的受检入口包括
  stage（及 stage_*）、create_snapshot、create_memory_checkpoint、remember、confirm_knowledge、
  update_knowledge_metadata、reinforce_knowledge、`sweep_lifecycle(apply=true)`、upsert_concept、relate、record_episode、
  retract_episode、correct_episode、remember_from_episode、consolidate_episodes、create_namespace、grant_capability、
  review_decision、register / activate / complete_behavior、add_to_context，以及含任何非删除操作的 `write_batch`。
  纯删除 `write_batch` 仍可用；读取 / 检索、`sweep_lifecycle(apply=false)` 预览、删除、清理归档、clear_all、删除快照或检查点、撤销能力、
  retire_behavior、restore_snapshot / restore_memory_checkpoint、set_quota_policy 不设入口门槛。
  **0.8.1 补齐的入口**：原生 `MemorySession` 的增长性单条方法（`remember` / `confirm` / `update_metadata` / `reinforce` /
  `record_episode` / `retract_episode` / `correct_episode` / `upsert_concept` / `relate`）在授权后检查 poisoned 与高水位；
  其 `remove*` / `unrelate` 只检查 poisoned，仍可删除；`write_batch` 经 `MemoryHub` 受同一门槛与事务。
  `process_archival` / `archive_to_category` 与经由归档步骤的 `full_cleanup` 增长 `archival/` 时受检，超限不归档；
  `clear_context` 在需要自动快照时先检查高水位，超限不写快照也不清上下文。`clear_context(Some(false))` 不增长快照，仍可执行。
  `full_cleanup` 现在包含归档增长，因此超限时可能返回 `QuotaExceeded`；要只删除 / 清理可先释放空间或使用其他删除入口。
  **它是准入闸门而不是绝不超过的硬上限**：检查时低于门槛的一次写入 / 批事务 / 快照副本仍可能跨线；事务备份也计入
  后续测量的实际常规文件逻辑字节。已有数据仍可打开、读取与缩容；与 `QuotaPolicy` 的账本 / 协议 `get_quota` 独立。
  CLI 用环境变量 `AGFM_WORKSPACE_ADMISSION_BYTES=<bytes>` 设置；Rust 也可用 `EngineMemory::open_with_config` 传入。
  已打开的 `MemoryHub` 可调用 `set_workspace_admission_bytes(Option<u64>)` 运行时启用 / 调整 / 关闭：`Some(0)` 是
  `Config` 错误且旧值不变，`None` 关闭；成功只改当前句柄并立即作用于后续写入，不写盘、不持久化、不重算配额账本，
  重新打开仍以 `Config` / CLI 环境变量为准。
- **`MemoryHub::write_batch(Vec<BatchWrite>) -> Result<BatchReport>`**（0.8.0）：
  `BatchWrite::{Remember(RememberRequest), RecordEpisode(EpisodeRequest), RemoveKnowledge { doc_id }, RemoveEpisode { episode_id },
  UpsertConcept(ConceptRequest), Relate(RelationRequest), RemoveConcept { concept_id }, Unrelate { relation_id }}`，
  批内按顺序执行，结果 `BatchReport.outcomes` 与输入同序（`BatchOutcome::Remembered { result }` / `EpisodeRecorded { episode }` /
  `KnowledgeRemoved { doc_id, removed }` / `EpisodeRemoved { episode_id, removed }` / `ConceptUpserted { concept }` /
  `RelationRelated { relation }` / `ConceptRemoved { concept_id, removed }` / `RelationUnrelated { relation_id, removed }`）。
  每条写入走核心的冲突闸门、命名空间、因果校验与配额；删除走核心的单条删除语义，不存在返回成功的 `removed:false`，
  损坏 / 受保护路径错误会回滚整批。图操作按顺序调用同一个 `upsert_concept` / `relate` / `remove_concept` / `unrelate`：
  同批后面的 `Relate` 可见前面新增的概念；删除概念按核心规则级联其关系；缺失概念或关系删除为 `removed:false`。
  `needs_confirmation` / `unchanged` 等业务状态是成功结果，不自动确认。
- **原子提交 / 回滚**：批前把 `knowledge/`、`episodes/` 与 `graph/` 完整复制到 `.agfm-batch-tx/<id>/backup`，写 `preparing` 清单后
  才改 live；任一条返回错误（包括批内后续触发的 `QuotaExceeded`）会尝试恢复这三个目录、重建这三个 Store。仅当回滚与
  Store 重建都成功，才返回原错误且调用方观察不到部分写入；回滚或重建失败时 `MemoryHub` 进入 poisoned，live 可能暂时保留
  部分变更或事务残留，必须放弃句柄并重新 `open` 继续恢复。全部成功后写 `committed` 清单并清理备份。它保证**成功恢复后只看到批前或批后状态**（不是单次
  文件系统写入）：若进程在批中退出，下次 `open` 在加载 Store 前按清单回滚 `preparing` 或清理 `committed` 备份。
事务清单 v2 增加 `graph/`；旧 v1 的待恢复事务仍按其两个旧目标恢复，不触碰 graph。`doctor` 把 `.agfm-batch-tx`
  残留报告为 `transactions` 问题；显式 `agfm recover` 会正常打开 workspace 完成中断事务恢复后重新体检，
  并在 `--json` 的 `recovered_transactions` / 人类输出中列出打开前发现的残留（`doctor` 保持只读）。
  回滚 / 重载失败时 hub 进入 poisoned。
  协议 v7 的 `write_batch` 命令调用同一个核心事务（受当前策略的 `max_batch_operations` 与写侧配额约束；0.8.1 起
  `ScopedEngineMemory` 的 `Remember` 项声明确认字段也按上述 `confirm` 规则预检）：
  `BatchWriteParams` 支持 `remember` / `record_episode` / `remove_knowledge` / `remove_episode`，删除结果分别返回
  `knowledge_removed { doc_id, removed }` / `episode_removed { episode_id, removed }`；不存在是成功的 `removed:false`。
  协议 v6 引入（v7 保留）`upsert_concept` / `relate` / `remove_concept` / `unrelate`，把核心图 batch 暴露出来：
  outcome 分别为 `concept_upserted { concept }` / `relation_related { relation }` / `concept_removed { concept_id, removed }` /
  `relation_unrelated { relation_id, removed }`；同批后面的 `relate` 可见前面新增概念，缺失目标 `removed:false`。
  Rust 侧 `ScopedEngineMemory` 也开放 `write_batch`：经 `MemorySession::write_batch` 逐项预检，越权整批拒绝，
  通过后走同一个核心事务。令牌作用域同样支持图 batch：`UpsertConcept` 按目标命名空间、`Relate` 按起点概念所在
  命名空间、`RemoveConcept` 按虚拟可见概念的命名空间、`Unrelate` 对当前已存在关系按其命名空间检查 `write`；
  后续图操作可见本批此前的新增 / 删除。预检放行后若核心图语义失败（端点缺失、跨命名空间、自环等）也整批回滚。
  宿主管理命令仍不接受能力令牌。
- **批事务边界**：包含知识 / Episode / 概念关系图的写入与删除，不包含上下文、归档、访问审计、快照、决策、行为、检查点或
  其它 Store；空批是成功的空报告且不落盘；`max_batch_operations` 按输入条数在准备事务前检查（删除与图操作也计数）。
  批前备份是明文完整目录副本，大 workspace 上批量操作会有与涉及目录同量级的额外 I/O / 空间成本，不是批量 WAL / 增量日志。
  **高水位只检查批入口一次（0.8.2）**：复制备份前测量一次；事务中的逐项核心写不再因自己刚创建的 `.agfm-batch-tx` 副本而触发第二次
  准入拒绝。入口低于门槛的单次批可以按约定跨线；批内 `QuotaPolicy` 仍逐项精确检查，批成功 / 回滚 / 重载完成后下一次独立增长写重新准入。
- **poisoned 加固**：0.6.0 起恢复 / 清空事务回滚失败会使 hub 隔离；0.8.0 把 `close` 也纳入 `ensure_usable` 检查。
  通过 `MemoryHub` 的改变状态 API（stage、remember、更新 / 删除、记录、上下文、批写、检查点、clear_all、close 等）
  返回 `Io` 错误并保留原因；读取 / 统计 / `doctor` 仍可诊断。**0.8.1 起** poisoned 之前已建立的原生 `MemorySession`
  也在每个写入 / 删除前检查 `ensure_usable`，不能继续单条修改；`write_batch` 与 `ScopedEngineMemory` 同样拒绝。
  宿主仍应丢弃 hub 与所有旧会话并重新 `open` 才继续写入（重新打开会恢复未完成事务）；只读诊断可继续。
  **0.8.2 的早退与补偿**：所有 `MemorySession` 变更方法在查询目标前先检查 poisoned，目标不存在也返回 `Io`（不是 `NotFound` / `removed:false`）。
  `stage` 写上下文失败后若 staging 截断回滚本身失败，hub 也会 poisoned 并返回组合 `Io`；那行未进入上下文的 staging 记录保留供诊断 /
  显式清理，重开不会自动猜测删除。普通上下文失败且补偿成功时仍只返回原错误、hub 不 poisoned。

---

## 15. 预算证据回忆（0.9.0）

**定位**：`recall_evidence` 是只读的“把该想起什么装进上下文”的组合层。它不新增存储、不调用模型、不写盘、
不替代 `search` / `search_passages` / Episode 检索 / 图联想；它一次取四路候选，统一评分后装入 token 预算。
推理、摘要或训练 reranker 仍由宿主完成；核心只提供确定性、可复算的选择契约。

### 15.1 Rust API 与选项

- 全权：`MemoryHub::recall_evidence(query, &EvidenceOptions) -> Result<EvidencePack>`。
- 受限：`MemorySession::recall_evidence(query, &EvidenceOptions)`，语义与普通检索相同但先查会话有效和显式命名空间的 `read`；
  未指定命名空间时只在令牌授权集合内取四路候选，不报告隐藏命中数量，不返回隐藏正文、图路径或概念。
- `EvidenceOptions::new(token_budget)` 必填预算且必须 `> 0`；其余默认：
  `top_k=12`（最终条数上限）、`candidate_limit=32`（**每个来源**候选上限）、`namespace=None`、`mode=Hybrid`、
  `query_vector=None`、`include_archived=false`、`required_tags=[]`、`include_passages/include_episodes/include_graph=true`、
  `graph_max_hops=2`、`passage_chars=400`、`passage_overlap=80`、`now=None`、`recency_half_life=None`、
  默认权重见下。提供 builder：`top_k / candidate_limit / namespace / mode / query_vector / include_archived /
  require_tag(s) / include_passages / include_episodes / include_graph / graph_max_hops / passage_window /
  now / recency_half_life / weights`。
- 整条知识始终是候选；其余三路可关闭。`query.trim()` 为空或任一数值 / 权重非法返回 `InvalidInput`（协议 `invalid_input`）。
  这里的 `now`、半衰期、Episode `occurred_at` 与 `last_reinforced_at` 都是宿主定义的**逻辑时钟**，不读取系统时间。
- `namespace` 限定单命名空间并传给四路；`required_tags` 为 trim 后精确 AND，知识和 Episode 沿用各自检索规则，图关联知识在关联结果上同规则过滤。
  `include_archived` 只影响知识、passage 与图关联；Episode 始终只取 Active，不回忆撤回 / 更正历史。没有分类过滤、显式图种子或旧候选游标。

### 15.2 四路候选

1. **Knowledge**：按本次 `mode` / 可选 `query_vector` 的普通知识检索取 `candidate_limit` 条，文本为完整 `doc.text`。
2. **Passage**：独立按 `SearchMode::Bm25` 取至多 `candidate_limit` 个固定窗口，与整条检索是否用 hybrid / vector 无关；
   `passage_chars` / `passage_overlap` 沿用既有窗口约束。窗口文本保持原文与精确 UTF-8 字节偏移，不做语义分块。
3. **Episode**：普通 Episode BM25 检索取 `candidate_limit` 条 Active 结果，文本为完整 `episode.summary`。
4. **GraphKnowledge**：由同一文本查询做图联想取至多 `candidate_limit` 条知识，文本为完整知识正文；附带最高分命中概念与
   该概念在本次遍历中的最佳路径。没有到达知识（只有中间概念）时不生成图证据。

每个来源独立归一化：`relevance = raw_relevance / 本来源本次候选最高 raw`，范围 `[0,1]`；原始分为该通道的检索分
（普通检索最终分 / passage 最终分 / Episode BM25 / 图关联分），只在同通道同查询内可比。后续跨来源比较来自统一信号与权重，不是原始 BM25 可直接比较。
相似度通道已在既有检索内应用；本层不再改写它们的排序。

### 15.3 可解释评分

`EvidenceWeights { relevance, importance, trust, confidence, recency }` 默认
**0.65 / 0.15 / 0.10 / 0.05 / 0.05**；可替换，要求每项有限非负且和大于 0，总分除以本次权重和，因此落在 `[0,1]`。

- `relevance`：上述来源内归一化。
- `importance`：`(clamp(importance,1,5) - 1) / 4`。
- `trust`：知识文档（含 passage / 图关联）用既有 `trust_weight()`；Episode 没有来源治理，固定中性 `0.5`。
- `confidence`：知识显式 `confidence`（缺省中性 `0.5`）；Episode 固定中性 `0.5`。知识渠道 clamp 到 `[0,1]`。
- `recency`：仅当同时提供 `now`、`recency_half_life > 0` 且候选有逻辑锚点时计算
  `exp(-max(0, now - anchor) * ln(2) / half_life)`；知识锚点为 `last_reinforced_at`，Episode 为 `occurred_at`。
  缺 now / 半衰期 / 锚点均为中性 `0.5`。未来锚点按年龄 0 处理为 `1.0`。

`EvidenceItem.score` 同时给出 `raw_relevance / relevance / importance / trust / confidence / recency / total`。
`reasons` 首项恒为来源理由（`direct_knowledge_match / passage_match / episode_match / graph_association`），随后按实际信号追加：
非 Episode 且 trust=1 为 `verified_source`、重要度至少 4 为 `high_importance`、来源知识 pinned 为 `pinned`、
confidence 至少 0.8 为 `high_confidence`、真正计算出的新鲜度至少 0.75 为 `recent`。这些是解释标签，不暗中改变权重。
图证据另有 `matched_concepts` 与 `graph_path`。

### 15.4 确定性装入与预算边界

候选按 `score.total` 降序，再按来源优先级 `Knowledge → GraphKnowledge → Episode → Passage`、稳定 ID、字节偏移、正文排序，
随后**单趟贪心**：

1. 同一 `doc_id` 只接受第一个入选粒度（整条知识、图关联或单个 passage 三选一）；同一 Episode 只取一次。未选中的重复候选计入
   `omitted_duplicates`。整条知识因预算被跳过**不**占用该文档名额，所以后续能装下的 passage 仍可入选。
2. 已达到 `top_k` 后其余候选计入 `omitted_by_limit`。
3. 条目估算代价为 `util::estimate_tokens(item.text)`，是应用估算器（中文约 1.5 字符/token、其它约 4 字符/token），不是模型真实 tokenizer；
   引用、理由、JSON 信封等元数据**不计入**预算。
4. 若当前剩余预算不够则跳过并计入 `omitted_by_budget`，继续尝试更小候选。因此大知识项可让位给匹配 passage 或更低分小项。

结果 `used_tokens = Σ item.token_estimate` 恒不大于 `token_budget`，`remaining_tokens` 为差；空命中不凑数。
`candidates_considered` 是参与评分的候选数（同文档多粒度尚未去重），其它三个 `omitted_*` 是贪心遍历时的跳过计数，四项互斥且穷尽：
`items.len() + omitted_by_budget + omitted_by_limit + omitted_duplicates = candidates_considered`。预算不足的大项被跳过不占文档名额，
之后同文档小项可以入选。这是确定性贪心，不保证 0/1 背包全局最优，也不声称
不同来源的分数是概率。相同输入、逻辑时钟与 workspace 状态重复调用得到相同 `EvidencePack`；它是只读调用，不改变查询缓存以外的状态。

### 15.5 引用、预算与调用示例

- `EvidenceCitation`：知识 / 图关联有 `document_id`，Episode 有 `episode_id`，均有 `namespace`；仅 Passage 另有
  `byte_start / byte_end`（原文 UTF-8 字节半开区间，可直接和知识正文核对）。正文直接放在 `item.text`。
- `EvidencePack` 回显 `query`（trim 后）、`token_budget / used_tokens / remaining_tokens`、`weights`、四项计数与已选 `items`。
- 调用：`hub.recall_evidence("部署窗口", &EvidenceOptions::new(1200).include_graph(false).now(100).recency_half_life(50))?`。
- CLI：`agfm evidence "部署窗口" --token-budget 1200 --top-k 8 --namespace ops --no-graph --now 100 --recency-half-life 50`。
  加全局 `--json` 输出完整 `EvidencePack`；人类模式逐条显示分数分解、token、引用、理由、图路径与正文。
  受令牌限制的 CLI 仅允许 `evidence` 在令牌可读命名空间内工作，并沿用能力令牌命令白名单。
- 协议 v8 的只读 `recall_evidence` 返回 `result.kind = "evidence_recalled"` 与 `result.pack`；字段与核心一一对应，
  完整请求字段、错误码与作用域语义见 [协议参考](PROTOCOL.md)。默认 / 可选字段缺失都保持既有只读行为，不修改数据。

### 15.6 不承诺什么

- 不生成新知识、不自动巩固、不解冲突、不修改 confidence / importance，也不根据过去命中自动强化。
- 不提供摘要式压缩、模型 tokenizer、LLM rerank、查询改写、多轮召回、语义 passage 或跨查询去重；知识正文超预算时只可能由已有的匹配固定窗口
  或后续较小候选替代，不会把整条知识偷偷截短。预算极小而所有候选都超限时返回空包并如实报告 `omitted_by_budget`。
- passage 是词面检索，纯向量查询仍会额外尝试查询文本的 BM25 passage（可用 `include_passages(false)` 关闭）；
  Graph 种子来自查询文本匹配的既有概念，不增加显式种子入口。
- 不保证跨来源公平配额或背包最优；宿主需根据真实模型 tokenizer 在估算预算外留安全余量。

---

## 16. 派生记忆证据审计与显式隔离（0.10.0）

**定位**：Episode 撤回 / 更正后，之前显式巩固出的知识仍是独立记录，不会自动被改写；`recall_evidence` 也不会替宿主判断事实真假。
本节提供显式的来源失效检查：`audit_derived_memory` 只读地回答“哪些知识引用了非 Active 或缺失的 Episode”，
`quarantine_invalid_derived_memory` 由宿主决定是否把受影响的 Active 知识软归档隔离。它不生成新知识、不取代知识正文，也不删除证据。

### 16.1 只读审计

`MemoryHub::audit_derived_memory() -> DerivedMemoryAudit` 扫描全部知识（含 Archived），只看
`Evidence.kind == "episode"` 的引用；其他 kind（如 `web`）与没有 Episode 引用的普通知识不参与。

- 引用事件存在且 `EpisodeStatus::Active`：计入 `active_references`，不进入 affected。
- 事件 `Retracted`：`DerivedEvidenceIssue.state = DerivedEvidenceState::Retracted`，`superseded_by = None`。
- 事件 `Superseded`：状态为 `DerivedEvidenceState::Superseded`，`superseded_by` 是替代它的新 Episode ID。
- 引用 trim 后找不到事件或为空白：状态为 `DerivedEvidenceState::Missing`，表示悬空证据引用。

`DerivedMemoryAudit` 字段：`scanned_documents`（知识总数）、`episode_references_checked`（Episode 引用总次数，含重复与有效）、
`active_references`（仍有效次数）、`affected`（至少一个失效引用的文档，按 `doc_id` 排序）。`DerivedMemoryImpact` 字段：
`doc_id / namespace / category / status / evidence`；`evidence` 是该文档的失效问题，按 Episode ID 排序去重，重复引用不重复报问题。
知识可以有混合证据：一条有效、一条缺失时仍列入 affected，但只报告失效项，原证据链全部保留。

审计不写盘、不调用 Episode 检索 / 图关联 / 模型，不改知识或 Episode 状态，也不检查正文真假。Active 来源只说明证据链目前仍有效，
不是“正文一定正确”的保证。审计会看所有命名空间与归档文档，因此是宿主全权管理操作，不开放给受限会话。

### 16.2 显式隔离

`MemoryHub::quarantine_invalid_derived_memory() -> Result<DerivedQuarantineReport>`：

1. 重新执行审计，报告里的 `audit` 是**动作前快照**。
2. 只选 `audit.affected` 中 `status == Active` 的文档；已在 Archived 的受影响项计入 `already_archived`，不重复写。
3. 对每个 Active 受影响文档，把 `status` 设为 `Archived`，`revision + 1`，追加一条 `KnowledgeChange`，`reason` 为
   `derived_evidence_invalidated`、`previous_text = None`。**正文、完整证据链、来源、provenance、verified、confidence、importance、
   pinned、TTL 与生命周期锚点均保留**；没有删除、没有撤销验证、没有自动“降权”。
4. `DerivedQuarantineReport.quarantined` 只列本次实际改动的文档 ID（排序），没有主动修改的受影响文档进入 `already_archived`。

隔离是软归档：默认知识检索、passage 与 `recall_evidence` 不再取用；显式 `get_knowledge` / `list_knowledge` 或
`SearchOptions::include_archived(true)` 仍可检查，便于审计。用 `update_knowledge_metadata(doc_id, KnowledgeUpdate::new().activate())`
可以恢复 Active，但它不会修补证据；下一次审计仍会命中。要修复应改写 / 确认知识、补充有效证据或删除，均由宿主决定。

**幂等与失败边界**：第二次隔离通常返回 `quarantined = []`、`already_archived = 受影响且已归档数`，revision 不再变化。
每个文档单独原子写；若中途 I/O 或配额失败会返回错误，先前已归档项不回滚。方法是可安全重试的：已归档项将被跳过，最终可推进到全部处理。
隔离写入走当前配额与 workspace 准入；若所有受影响项都已 Archived 或没有 affected，不进行增长写、不要求高水位余量。
毒化 hub 仍拒绝变更；单独 `audit_derived_memory` 是只读诊断，仍可读取内存状态。

### 16.3 源头更正 / 撤回与调用方式

- `retract_episode` / `correct_episode` 保持只改 Episode 层的既有契约，**不会隐式修改知识**。宿主在源头变更后调用
  `audit_derived_memory` 查看影响，再决定 `quarantine_invalid_derived_memory`。如果新事件替代旧事实，可对新事件显式调用
  `remember_from_episode` 生成修正知识；它仍走既有相似 / 冲突确认闸门（例如相近正文可能需 `.confirm(true)`）。
- 删除 Episode 后引用不会级联删除；下一次审计把它列为 `Missing`，由宿主修复或清理悬空引用。更正后的旧事件为 `Superseded`，
  新事件仍 Active；仅引用新事件的新知识不会被连带隔离。
- CLI：`agfm derived audit`（只读）；`agfm derived quarantine`（显式软归档）。全局 `--json` 分别输出完整
  `DerivedMemoryAudit` / `DerivedQuarantineReport`；人类模式列出扫描数、受影响文档、问题状态与替代事件。
  两者不接受 `--token` / `AGFM_TOKEN`，属于宿主管理命令。
- 协议 v9：无参数 `audit_derived_memory` → `result.kind = "derived_memory_audited"`，含 `result.audit`；
  `quarantine_invalid_derived_memory` → `result.kind = "derived_memory_quarantined"`，含 `result.report`。
  只在全权 `EngineMemory` 开放；`ScopedEngineMemory` 无论持有何种命名空间权利均得到 `permission_denied`。

### 16.4 不保证什么

- 不自动传播、不自动改写、不自动恢复；审计只沿已有 Episode 证据引用，不解析自然语言或推断未记录的依赖。
- 不是级联删除、不是跨文档事务、不新增隔离原因字段 / schema；隔离原因仅写在既有 `changes` 审计轨迹中。
- 不处理主张级时间区间、撤回后过期事实的时间点查询、跨版本擦除，也不自动调整 verified / confidence / importance。

## 17. 0.11.0 未发布增量：主张时间、维护、质量与擦除

本节描述当前本地源码，不表示 0.11.0 已发布。稳定安装示例和已发布能力仍以 0.10.0 为准。

### 17.1 主张级时间语义

- `RememberRequest` / `KnowledgeDoc` 可选 `claim_key`、`valid_from`、`valid_until`、`supersedes`，普通知识保持省略。
  `valid_from` 含端、`valid_until` 不含端；逻辑时钟由宿主提供，不读系统时间。
- 同一命名空间规范化后的 `claim_key` 是单值槽位。新断言须显式 `supersedes` **当前链尾** 并给 `valid_from`；不能分支、
  回写旧链尾、早于旧下界或跨命名空间 / 跨槽位取代。新文本不会原地改写旧文档；显式取代不再要求额外相似冲突 `confirm`。
- `SearchOptions::as_of(t)`、`EvidenceOptions::as_of(t)`、CLI `recall/passage/evidence --as-of T` 只取该时刻有效版本。
  取代自新版本 `valid_from` 起永久遮蔽旧值，新版本过期不复活旧值。无 `as_of` 时默认隐藏已被取代旧版，但不按区间判断到期。
- `MemoryHub::claim_timeline(namespace, claim_key)` / CLI `timeline` / 协议 `claim_timeline` 返回旧到新的完整链，
  含归档与已取代版本，标明 `superseded_by`；槽位不存在返回空集。不是模型推理或矛盾检测。

```bash
agfm remember "服务默认端口是 8080" --category ops --doc-id port-v1 --claim-key service.port --valid-from 0 --valid-until 20
agfm remember "服务默认端口是 8443" --category ops --doc-id port-v2 --claim-key service.port --valid-from 10 --supersedes port-v1
agfm recall "服务默认端口" --as-of 15 --mode bm25
agfm timeline service.port --namespace default
```

### 17.2 显式确定性维护

- `MemoryHub::run_maintenance(&MaintenancePolicy) -> Result<MaintenanceReport>`；CLI `maintain --policy FILE`；协议 `run_maintenance`。
  策略 JSON 形状为 `{now, consolidation?, lifecycle?, quarantine_invalid_derived}`，未启用的步骤 `None`。
- 固定顺序：失效 Episode 来源的 Active 派生知识软归档隔离 → 显式 Episode 巩固（不自动确认冲突）→ 生命周期衰减 / TTL 软归档。
  不启动后台线程、不读墙钟、不调用模型、不自动硬删除。各步不是全局事务，失败后可重试；不是自动调度器，宿主定时调用。
- `MaintenanceReport` 保存各步原报告；CLI / 协议 `--json` / reply 可直接读取。详细策略字段见协议参考与 Rust API 文档。

### 17.3 可重复质量评估

- `run_memory_quality_suite(&empty_workspace)` 或 `cargo run --example memory_quality -- --json` 在空 workspace 写入固定语料。
  报告 `correct_injections`、`omissions`、`stale_reuses`、`recurrences`、`irrelevant_items`、`noise_rate_bps`、
  `poison_exposures`、`poisoning_precedence_violations` 与 `passed/failures`。故意遗漏探针使健康基线遗漏为 1。
- 这是确定性黑盒回归基准（当前契约 `agfm-memory-quality-v1`），不是统计显著实验、语义裁判、线上 SLA 或所有提示注入检测器。
  当前固定语料噪声 8/12 项（6667 bps）如实公开，不隐藏失败；健康不变式为过时复用 / 复发 / 投毒越序均为 0。

### 17.4 定向硬擦除与统一残留报告

- `MemoryHub::erase_knowledge(doc_id)`、CLI `erase DOC_ID`、协议 `erase_knowledge` 是不可逆硬擦除，不是软归档。
  删除活文档，移除其它知识中对它的证据引用，并清空指向它的 `supersedes` 反向引用（保留后续正文和有效期）。
- 含目标 ID 的快照整份删除；检查点历史任一命中就保护性清空全部；staging / archival / 访问审计 / 上下文 / Episode / 图 /
  workflow 日志命中时整类清除。`ErasureReport` 逐项报告数量与删除的快照 / 检查点；这些是隐私优先的超集清除，可能影响无关记忆。
- 末尾扫描 workspace 常规文件得到 `residual_files`；只有空且活文档 / 引用不再命中才 `verified_clean=true`。未知导出等残留
  不会被偷偷假装清零：CLI 在非干净时输出报告并以退出码 **3** 结束，调用方须清除后重试。重复擦除安全。
- 不控制 workspace 外的备份 / 导出 / 系统日志，也没有跨主体语义级联 / 按人主题编排或不可逆加密粉粹。协议只对全权句柄开放，
  令牌作用域及 CLI `--token` 一律拒绝。发布前完整边界见 [0.11.0 开发说明](release-notes-agfm-core-v0.11.0.md)。
