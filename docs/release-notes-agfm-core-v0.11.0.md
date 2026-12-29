# AGFM Core 0.11.0（开发中，尚未发布）

> 状态：**未发布**。源码 / Cargo 版本为 0.11.0，磁盘 schema 7，线协议 v10。没有推送版本 tag、没有 crates.io 发布，
> 也没有 GitHub Release。只有在维护者明确说“发”之后才执行发布；在那之前本文件只是 0.11.0 的一部分。

## 已实现的第一部分：主张级时间语义、取代链与时间点查询

- `RememberRequest` / `KnowledgeDoc` 新增可选 `claim_key / valid_from / valid_until / supersedes`；
  写入链新增 builder `.claim_key() / .valid_from() / .valid_until() / .supersedes()`。普通知识不设置这些字段，序列化时省略。
  `valid_from` 是含端、`valid_until` 是不含端；逻辑时钟单位由宿主定义，不读系统时间。
- `claim_key` 在同一命名空间按规范化文本分组为**单值槽位**。第一条可无下界 / 上界；之后的新断言必须用 `supersedes`
  指向当前链尾并给出 `valid_from`。不允许分支、回写旧链尾、早于旧主张下界、跨命名空间 / 跨槽位取代。
  取代是对新主张的显式确认：不再额外要求 `confirm` 来绕过相似文本闸门；普通独立知识仍保留原确认闸门。
- 新主张不原地改写旧文档。给定 `as_of` 时按 `[valid_from, valid_until)` 选择；取代自新主张的 `valid_from` 生效，
  从那一刻起永久遮蔽旧主张（即使新主张后续过期，也不会复活旧值）。默认检索（无 `as_of`）明确隐藏已被后续主张取代的旧文档，
  但仍保留未指定逻辑时间时无法判断是否到期的无取代文档。
- `SearchOptions.as_of(t)` 影响知识检索 / `search_passages`；`EvidenceOptions.as_of(t)` 影响证据包的知识、passage 与图关联候选。
  CLI `recall`、`passage`、`evidence` 均新增 `--as-of T`；核心写入 CLI `remember` 新增 `--claim-key / --valid-from / --valid-until / --supersedes`。
  协议 `RememberParams` 与 `RecallParams` / `RecallEvidenceParams` 增加同名 snake_case 可选字段，旧请求省略行为兼容（v10 需版本号更新）。
- **schema 升为 7**：增加的是可选字段，旧文档缺省为普通无时间知识；现有 schema 6 workspace 打开时由既有升级流程写回 7。
  0.10.0 及更早二进制会因更高 schema 拒绝打开，避免读取后写回时丢字段；发布前应备份。
- 不支持：结构化 subject-predicate-value 查询（`claim_key` 由宿主约定）、多值槽位、时间线合并 / 分支、按事件时间回放 Episode、
  自动推断主张或跨知识矛盾。`as_of` 只作用于知识及知识派生候选，不替换 Episode / 历史审计的原逻辑。

## 已实现的第二部分：显式调用的确定性维护

- 新增 `MaintenancePolicy { now, consolidation?, lifecycle?, quarantine_invalid_derived }` 与
  `MemoryHub::run_maintenance(&policy) -> Result<MaintenanceReport>`。它是**宿主定时调用**的显式入口，不启动后台线程、不读墙钟、不调用模型。
- 每次按固定顺序执行启用的步骤：软归档失效 Episode 来源的 Active 派生知识 → 既有显式 Episode 巩固 →
  既有生命周期软归档（衰减 / TTL）。报告含各步完整报告；未启用为 `None`。默认所有步骤关闭。
- 先验证 lifecycle 策略再执行任何步骤。步骤之间不是全局事务：某步失败即返回错误，先前步骤可能保留，重试幂等 / 可继续。
  “自动巩固 / 遗忘”当前指宿主周期调用该确定性维护例程，非内核自调度；仍不自动确认冲突、不硬删除、不做模型摘要。

## 已实现的第三部分：可重复的记忆质量评估

- 新增 `run_memory_quality_suite(&Path) -> Result<MemoryQualityReport>`、`MemoryQualityMetrics`、固定契约版本
  `agfm-memory-quality-v1`；只接受空 workspace，写入固定语料，不调用模型。`cargo run --example memory_quality -- --json`
  可重复运行，失败时退出码 1。示例不自动执行，也不参与发布包之外的工作流。
- 指标覆盖：预期事实检查 / 正确注入 / 遗漏（含 1 个故意未记录探针，所以健康基线遗漏为 1）、过时排除检查与复用次数、
  更正后复发检查与次数、注入项 / 无关项 / 万分比噪声率、投毒未验证模型文档的暴露次数与越过可信事实的次数。
- 固定语料包含：时间区间取代后的当前与过去查询、相似主题噪声、verified + User 权威事实与未验证 model 高重要度投毒的正面对照、
  Episode 更正后旧派生知识隔离与新事件知识巩固、维护重试不复发、故意省略的探针。健康结果：
  5 次检查 / 4 次正确注入 / 1 次故意遗漏；过时复用 0；复发 0；投毒越序 0。当前固定语料噪声率为 8/12 项（6667 bps），
  作为观测量公开报告而非隐藏或伪称低噪声。
- 限制：是确定性的黑盒回归基准，不是统计显著性实验、模型语义裁判或生产 SLA；投毒只检验可信排序，不声称识别所有提示注入。

## 已实现的第四部分：定向知识硬擦除与统一残留报告

- 新增 `MemoryHub::erase_knowledge(doc_id) -> Result<ErasureReport>`。删除活知识文件（无墓碑），从其它知识证据链中移除
  `reference == doc_id` 的引用并递增其 revision；整份删除 JSON 中包含该 ID 的快照；任一检查点文件包含该 ID 时，
  保护性清空**全部**全量检查点历史（可能包含其它分支副本），避免被分支链阻挡而留下可恢复副本。
- `ErasureReport { doc_id, doc_removed, evidence_references_scrubbed, snapshots_deleted, checkpoint_history_cleared,
  checkpoints_deleted, verified_clean }`，重复调用安全。内存索引 / 查询缓存随删 / 改自动失效；关闭并重新打开后复核。
  测试对 workspace 原文件扫描确认目标标识无残留，并覆盖无关快照不被删除。
- **保护性扩展**：若 staging / archival 历史日志含目标 ID，整批清除并报告文件数；若访问审计自由文本含目标 ID，整份删除审计并报告事件数；
  上下文持久化文件命中时清空上下文。若 Episode 历史命中，保护性清空全部 Episode 并脱去知识中的 Episode 证据引用；若图历史命中，
  保护性清空全部概念 / 关系；workflow 审查 / 行为日志命中分别整批清除。它们都是隐私优先的整类清除，可能删去与目标无关的记录，
  因此每项都在 `ErasureReport` 单独报告，调用方应提前告知用户。命名空间 / 能力授权状态不属于这些清除范围。
- **统一残留报告**：擦除末尾扫描 workspace 常规文件（跳过当前进程独占的空 `.agfm.lock`），`residual_files` 列出所有仍含目标标识的
  相对路径；只有报告为空且活文档 / 证据引用不再命中时 `verified_clean=true`。未知导出等残留不会被偷偷删除或伪称干净；
  调用方应清除后再调用复核。第三方已复制到 workspace 外的导出、备份和系统日志不在本方法控制内，也没有不可逆加密粉粹或按人 / 主题的编排。
- 0.11.0 中所有已实现能力仍属未发布；上述“保护性整类清除”是删除知识时遇到副本的策略，不是独立的整库清理工具。

## 协议 v10 与 CLI / 文档收口

- `PROTOCOL_VERSION = 10`（未发布，共 28 个命令）：在已有主张元数据 / `as_of` 基础上新增宿主管理命令：
  `run_maintenance` → `maintenance_run { report }`；`erase_knowledge` → `knowledge_erased { report }`；
  `claim_timeline` → `claim_timeline { namespace, claim_key, entries }`。作用域 `ScopedEngineMemory` 一律拒绝这些管理命令。
- CLI 新增：`timeline CLAIM_KEY [--namespace default]`（只读完整版本链）；`maintain --policy FILE`（完整 `MaintenancePolicy` JSON，
  未启用步骤 null）；`erase DOC_ID`（不可逆，`--json` 输出 `ErasureReport`，`verified_clean=false` 时退出码 **3**）。
  `remember` 新增 `--claim-key / --valid-from / --valid-until / --supersedes`；`recall` / `passage` / `evidence` 新增 `--as-of`。
  新宿主命令不接受 `--token` / `AGFM_TOKEN`。
- 核心新增 `MemoryHub::claim_timeline` / `ClaimTimelineEntry`；`erase_knowledge` 清空指向已擦除版本的 `supersedes`
  反向引用并报告 `supersedes_references_cleared`；`KnowledgeUpdate::clear_supersedes()` 是显式脱引用手段。
- 文档同步：[协议参考](PROTOCOL.md) v10 命令与安全边界、[CLI 参考](CLI.md) 新命令与退出码、[使用手册](USAGE.md) 第 17 节、
  [CHANGELOG](../CHANGELOG.md) 与本文。最新已发布版仍是 0.10.0。
- 验证：全 workspace **303** 项测试通过（含协议维护 / 擦除 / 时间线 roundtrip、CLI 端到端含退出码 3、核心时间线顺序），
  fmt 与严格 clippy `--all-targets -D warnings` 通过；`memory_quality` 示例输出可重复健康基线。

## 边界与发布状态

- 上述内容全部是本地未发布 0.11.0；**未推送 tag、未发布 crates.io、未创建 GitHub Release**。只有维护者明确说“发”才执行发布。
- 擦除无法控制 workspace 外的备份 / 导出 / 系统日志；调用方必须结合 `residual_files` 与自身保留策略。维护不是后台调度器；
  质量基准不是语义裁判；时间线不推断矛盾；这些边界已在对应文档中明确。
