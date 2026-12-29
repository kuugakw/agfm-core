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

## 尚未完成（仍归 0.11.0）

- 完整擦除语义：跨知识、Episode、图、查询缓存、快照 / 检查点 / 审计 / 导出的可验证硬删除与残留报告尚未实现。
- 长期记忆质量评估：可重复基准与报告（正确性、噪声、过时事实复用、更正后复发、遗漏与投毒）尚未实现。
- 协议 / CLI 的完整维护与时间线命令面、文档全量回头审计和最终发布门禁计数，待以上完成后一起收口。
