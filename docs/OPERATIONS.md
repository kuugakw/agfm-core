# AGFM Core 运行与数据

> 面向使用者 / 部署者。配置、数据目录、持久化保证、体检、兼容与质量门禁。
> 功能语义见 [使用手册](USAGE.md)，命令见 [CLI 参考](CLI.md)，设计取舍见 [DESIGN](DESIGN.md)。
> 文档总索引见 [docs/README](README.md)。

**版本范围**：最新发布 **0.10.0**（核心磁盘 schema **6**，核心 Cargo 版本 **0.10.0**）。0.2.1 是历史发布；0.3.0–0.9.0 已发布（各版本 schema 见发布说明）。0.8.x 补齐配额、事务、协议与错误边界；0.9.0 新增只读的预算跨层证据回忆；0.10.0 新增 Episode 派生知识证据审计与显式软归档隔离（Retracted / Superseded / Missing），不自动改写知识。均不改 schema 6。
0.10.0 源码随附协议 crate `agfm-core-protocol` 0.10.0（`publish = false`，协议 v9，25 个命令）与可选 C ABI 预览 crate `agfm-core-ffi` 0.1.0（`publish = false`）；二者都不单独发布到 crates.io，也不新增核心磁盘格式。0.9.0 的协议源码为 0.9.0 / v8。

> **本地未发布 0.11.0 预览**：Cargo 版本 0.11.0，磁盘 schema **7**，协议 **v10**（28 个命令）；未推送 tag、未发布 crates.io、未创建 GitHub Release。运行与升级行为见[0.11.0 预览指南的兼容与升级](release-notes-agfm-core-v0.11.0.md#兼容与升级)。下面未标预览的行为仍以最新发布 0.10.0 为基线。

## 1. 配置

```rust,no_run
use agfm_core::{Config, MemoryHub, QuotaPolicy};

fn example() -> Result<(), agfm_core::MemoryError> {
let config = Config::new("my_workspace")
    .with_context_max_tokens(8_000)
    .with_context_eviction_ratio(0.5)
    .with_staging_roll_hours(1)
    .with_rag_top_k(5)
    .with_review_high_risk_only(true)
    .with_snapshot_on_context_clear(true)
    .with_retention_days(7)
    .with_conflict_threshold(0.6)
    .with_hybrid_vector_weight(0.5)
    .with_search_cache_entries(32)
    .with_quota_policy(QuotaPolicy::new().with_max_record_bytes(64 * 1024));
let hub = MemoryHub::with_config(config)?;
Ok(())
}
```

| 字段 | 默认值 | 说明 |
|---|---|---|
| `workspace` | `agfm_core_data` | 数据目录 |
| `context_max_tokens` | `128000` | 上下文窗口估算 token 上限，必须 > 0 |
| `context_eviction_ratio` | `0.5` | 超限时一次淘汰最旧内容的比例，`(0, 1]` |
| `staging_roll_hours` | `1` | 流水滚动小时数，`1..=24` |
| `rag_top_k` | `5` | 检索默认返回条数，必须 > 0 |
| `review_high_risk_only` | `true` | `true`：只审查高风险；`false`：中风险也审查 |
| `snapshot_on_context_clear` | `true` | 清空上下文前自动快照 |
| `retention_days` | `7` | 流水文件保留天数；`full_cleanup` 按文件修改时间清理过期文件（跳过当前活动文件） |
| `conflict_threshold` | `0.6` | 同分类相似文本冲突阈值（Jaccard），`0` 关闭相似度拦截（完全同文仍去重） |
| `hybrid_vector_weight` | `0.5` | hybrid RRF 中向量通道权重，`[0, 1]` |
| `search_cache_entries` | `32` | 知识整篇 / passage 检索、Episode 检索与图关联结果各自的内存 LRU 条目上限；`0` 关闭这些缓存及 passage 窗口分词内存索引。各按完整参数 / 可读范围区分，对应数据写入 / 删除 / 撤回 / 更正 / 清空会失效，内存缓存不持久化、不改响应。passage 窗口词频索引可由显式 `MemoryHub::build_passage_index` 另行持久化，不受本项控制，见[使用手册](USAGE.md) |
| `quotas` | `QuotaPolicy::default()` | 0.8.0 写侧配额：知识 / Episode 每命名空间计数、单条与合计持久化字节、批量操作数；各项 `None` = 不限制，`Some(0)` 非法；也可用 `set_quota_policy` 在当前句柄运行时替换。语义见 [使用手册第 14 节](USAGE.md) |
| `persist_quota_policy` | `false` | 启用后 `set_quota_policy` 原子写 `<workspace>/quota_policy.json`，下次同选项打开优先加载它（覆盖 `quotas`）；文件损坏为 `Corrupt`、限额非法为 `Config`。未启用时忽略该文件且不创建 / 改写它。builder `with_quota_policy_persistence(bool)` |
| `workspace_admission_bytes` | `None` | 可选 workspace 高水位准入门槛（常规文件逻辑字节；`Some(0)` 非法）。当前 `workspace_usage().total_bytes >= limit` 时，增长性写入口返回 `QuotaExceeded`；读取、删除 / 清理 / 恢复仍可用。允许单次从线下开始写入跨线，不是硬上限，与 `QuotaPolicy` 独立。builder `with_workspace_admission_bytes(u64)`；CLI 用 `AGFM_WORKSPACE_ADMISSION_BYTES` |

`MemoryHub::with_config` 会先 `validate()`；非法配置返回 `MemoryError::Config`，不会创建半个 hub 或残留锁。

---

## 2. 数据目录与持久化

布局沿用 **0.8.1 起的分区**；最新发布 0.10.0 的 `meta.json` 为 schema 6，本地未发布 0.11.0 为 schema 7（没有新增目录，只增加知识可选字段）。已发布的 **0.2.1** 没有 `episodes/`、`graph/`、`checkpoints/` 与知识生命周期字段。

```text
my_workspace/
├── meta.json                    # {"format":"agfm-core","schema_version":6,...}
├── .agfm.lock                   # 独占锁文件（内容无意义，不要删）
├── context_state.json           # 结构化上下文状态
├── access/                      # 保护域（0.2.0 起）：clear_all 不清
│   ├── namespaces.json          # 命名空间注册表（含 default）
│   ├── capabilities.json        # 令牌元数据 + secret 的 SHA-256（不含明文）
│   └── audit.log                # 命名空间创建 / 签发 / 撤销 / 拒绝访问（JSONL）
├── staging/
│   └── staging_20261217T1900.jsonl
├── archival/
│   ├── action_logs.jsonl        # 每行 START_MARKER 或 ARCHIVE_ENTRY
│   └── ...
├── snapshots/
│   └── before_config_change_20261217_193000.json
├── knowledge/
│   ├── k_921036f3a1b2_3f6a1c2d.json  # 0.3 起含 lifecycle 字段
│   └── .agfm-passage-index/         # 可选派生窗口词频；显式激活后自动维护，可删后重建
│       ├── manifest.json            # 活动窗口参数；损坏只关闭自动维护
│       └── <safe_doc_id>_<hash>.json
├── episodes/                    # 0.4.0 通用事件记忆
│   └── ep_0123456789abcdef_<hash>.json
├── graph/                       # 0.5.0 概念关系图（整图一个原子写 JSON）
│   └── graph.json
├── checkpoints/                 # 0.6.0 全量记忆检查点与时间线分支
│   ├── registry.json            # 活动分支、下一序号、各分支头 / 分叉起点
│   └── ckpt_<seq>_<hex>/
│       ├── manifest.json        # 检查点元数据 + 每个业务文件的大小 / SHA-256
│       └── data/                # 完整业务副本；不含 access/、meta 与锁
├── .agfm-batch-tx/              # 0.8.0 批量写事务：仅运行中存在；残留会由 doctor 报告
└── workflow/
    ├── behaviors/<stem>_<hash>.json
    ├── reviews/decision_<16hex>.json
    └── transitions.log
```

### 持久化保证

- 所有整文件 JSON 状态（meta / context / 知识 / Episode / 概念图 / 快照 / 行为 / 决策审查）通过临时文件 + `sync_all` + rename 原子替换；
- 命名空间、能力令牌与审计同样是磁盘上的 JSON / JSONL；secret 只保存 SHA-256 摘要，`list_capabilities` / 审计 / 日志都不回显明文；
  能力核验失败、越权访问一律 `PermissionDenied`，受限会话不改写磁盘；
- 生命周期软归档只改 `status / revision / updated_at / changes`，正文与向量原样保留；`sweep_lifecycle` 对每个候选单独原子写盘，
  中途失败时已经归档的保持归档、重试只处理剩余候选；预览（`apply=false`）不写盘；
- Episode 逐条原子写盘；撤回 / 更正只追加审计字段（`status / status_reason / status_changed_at / superseded_by / revision`），原文不覆盖；
  更正必要时先写替代事件再标记旧事件，相同参数重试幂等（复用内容相同的替代事件），不重复追加；损坏 / 错绑的 Episode 文件进入受保护路径、永不覆盖；
- 概念图整图一个 JSON：每次写先克隆状态、写盘成功后才替换内存；格式 / 版本 / 键与内嵌 ID / 派生 relation_id / 端点校验失败时 `open` 返回 `Corrupt`（fail-closed），
  `doctor` 只读报告同样的问题；`clear_all` 清空图并重建空目录；
- 内存状态在写盘失败时回滚：`ContextWindow` 的 `add / clear / restore_*` 失败不留下幽灵条目；`remove_knowledge` 删除失败时保持内存与磁盘一致；`clear_context` 清空失败时会回滚本次自动快照；行为状态变化先把 pending 迁移意图写入行为 JSON，再追加带同一 `transition_id` 的 `transitions.log` 行，最后清除 pending；普通失败会撤销刚发布的状态，进程中断则由下次打开补齐或清理日志；
- passage 窗口词频是可重算的派生缓存：显式 `MemoryHub::build_passage_index` / CLI `knowledge build-passage-index`
  写全部单篇 `knowledge/.agfm-passage-index/*.json` 后，最后原子写 `manifest.json { format, version,
  passage_chars, overlap_chars }` 激活自动维护。文件校验格式 / 版本 / `doc_id` / 正文 SHA-256 / 参数 / 索引自身
  SHA-256 / 窗口区间与长度；无效文件被忽略，检索退回当前正文在内存构建且不写盘。预构建受 poisoned 与
  `workspace_admission_bytes` 高水位约束，不受 `search_cache_entries=0` 阻止（此时只写盘、不驻留内存索引）。
  活动清单有效时，获准的知识新增或正文改写会在知识文件成功后按清单参数重新分词、原子刷新对应单篇文件；仅改元数据的
  同正文更新保留原文件，删除清理对应文件，清空知识删除缓存目录。自动刷新是 best-effort 派生维护，失败不回滚已成功
  的知识写，损坏清单只关闭自动维护；显式预构建会按当前参数修复。知识写删的批量事务备份 / 回滚整个 `knowledge/`，
  包含清单与索引，因此失败批不会留下未提交文档的缓存；检查点也随业务目录复制，恢复后仍按相同规则校验。它不属于
  `QuotaPolicy` 记录账本，但占用常规文件空间并计入 `workspace_usage().by_area["knowledge"]`。
- 同一个 workspace 只能被一个 `MemoryHub` 实例打开（同进程 / 跨进程）：打开时对 `.agfm.lock` 取操作系统级独占锁，拿不到返回 `MemoryError::Locked`；进程崩溃由操作系统自动释放锁；
- 流水与归档的 JSONL 追加是“写入 + flush”；单行坏数据被读取时跳过，`doctor()` 可查；重新打开会修复被截断的行尾；
- `full_cleanup()` 先归档；本次归档有 `failed` 条目（包括无法解析的坏行）时跳过过期文件清理；当前正在写的文件永不清理；
- `clear_all()` 是跨全部 Store 的 rename 事务：先把 staging、archival、snapshots、knowledge、episodes、graph、checkpoints、workflow 数据与 `context_state.json` 原子移入 workspace 下的 `.agfm-clear-tx/` 备份并写 `preparing` 清单，全部移走后才写 `committed`；移动或提交前失败会全部移回原处，内存状态不变。成功提交后重置各 Store（检查点注册表回到空 `main`）、创建空目录并清理备份；进程中途退出时，下次打开会自动回滚未提交事务或完成已提交事务的清理。`meta.json`、锁与空目录结构保留，hub 可继续使用。
- 全量检查点（0.6.0）是不可变完整副本 + `manifest.json`：每个文件记录相对路径、大小与 SHA-256，复制只允许固定业务路径并拒绝符号链接逃逸。
  恢复在移动 live 数据前逐一校验副本；旧业务路径先 rename 到 `.agfm-restore-tx/<id>/backup`，再安装已校验的 incoming，
  构建全部新 Store、写分支注册表和 `committed` 后才替换内存。普通失败回滚文件 / 注册表 / 旧内存；回滚也失败时 `MemoryHub` 被 poisoned
  （`poisoned_reason()`，后续变更被拒绝，必须 drop 后重新 open），下次 open 按事务状态完成回滚或清理。
  `checkpoints/` 纳入 `clear_all`；`access/` 保护域、`meta.json`、锁**不在**检查点内，恢复不会回滚命名空间 / 令牌 / 审计。
- 写侧配额（0.8.0）在写入前检查：知识 / Episode 的每命名空间计数（新建时计数）、单条持久化 JSON 字节数（新建与更新）、
  两个 Store 合计持久化字节（`max_total_record_bytes`，共享账本按新建新增 / 更新差值 / 删除释放；批回滚、检查点恢复与
  `clear_all` 后按重建的内存状态重算）与 `write_batch` 操作数。超限返回 `MemoryError::QuotaExceeded`；单条 Store upsert 在写该条前拒绝；
  0.8.1 起 `correct_episode` 在第一次写盘前按“替代事件 + 更新后的旧事件”两份最终记录预检单条与合计字节，配额拒绝不留下部分状态，
  合计预算恰好等于最终两份记录时仍成功。磁盘 I/O 中断仍按幂等更正重试 / 恢复契约处理。
  0.8.2 起全局外部向量维度不匹配仍拒绝，但错误只含请求维度，不输出现有文档 ID 或维度。
  已有超限状态仍可打开、读取、检索与删除（更新仅在结果不超限时接受）。配额只覆盖知识和 Episode 的记录 JSON，
  `knowledge/.agfm-passage-index/` 下的派生缓存不计入合计记录字节但仍是实际磁盘文件；
  合计字节不是全局磁盘配额 / 速率限制；默认 `QuotaPolicy` 全为 `None`（不限制）。
  运行时 `set_quota_policy` 先校验后整体替换，非法策略不改变现状；不会重写 / 删除已有记录。默认不持久化到磁盘
  （重开以 `Config.quotas` 为准）；打开时设 `Config.persist_quota_policy = true` 后，`set_quota_policy` 先原子写
  `<workspace>/quota_policy.json` 成功再改内存，下次同选项打开若文件存在则优先于 `Config.quotas`；损坏文件拒绝打开
  （`Corrupt` / 非法限额 `Config`），未启用时忽略文件。该根文件归 `workspace_usage().by_area["metadata"]`。
  `quota_policy` / `quota_usage` 可读取当前策略与知识 + Episode 用量；
  协议 v7 的 `get_quota` / `set_quota_policy` 暴露相同语义。
  `workspace_usage()` 另行递归统计整个 workspace 常规文件的逻辑字节（含检查点副本与事务残留，按 13 个固定区域），
  该函数本身是只读观测；协议 v7 的 `get_workspace_usage` 与 CLI `agfm usage` 返回同一快照，`get_quota` 仍只覆盖知识 + Episode。
- workspace 写入门槛（0.8.0；`Config.workspace_admission_bytes` / CLI 环境变量 `AGFM_WORKSPACE_ADMISSION_BYTES`）
  受检增长性入口前重新测量整个 workspace；`total_bytes >= limit` 返回 `QuotaExceeded`，不写盘、不改内存。受检入口与
  放行的删除 / 清理 / 恢复路径见 [使用手册第 14 节](USAGE.md)。它是准入闸门：线下开始的一次写入 / 批事务备份 /
  快照副本仍可能跨线，不保证绝对不超；不会阻止 `remove*` / 删除型 `write_batch` / `clear_all` / 只读型恢复与不创建快照的清空。
  **0.8.1 起的覆盖**：`MemorySession` 的增长性单条方法（remember / confirm / update_metadata / reinforce / record_episode /
  retract_episode / correct_episode / upsert_concept / relate）在授权后检查高水位与 poisoned，删除仍可用；
  `process_archival` / `archive_to_category` 与经归档步骤的 `full_cleanup` 也受检，超限不增长 `archival/`，所以超限时
  `full_cleanup` 会返回 `QuotaExceeded`。`clear_context` 在需要自动快照时先检查，超限不创建快照也不清上下文；
  `clear_context(Some(false))` 不增长，仍可执行。它不改变 `QuotaPolicy` 的精确账本。
  0.8.2 起 `write_batch` 只在目录备份前检查一次入口高水位；事务内逐项写不再被自己复制的 `.agfm-batch-tx` 备份触发二次拒绝，
  批完成后下一次独立增长写重新测量。批内精确配额与回滚 / 恢复不变。
  运行时可用 `MemoryHub::set_workspace_admission_bytes(Option<u64>)` 调整；`None` 关闭、`Some(0)` 为 `Config` 错误且
  保持旧值；只影响当前句柄、不写盘、不持久化，重开仍以 `Config` / 环境变量为准。
- 批量写 / 删（0.8.0）`MemoryHub::write_batch` 接受知识写入、Episode 记录、概念 upsert、关系 relate，以及按 ID 删除
  知识 / Episode / 概念 / 关系：批前把 `knowledge/`、`episodes/` 与 `graph/` 完整复制到
  `.agfm-batch-tx/<id>/backup`（清单 v2），写 `preparing` 清单后再改 live；全部成功写 `committed` 并清备份。任一条失败会尝试恢复
  三个目录并重建这三个 Store；仅当回滚与重建都成功，才返回原错误且不暴露部分写入；失败则 poisoned，live 可能保留部分变更
  或事务残留，须放弃句柄后重开恢复。图操作按输入顺序生效，后面的关系可见同批新增的概念；
  缺失图对象删除为 `removed:false`。进程中途退出时，下次 `open` 在加载 Store 前回滚 `preparing` 或清理 `committed`；
  旧 v1 清单仍按 knowledge / episodes 两个旧目标恢复，不触碰 graph。回滚 / 重载失败会让 `MemoryHub` 进入 poisoned。
  `doctor` 把 `.agfm-batch-tx` 残留报告为 `transactions` 问题。这个事务不覆盖上下文、归档、审计、快照、决策、行为、
  检查点或其它 Store；每次批操作复制三个目录，成本与目录大小同量级。`doctor` 只读报告 `.agfm-*-tx` 残留，
  `agfm recover` 可显式完成正常打开时的自动恢复并重新体检（未初始化 workspace 不创建；不接受令牌）。令牌作用域 `MemorySession::write_batch` 仍只支持
  知识、Episode 与概念图批次（图操作按命名空间逐项预检 `write`）；协议 v7 的 `write_batch` 与全权句柄使用同一套图 op / outcome。
- poisoned（0.6.0 引入、0.8.0 补齐 `close`、0.8.1 覆盖旧会话）：恢复 / 清空 / 批量事务回滚失败后，经 `MemoryHub` 的变更 API
  与 poisoned 前已建立的原生 `MemorySession` 单条变更均返回错误，直到 drop 后重新 `open`；只读查询、统计与 `doctor` 仍可诊断。
  `close()` 在 poisoned 状态下也返回错误，不应用它代替重新打开。`session.write_batch` 与 `ScopedEngineMemory` 同样拒绝变更；
  宿主仍应丢弃所有旧会话后重开。
  0.8.2 起原生会话的所有变更方法在目标查询前先 `ensure_usable`，poisoned 后缺失目标也返回 `Io`，不会返回 `NotFound` / `removed:false`。
  `stage` 在上下文写失败后若 staging 回滚本身失败，也会 poisoned 并返回组合 `Io`；未进入上下文的流水行保留供诊断 / 显式清理，
  重开不会自动猜测删除它；补偿成功的普通上下文失败仍只返回原错误。

### 不保证

- 不是数据库事务：一次整理跨多个分类文件，不是全局原子提交（靠 `dedup_id` 幂等重放收敛）；`write_batch` 是只覆盖
  `knowledge/` + `episodes/` + `graph/` 写入与删除的有限批事务，不是全 workspace WAL / 任意操作的事务；成功回滚 / 重开恢复后
  不暴露部分状态，回滚本身失败则 poisoned 并可能暂时留有残留；每次 JSONL 追加不调用 `fsync`，掉电可能丢最后若干条已 flush 的记录；
- 没有多写者并发协调；不要绕过 `MemoryHub` 直接改文件再同时读写。单写者、串行调用是设计前提：上层 Store 的构造器仅 crate 内部可见，外部统一通过 `MemoryHub` 使用，且其写 API 要求 `&mut self`（`&self` 方法只读）；
- 访问控制覆盖**知识层、Episode 事件层与概念关系图**的命名空间与能力令牌：令牌是宿主签发的句柄而不是用户身份认证，不能防宿主自己拿
  `MemoryHub` 越权；staging / 上下文 / 快照 / 决策 / 行为仍是宿主私有。没有数据加密 / 脱敏；数据目录里可能是完整用户对话；
- `doctor` 检查结构、摘要、引用完整性及可诊断性（含检查点副本 SHA-256、图端点 / 派生 ID、访问记录校验等），
  不做跨层语义一致性校验，例如不会验证归档 dedup 是否覆盖 staging 全部记录。

### 数据体检

```bash
agfm -w project_001_memory doctor
```

`diagnose_workspace(path)` 与 `MemoryHub::doctor()` 只读扫描 meta、context、staging、archival、snapshots、
knowledge（含 `doc_id` ↔ 文件名绑定、重复 ID 与越界 `importance` / 非正 `ttl` 的报告）、episodes（`episode_id` ↔ 文件名绑定、重复 ID、越界 `importance` / 非法 `namespace`）、access（命名空间 / 能力 / 审计）、graph（概念键 / 名称 / namespace、规范 relation_id、权重、端点存在与同命名空间）、memory_checkpoints（分支注册表、manifest、每个副本的大小 / SHA-256）、workflow 下的 JSON / JSONL 与 transitions 日志，返回
`DoctorReport { healthy, busy, checked_files, issues, workspace_usage }`；每条 issue 带 `layer / path / line / message / age_seconds / stale`。
成功扫描时 `workspace_usage` 带与 `workspace_usage()` 同口径的占用快照；活跃写者 / 无法扫描时为 `null`，占用统计失败会加入 `usage` 层 issue。
`.agfm-restore-tx`、`.agfm-clear-tx` 与 `.agfm-batch-tx` 中尚未完成的恢复 / 清理 / 批写事务会作为 `transactions` 问题报告；
事务年龄优先取清单的 RFC 3339 `created_at`，否则取目录 mtime；默认 3600 秒及以上标 `stale=true`（message 也带年龄与阈值），
`diagnose_workspace_with_transaction_alert_after` / `agfm doctor --stale-transactions-after` 可覆盖阈值。`stale` 只是告警，
所有残留仍 unhealthy，doctor 仍不清理；没有后台定时清理或通知投递。
`access/namespaces.json` 或 `access/capabilities.json` 语义非法 / 损坏时 `MemoryHub::open` fail-closed 返回 `Corrupt`。
诊断不构造 `MemoryHub`、不创建目录或文件，也不会写文件内容，因此在 `meta.json` 或 `context_state.json` 已损坏时
仍能给出报告；目录枚举失败也会成为 issue。发现损坏时 CLI 退出码为 2。
独立 `diagnose_workspace` 会对已存在的 `.agfm.lock` 尝试取得共享锁并在扫描期间持有：若已有活跃写者，
它返回 `healthy=false, busy=true, checked_files=0` 与一条 `layer="workspace"` 的“请稍后重试”提示，而不是把
正在写入的尾行误报为损坏；写者关闭后再运行即可扫描。已经持有独占锁的 `MemoryHub::doctor()` 直接扫描自己的
workspace，不受此限制。`busy=true` 只表示没有扫描，不代表数据损坏。

---

## 3. 与 `ai-game-for-memory` 并行及数据兼容

`agfm-core` 是从原通用引擎派生的一条独立并行线；原仓库与原包继续保留，不是替代或下线关系。两条线从 schema v1 布局出发，本目录没有仅因品牌变化而重写业务数据；**0.6.0 起 core 的 schema 为 6**，游戏线独立演进，两边不再保证互相回退读取：

- **Rust 依赖**：把依赖名改为 `agfm-core = "0.8.1"`，代码里的 `use ai_game_for_memory::...` 改为
  `use agfm_core::...`；`MemoryHub` 等公开 API 不变（新增字段 / 变体见 CHANGELOG）。
- **命令行**：二进制仍叫 `agfm`，环境变量仍是 `AGFM_WORKSPACE`，子命令与 JSON 输出不变。
- **默认数据目录**：从 `ai_game_for_memory_data/` 改为 `agfm_core_data/`。旧目录不会被自动移动；用
  `-w ai_game_for_memory_data` 指向它，或先备份再把目录改名。
- **workspace 标识**：新 workspace 的 `meta.json` 写 `"format": "agfm-core"`。打开已有 workspace 时，
  当前版本同时接受旧标识 `"ai-game-for-memory"`，且不会擅自改写它，所以原来的 `agfm` 0.1.x 仍可读取；
  `doctor` 也把两种标识都视为健康。旧二进制不能打开由 `agfm-core` 新建的 workspace。
- **schema v1 → v2（0.2.0）**：知识 JSON 新增 `namespace`（旧文件缺省读为 `default`）；workspace 新增 `access/` 保护域状态。
  打开 v1 workspace 时自动把 `meta.json` 的 `schema_version` 写为 2 并补建 `access/`（含 `default`）；`format` 标识保持原值。
  0.1.0 二进制会拒绝 schema v2——不能把 v2 workspace 回退给旧版本写。升级前备份整个 workspace，升级和回退都应先关闭所有 `MemoryHub` 实例。
- **schema v2 → v3（0.3.0）**：知识 JSON 新增生命周期字段 `importance / pinned / status / reinforcement_count / last_reinforced_at / ttl`（旧文件全部有缺省值，
  读取即 `active / 3 / 未固定 / 无锚点 / 无 TTL`）。打开 v2 workspace 自动把 `meta.json` 的 `schema_version` 写为 3；0.2.x 二进制会拒绝 schema v3
  （避免旧二进制读入后丢掉生命周期字段）。仍然只建议升级前备份，并由新版本打开完成 meta 升级。
- **schema v3 → v4（0.4.0）**：workspace 新增 `episodes/` 目录（通用事件记忆）；知识文档的字段形状不变。
  打开 v3 workspace 自动把 `meta.json` 的 `schema_version` 写为 4；0.4 之前的二进制（0.2.x / 0.3.x）会拒绝 schema v4，避免旧版本忽略事件目录或新字段。
- **schema v4 → v5（0.5.0）**：workspace 新增 `graph/` 目录（概念关系图），知识文档新增默认空的 `concepts` 字段（旧知识读作无概念引用，无需手工迁移）。
  打开 v4 workspace 自动把 `meta.json` 的 `schema_version` 写为 5；0.5 之前的二进制会拒绝 schema v5，避免忽略图或写回时丢掉知识的概念引用。
- **schema v5 → v6（0.6.0）**：workspace 新增 `checkpoints/` 目录（全量记忆检查点与时间线分支）；
  旧数据目录与知识字段不变。打开 v5 workspace 自动把 `meta.json` 的 `schema_version` 写为 6；0.6 之前的二进制会拒绝 schema v6，
  避免旧版本的 `clear_all` / 恢复流程忽略新目录。检查点只含业务数据，不含 `access/`、`meta.json` 与锁。
- **schema v6 → v7（本地 0.11.0，未发布）**：知识新增可省略的 `claim_key / valid_from / valid_until / supersedes`。
  旧知识读取为普通无时间知识，现有目录和其它记录不变。打开 schema 6 workspace 自动把 `meta.json` 写为 7；0.10.0 及更早二进制会拒绝
  更高 schema，避免读入后写回时丢失时间字段。释放前应备份整个 workspace；若还需要回退写入，不要用旧二进制打开已升级目录。
- **其它磁盘内容**：staging、archival、snapshots、workflow 与 `context_state.json` 的格式未变。

原包 `ai-game-for-memory` 继续独立开发；其 0.1.0–0.1.2 发布记录作为 `agfm-core` 的共同历史来源保留。

---

## 4. 与 Python 原型的数据兼容性

这是一次重构而不是原地升级，磁盘格式有变化：

- **可读**：旧的 `context_state.json`（`context_window` 纯文本）会被转换读取；快照里的旧纯文本 `context` 可恢复；`staging/*.jsonl`、`archival/*.jsonl`、`workflow/behaviors/*.json` 的字段形状基本一致，通常可直接读取；
- **不自动迁移**：原型的知识在 `rag_index/documents/`，Rust 版读 `knowledge/`；旧决策记录的字段结构不同（没有新的 `audit` / `irreversible` 语义）；原型 `workflow/reviews` 可能被 `doctor()` 标为不可解析；
- 如果需要迁移旧知识：读取旧 JSON 的 `doc_id / text / category`，用 `RememberRequest::new(text, category).doc_id(id).verified(true).provenance(Provenance::Authored)`（或先按模型自述写入再确认）重新 `remember` 即可；旧向量是 128 维 CRC32 哈希向量但分词实现不同，不建议直接复用。

---

## 5. 测试与质量门禁

主要面向 **Windows**（`x86_64-pc-windows-msvc`），CI 跑 `windows-latest`、工具链固定 **Rust 1.85.1**。
当前版本的本地门禁在 Windows + Rust 1.100.1（stable）上执行（本版没有使用高于 1.85 的语法 / API）：

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings   # CI 中运行
cargo test
cargo run --example demo
```

当前 workspace 共 **285** 项测试：core 269 项（62 个单元测试 + 197 个集成测试 + 10 个文档编译测试）
加独立协议 crate 14 项（12 个集成测试 + 2 个文档编译测试）与可选 FFI crate 2 项集成测试。285 已包含这 12 项文档测试，不能另加一次。文档测试以 `no_run` 只编译不执行，
嵌入的是真实 README / 协议 / 使用手册 / 运行数据 Markdown，避免示例与 API 漂移。
各版本的测试范围、回归重点与测试文件对应关系统一见 [DESIGN §6](DESIGN.md#6-测试策略)，
每个版本的新增测试数量见 [CHANGELOG](../CHANGELOG.md)。CI 工作流见
[`.github/workflows/tests.yml`](../.github/workflows/tests.yml)。

可选 C ABI 预览用 `cargo build -p agfm-core-ffi --locked` 构建，产物为 `cdylib` / `staticlib` / `rlib`；
头文件与所有权 / 线程边界见 [`protocol/ffi/README.md`](https://github.com/kuugakw/agfm-core/blob/main/protocol/ffi/README.md)。FFI 集成测试在 Rust 中调用
导出符号验证全权 / 令牌句柄与错误字符串；另有 `python protocol/ffi/tests/c_abi_smoke.py` 用标准库 `ctypes`
从真实 Windows DLL 做非 Rust 宿主烟测（版本、status 的 JSON / out_len / NUL、空句柄、忙锁错误串、坏令牌）。
仍未用真实 C 编译器或 macOS / Linux 联调。

### 可重复的检索冒烟基准

[`examples/retrieval_bench.rs`](../examples/retrieval_bench.rs) 在临时 workspace 生成确定性合成语料，
分别计时 BM25 / 向量 / hybrid 查询延迟并打印 `mean / p50 / p95`。参数依次为
`docs`（默认 2000）/ `queries`（100）/ `top_k`（10）/ `conflict_threshold`（默认 0.0）：

```bash
cargo run --release --example retrieval_bench -- [docs] [queries] [top_k] [conflict_threshold]
```

写入耗时单独打印，不计入查询延迟；结束后删除临时 workspace。它不是 CI 性能断言，也不是生产 SLA。
默认规模在本机 Windows + Rust 1.100.1 release 的一次实测（合成语料所有文档都含共享词，属于偏重候选集；
不同机器 / 负载不可直接比较）：2000 文档写入 19.04s；100 次查询、top_k=10 时 BM25 mean 3.11ms /
p50 3.00ms / p95 3.58ms，向量 mean 3.64ms / p50 3.56ms / p95 4.14ms，
hybrid mean 4.26ms / p50 4.18ms / p95 4.69ms。检索现在只为最终 top_k 命中构造 snippet 与正文克隆。
这不是持续吞吐压测，也不代表外部 embedding 或真实语料。

附加的一次性万级查询冒烟：`cargo run --release --example retrieval_bench --locked -- 10000 50 10`。
同一台机器、release 的一次观测为建库（逐条 remember，含写入与冲突闸门）359.53s；50 次查询、top_k=10：
BM25 mean 22.30ms / p50 22.17ms / p95 23.78ms，向量 24.86 / 24.91 / 27.14ms，
hybrid 30.98 / 30.39 / 36.39ms，空结果为 0。建库耗时随文档数明显非线性增长（2000 篇约 19s、10000 篇约 360s），
提示逐条 remember 的冲突检测全量扫描是后续建库优化点。本段只是一次查询延迟观测，不是吞吐基准或 SLA；
十万级、真实语料与外部 embedding 仍未验证。

随后冲突的“同文 / 相似”检测改为复用内存索引（canonical key 查询 + 已缓存正文 token 集合）。同示例再测：
2k 建库一次 14.54s、随后主机负载下复测 20.05s；10k 建库一次 200.16s（此前 359.53s）。
建库受磁盘与主机负载影响大，只作观测而非固定提速承诺；该次 10k 查询延迟也随负载上升，不用于与上段比较。
默认 `conflict_threshold > 0` 时相似检测仍逐候选比较集合。

阈值相关的冲突检测现在只并集查询正文 token 的“最稀有前缀”的 `postings` 取候选（前缀长度
`a - ceil(threshold * a) + 1`，按 postings 数量再按 token 文本排序），再在这些候选的 `body_tokens` 上计算
Jaccard；阈值 0 仍跳过相似检测。基准第 4 参数可传 `0.6` 跑默认策略的规模观测；为免合成语料互相触发
`needs_confirmation`，阈值 > 0 时每篇额外带四个仅本篇出现的字母 token，因此不能直接与默认 0.0 语料比较。
一次 `2000 100 10 0.6`：2000 条建成、setup 13.78s（前一次 17.63s）；该次查询 BM25 mean 3.48ms / p95 4.47ms、
向量 4.01 / 4.59ms、hybrid 4.54 / 4.83ms。主机负载会造成波动，只作观测。
示例现在显式 `with_search_cache_entries(0)`，避免 warmup 的重复查询在正式计时里变成 LRU 命中；上段是关闭缓存后的冷查询。
同配置一次 `10000 50 10 0.6`：10000 条建成、setup **153.11s**；50 次冷查询、top_k=10、空结果 0、每模式返回 500 条：
BM25 mean 25.68ms / p50 26.99 / p95 28.26ms，向量 21.45 / 21.32 / 22.36ms，hybrid 25.28 / 25.17 / 26.10ms。
同主机另一次开启 LRU 的运行 setup=162.62s（建库不做检索，不受缓存影响，只是负载波动）。这些是默认 0.6 阈值下的一次
合成语料观测，不能与更早 0.0 阈值或不同负载的建库数字严格比较，也不是十万级 / SLA / 吞吐承诺。

---

## 6. 已知限制与后续方向

**有意不做 / 已接受的边界**

1. 检索是词面 BM25 + 词袋哈希向量；同义改写、跨语言语义召回做不到（可传外部 embedding 自己补语义通道）；
2. 冲突检测是 token 集合 Jaccard，可能漏报、误报；阈值可配，0 关闭；被拦截的条目不会自动排队，需要调用方采纳 `needs_confirmation` 的返回；
3. 可信度字段是宿主声明，库无法验证“用户真的确认过”；把它暴露给模型时，规则是：模型调用默认 `model` / 未确认，只有独立的人类确认入口才调用 `confirm_knowledge`；
4. 决策审查是流程而不是安全边界；风险标签与可逆性声明由调用方负责；
5. 没有多写者 / 分布式 / 加密 / 事务 WAL / 大规模（百万级文档）性能验证；
6. token 是启发式估算，不是任何模型的真实 tokenizer；
7. 命名空间 / 能力令牌覆盖**知识层、Episode 事件层与概念关系图**（0.2.0 知识层，0.4 扩展到 Episode，0.5 扩展到图）：令牌是宿主签发的句柄，不是用户身份认证；宿主持有 `MemoryHub` 即全权；
没有速率限制、绝不超线的全局磁盘硬配额或加密；0.8.0 有知识和 Episode 的显式写侧配额，以及 workspace 可选高水位准入
（达到上限后拒绝增长写入，但单次可跨线；不是所有层的精确账本 / 租户计费）；
审计是旁路尽力记录，不是防篡改日志；命名空间不可删除、`doc_id` / `episode_id` / `concept_id` 全 workspace 唯一。
8. 生命周期是**逻辑回收**，不是后台 GC：不自动按墙钟运行、不自动删除；`ttl` / 衰减都依赖宿主传入的 `now` 与 `last_reinforced_at` 锚点
   （没有锚点就不衰减、TTL 不生效）；TTL 不按重要度自动缩放；归档文档仍参与同命名空间 + 同分类的冲突闸门。
9. Episode 目前没有知识那样的 `pinned / archived / ttl` 生命周期清扫（`importance` 只参与排序与巩固阈值）；撤回 / 更正是事实性退场、不是软归档。
   不自动巩固、不自动摘要、不抽取实体或因果；**撤回 / 更正不会自动改写已经巩固的知识**（知识仍带指向旧事件的证据，由宿主复核 / 归档）；
   没有跨 Episode 的传递闭包 / 图查询；事件检索是词面的，不是语义的。
10. 概念关系图是宿主显式维护的中小规模图（整图一个 JSON、内存索引）：不自动抽实体 / LLM 发现关系，不做图数据库的通用查询 / 最短路径 / 传递闭包；
    文本种子是词面匹配；`top_k` 只限制知识不限制到达的概念数量；删除概念不清理知识里的引用；关系无生命周期 / 版本历史；
    受限 `associate` 不报告 hidden 计数（只返回可见内容）。
11. 全量记忆检查点是**明文完整副本**，不是加密备份或迁移包；不包含 `access/` 保护域、`meta.json` 与锁。
    恢复替换全部业务层，不提供按层选择性恢复、增量去重 / 压缩、跨分支合并或真实并发写；回滚也失败时 hub 必须 drop 后重新 open。
12. 0.9.0 的 `recall_evidence` 是只读的确定性贪心组合，不调用模型、不自动巩固或改写评分，不保证背包全局最优；
    `token_estimate` 只估算证据正文，不含引用 / 理由 / JSON 元数据，也不是具体模型的真实 tokenizer。跨来源相关度只在各通道内除以本次最高原始分，
    不声称不同通道原始分可直接比较。只取 Active Episode，不回退到撤回 / 更正历史；整条知识或 Episode 超预算时不会截短，固定窗口 passage 可作为知识的大项替代。
    没有语义 chunk、查询改写、重排或模型级压缩；这些仍由宿主在 `EvidencePack` 上完成。
13. 0.10.0 的派生证据审计只验证 `Evidence{kind:"episode"}` 引用是否仍指向 Active Episode，不证明正文真假、不检查其它 kind 的语义；
    撤回 / 更正不会自动传播到知识，隔离需显式调用且逐文档原子写、无跨文档回滚。隔离只是软归档，保留证据 / verified，不会修补证据；
    删除 Episode 留下悬空引用，由审计列为 Missing。没有主张级有效区间 / 时间点查询或完整擦除语义。
14. 本地 0.11.0 预览的 `as_of` 只过滤知识与知识派生候选，不回放 Episode，也不推断矛盾；`claim_key` 分组和逻辑时钟由宿主约定。
    同槽位只能单线取代，不支持多值、分支 / 合并或自动抽取主张。
15. 本地 0.11.0 的 `run_maintenance` 是宿主显式调用的确定性例程，不是后台调度器；步骤间无全局事务，不调用模型、不自动确认冲突、
    不硬删除。质量基准是固定语料的回归检查，不是语义质量裁判或生产 SLA。
16. 本地 0.11.0 的定向 `erase_knowledge` 是隐私优先的硬清除，可能在保护性策略下整类删除无关的 staging / archival / 审计 / Episode /
    图 / workflow 记录；并不控制 workspace 外的备份、导出或系统日志。`residual_files` 非空或 `verified_clean=false` 时必须继续处理，
    CLI 对此返回退出码 3。它也不是按人或主题的跨主体数据销毁编排，不对能力授权元数据做清除。

**后续方向**统一维护在 [OS_DIRECTION §6](OS_DIRECTION.md#6-路线图与落地状态)（OS 职责顺序与来源）与
[DESIGN §7](DESIGN.md#7-后续工作开放问题)（开放设计问题）。已发布版本为 0.1.0、0.2.1、0.3.0–0.10.0；
0.2.0 是未单独发布、能力随 0.2.1 首次发布的历史里程碑。后续开放问题见 DESIGN §7。

相关文档：[使用手册](USAGE.md) · [CLI 参考](CLI.md) · [设计说明](DESIGN.md) · [共同底座](SHARED_CORE.md) ·
[更新记录](../CHANGELOG.md) · [文档索引](README.md)。

---
