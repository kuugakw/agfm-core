# AGFM Core 0.9.0 — 预算受限的跨层证据回忆

发布日期：2026-12-29。上一发布：0.8.2。本版新增只读的 `recall_evidence`，把“各层分别查得到”推进为“在有限上下文里组织可解释证据”。
核心与随源码提供的协议 crate 均为 **0.9.0**（后者仍 `publish = false`），可选 C ABI 预览仍为 `agfm-core-ffi` 0.1.0；
磁盘 schema 仍为 **6**。**线协议提升到 v8，v1–v7 请求被 `unsupported_protocol_version` 拒绝。**

## 新增什么

- **原生 Rust API**：`MemoryHub::recall_evidence(query, &EvidenceOptions) -> Result<EvidencePack>` 与
  `MemorySession::recall_evidence(...)`。公开类型：`EvidenceOptions`、`EvidencePack`、`EvidenceItem`、`EvidenceCitation`、
  `EvidenceScore`、`EvidenceWeights`、`EvidenceKind`、`EvidenceReason`。
- **四路候选、一次回忆**：知识整条（沿用指定 hybrid / bm25 / vector 模式与可选外部查询向量）、固定窗口 BM25 passage、
  Active Episode、概念图关联知识。`include_passages / include_episodes / include_graph` 可分别关闭，整条知识始终参与。
  `candidate_limit` 是每个来源的候选上限，默认 32；最终条数 `top_k` 默认 12。
- **可解释评分**：每个来源先以本次最高原始分归一化，再按 `relevance / importance / trust / confidence / recency` 加权。
  默认权重 `0.65 / 0.15 / 0.10 / 0.05 / 0.05`，可传 `EvidenceWeights` 替换（有限、非负、和大于零），总分除以权重和并在 `[0,1]`。
  `EvidenceScore` 同时保留 `raw_relevance`、全部归一化信号与 `total`，不把不同来源的原始检索分声称成同一量纲或概率。
  confidence / trust 缺省或 Episode 使用中性 `0.5`；recency 仅在同时给出逻辑 `now`、`recency_half_life > 0` 且候选有锚点时按半衰期计算，
  否则为 `0.5`；未来锚点按年龄 0 处理。
- **理由与引用**：基础来源理由之外，按实际信号给出 `verified_source`、`pinned`、`high_importance`、`high_confidence`、`recent`。
  每条证据带命名空间与知识 / Episode 引用；passage 另带原文精确 UTF-8 字节半开区间。图关联带命中的概念 ID 与最佳路径。
  `EvidencePack` 回显预算、用量、剩余、权重及 `candidates_considered / omitted_by_budget / omitted_by_limit / omitted_duplicates`。
- **确定性预算装入**：按总分、来源优先级、稳定 ID / 偏移 / 正文排序后单趟贪心；`token_estimate = util::estimate_tokens(text)`，
  元数据与引用不计入，`used_tokens = Σ token_estimate <= token_budget`。同一文档只取一个最佳粒度，同一 Episode 只取一次；
  整条知识过大被跳过时不占文档名额，后续能装下的 passage 可以入选。未选原因互斥穷尽，不凑满 top_k，也不悄悄截短原文。
  这是确定性贪心，**不保证背包全局最优**；没有新增模型 tokenizer、摘要、查询改写、rerank 或自动巩固。
- **令牌作用域**：受限会话与 `ScopedEngineMemory` 开放只读 `recall_evidence`。限制在核心 `MemorySession`：复核会话有效性，
  显式指定范围外命名空间先拒绝并审计，未指定时四路候选 / 图遍历都只使用可读集合；不报告 hidden 数量，不泄露隐藏正文、引用或路径。
- **CLI**：`agfm evidence <query> --token-budget N`，可选 `--top-k / --candidate-limit / --namespace / --mode / --include-archived /
  --tag / --no-passages / --no-episodes / --no-graph / --graph-max-hops / --passage-chars / --passage-overlap / --now /
  --recency-half-life`。`--json` 输出完整 `EvidencePack`；人类输出显示总预算、分数分解、理由、引用、图路径与正文。
  `evidence` 属于令牌可用命令白名单。CLI 不暴露权重、外部查询向量或显式图种子，这些用 Rust / 协议。
- **协议 v8**：新增 `op: "recall_evidence"`、`RecallEvidenceParams` 与成功结果
  `evidence_recalled { pack }`，共 **23** 个命令。旧 v7 命令 / 字段语义保持；C ABI 预览与头文件注释同步为 v8。

## 为什么这样取舍

0.8.2 及以前已有 BM25、哈希 / 外部向量、固定窗口 passage、Episode 检索、图关联、生命周期与来源分，但它们各自返回通道内结果。
`ContextWindow` 只是按 token 上界维护的近期窗口；跨层去重、比较、引用与预算选择此前由宿主自行拼装。0.9.0 将这部分做成不写盘、
不调用模型、可由宿主复算的核心原语：它决定“哪些证据进入上下文”，不替宿主推理、总结或学习。

本版没有尝试一次补齐更强的语义冲突判定、自动巩固、主张级时间语义、跨版本擦除或长期记忆质量基准；这些仍是开放问题，见
[设计说明 §7](DESIGN.md#7-后续工作开放问题)。尤其地，`recall_evidence` 不会自动改写知识或 confidence，也不是“越用越准”的学习系统。

## 兼容与升级

- **线协议必须改为 8**：v1–v7 请求 / 响应都会被拒绝；协议 crate 与核心版本均为 0.9.0。消费 `EngineCommand` / `EngineReply` 的 Rust
  代码若做无通配穷举匹配，需要处理新增的 `RecallEvidence` / `EvidenceRecalled`。新增的选项 / 结果类型不改变既有命令的 JSON 字段；v7
  的确认字段权限、错误脱敏、poisoned / 批事务边界原样保留。
- **磁盘和既有 API**：schema 6 无迁移，0.7.0–0.8.2 workspace 可直接打开；已有 `search` / `search_passages` / Episode / 图联想、
  生命周期与事务行为不因新 API 而改变。`recall_evidence` 只读，不写磁盘、不改配额、不生成快照或审计成功读。
- **升级前**仍建议备份。已有 `agfm-core = "0.8.2"` 依赖应改为 `"0.9.0"`；协议使用者把 `protocol_version` 改为 8。
- **估算预算不等于真实模型预算**：`estimate_tokens` 是相对控制启发式（中文约 1.5 字符/token、其它约 4 字符/token），没有模型的特殊 token。
  调用方应按实际 tokenizer 留余量；refs / reasons / JSON 字段不计入本层预算。
- **边界**：只做词面 passage 与既有 embedding 检索，无语义 chunk；没有分类过滤、显式图种子、查询计划或学习型重排。Passage 始终用
  查询文本的 BM25 窗口，即使整条知识模式为 vector。Episode 始终只取 Active。整条知识 / Episode 超预算时不截短，可能只剩能装下的
  passage，或为空包并报告 omitted_by_budget。

## 文档与验证

- [使用手册第 15 节](USAGE.md#15-预算证据回忆090)：选项默认值、四路候选、完整公式、理由阈值、贪心去重 / 计数、示例与不保证。
  [协议参考](PROTOCOL.md)更新为 v8 / 23 个命令与 `recall_evidence` 字段；[CLI 参考](CLI.md)新增 `evidence` 说明；
  [运行与数据](OPERATIONS.md)、[设计说明 §3.19 / 不变量 40](DESIGN.md)、[OS 方向](OS_DIRECTION.md)与文档索引同步。
- 在 Windows + Rust 1.100.1 上：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` 全部通过，共 **279** 项：62 个单元测试、192 个 core 集成测试、10 个 core 文档测试、
  11 个协议集成测试、2 个协议文档测试、2 个 FFI 集成测试。
- 新增 `tests/evidence_recall.rs` 6 项：四路解释与精确总分、超大知识让位给 exact passage、确定性贪心 / 硬预算 / top_k、
  作用域隔离与越权拒绝、非法参数 / 空结果 / 不写盘、跨层标签过滤。新增 `tests/cli_evidence.rs` 2 项覆盖 JSON / 人类模式、
  分数 / 引用 / 理由、令牌过滤与错误退出；协议新增 v8 作用域测试。FFI 真实 DLL 的 Python ctypes 烟测通过并报告 protocol_version=8。
