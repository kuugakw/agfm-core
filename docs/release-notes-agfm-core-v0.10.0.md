# AGFM Core 0.10.0 — 派生记忆的证据审计与显式隔离

发布日期：2026-12-29。上一发布：0.9.0。本版补的是“源头撤回 / 更正之后，据此形成的知识怎么办”：
新增只读审计与显式、幂等的软归档隔离。它不新增存储字段、不调用模型、不把任何推断当成事实改写。
核心与随源码协议 crate 均为 **0.10.0**（后者仍 `publish = false`），FFI 预览仍 0.1.0，磁盘 schema 仍为 **6**。
**线协议提升到 v9，v1–v8 请求被 `unsupported_protocol_version` 拒绝。**

## 为什么需要它

0.4.0 起 Episode 可被撤回或用新事件更正，显式巩固会保留 `Evidence { kind: "episode", reference: episode_id }`；
0.9.0 的 `recall_evidence` 又会把知识作为证据注入上下文。但已有实现不会因为来源事件变成 Retracted / Superseded 就自动改写巩固出的知识。
知识是宿主确认过的独立记录，直接级联改写会越过确认与审计边界；完全沉默又会让失效来源继续支撑“当前事实”。

0.10.0 把这两个动作分开：**审计说清楚哪里受影响，隔离由宿主显式决定**。核心不猜正文是否仍然正确，只按现有证据引用契约发现来源已不再 Active。

## 新增

- **只读审计** `MemoryHub::audit_derived_memory() -> DerivedMemoryAudit`：
  扫描所有知识文档（含归档）的 `Evidence`，只检查 `kind == "episode"` 的引用。
  - 来源 Episode 仍为 Active → `active_references` 计数，不是问题；
  - Retracted → `DerivedEvidenceState::Retracted`；
  - Superseded → `DerivedEvidenceState::Superseded`，并带 `superseded_by` 指向替代事件；
  - 找不到事件或引用为空白 → `DerivedEvidenceState::Missing`（悬空引用）。
  同一文档的重复引用不会重复报告问题；`DerivedMemoryAudit` 给出 `scanned_documents / episode_references_checked /
  active_references / affected`。`DerivedMemoryImpact` 带文档 ID、命名空间、分类、审计时状态与排序后的失效 `evidence`。
  审计不写盘、不改状态、不调用 `consolidate_episodes`，也不检查 `web` 等非 Episode 证据的语义。
- **显式隔离** `MemoryHub::quarantine_invalid_derived_memory() -> Result<DerivedQuarantineReport>`：
  先重新审计，只对 `status == Active` 且仍有失效 Episode 证据的知识软归档。保留正文、证据链、来源、verified、confidence、
  重要度、pinned、TTL 等全部治理字段；只把 `status` 改成 `Archived`，`revision + 1`，追加
  `KnowledgeChange.reason = "derived_evidence_invalidated"`，不删除证据也不撤销 `verified`。
  `DerivedQuarantineReport { audit, quarantined, already_archived }` 的 `audit` 是动作前快照；`quarantined` 只列本次实际修改的
  Active 文档，已有 Archived 的受影响项计入 `already_archived`。再次调用返回空 `quarantined`，不会重复递增 revision。
  软归档后默认知识检索、passage 与证据回忆不再取用它；`include_archived(true)` / 显式读取仍可检查。可用
  `update_knowledge_metadata(doc_id, KnowledgeUpdate::new().activate())` 恢复；恢复不会修补证据，下次审计仍会命中。
- **公开类型**：`DerivedEvidenceState`、`DerivedEvidenceIssue`、`DerivedMemoryImpact`、`DerivedMemoryAudit`、
  `DerivedQuarantineReport`，均从 `agfm_core` 根导出。
- **CLI**：`agfm derived audit` 只读预览；`agfm derived quarantine` 显式软归档并以同样 JSON / 人类摘要报告。
  `--json` 分别输出 `DerivedMemoryAudit` / `DerivedQuarantineReport`。二者是宿主管理命令，带 `--token` / `AGFM_TOKEN` 会被拒绝。
- **协议 v9（共 25 个命令）**：新增无参数 `audit_derived_memory`、`quarantine_invalid_derived_memory`，成功 `result.kind` 分别为
  `derived_memory_audited { audit }`、`derived_memory_quarantined { report }`。只在全权 `EngineMemory` 开放；
  `ScopedEngineMemory` 一律 `permission_denied`，不因令牌持有某命名空间 read / write 而放宽为跨层管理权限。
  C ABI 预览与头文件注释同步报告 v9。

## 边界与不保证

- **审计只证明证据链状态，不证明正文真假**。引用 Active 事件不代表知识仍正确；无 Episode 引用的普通知识不在本功能范围内。
  一条知识有混合证据时，只要有任一失效引用就成为 affected，但仍保留全部证据链接；宿主需查看报告决定恢复、改写或删除。
- **不自动传播、不自动重写**：`retract_episode` / `correct_episode` 不隐式修改知识。宿主在源头变更后调用审计并决定是否隔离；
  也可以结合显式 `remember_from_episode` 用修正后的事件生成新知识。已有确认闸门仍生效（例如相近正文可能需要 `.confirm(true)`）。
- **缺失引用单独报告**：删除 Episode 不会级联删除或隔离知识，之后审计把它列为 Missing，供宿主修复或清理悬空引用。
- **不是事务级批回滚**：隔离对每篇文档单独原子写；若中途 I/O 或配额失败会返回错误且先前已归档项不回滚。操作可安全重试，
  已完成项会跳过，因此最终会推进到所有受影响 Active 文档都被隔离。没有新增隔离原因字段或 schema；原因只写入既有 `changes`。
- **仍待后续**：主张级有效区间 / 时间点查询、结构化冲突判定、自动巩固或遗忘、完整擦除语义、真实模型 tokenizer / 质量基准均未在本版实现。
  本版没有改变 0.9.0 证据回忆的评分、预算和选择语义，也不新增 schema 或迁移。

## 兼容与验证

- 线协议使用者需把 `protocol_version` 从 8 改为 9；旧 v1–v8 请求被拒绝。既有 v8 命令与 JSON 字段保持；
  消费 `EngineCommand` / `EngineReply` 的 Rust 无通配穷举匹配要处理新增两个命令及两个结果。
- 磁盘 schema 6 不变，0.9.0 workspace 直接可用；新增公开函数 / 类型不改既有 API。审计读取所有文档（含归档），
  需要宿主全权，因此不是受限会话可调用的读接口。
- 新增 `tests/derived_memory.rs` 3 项（撤回的只读审计 → 幂等隔离 → 可逆恢复、更正后 Superseded 与替代来源、缺失 / 混合 / 非 Episode 引用），
  `tests/cli_derived.rs` 2 项（JSON / 人类输出、幂等、令牌拒绝）与协议第 12 个集成测试（全权与作用域拒绝）。
- Windows + Rust 1.100.1：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` 通过，共 **285** 项：62 单元、197 core 集成、10 core 文档、12 协议集成、2 协议文档、2 FFI 集成。
  FFI 真实 DLL 的 Python ctypes 烟测报告 protocol_version=9。
