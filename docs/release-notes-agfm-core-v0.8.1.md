# AGFM Core 0.8.1 — 确认权、会话门禁与配额原子性修正

> **后续修正：** 本版把确认字段权限收紧留在 v6；[0.8.2](release-notes-agfm-core-v0.8.2.md) 已将该语义变化正式提升为 **v7**，
> 并补齐隐藏命名空间 / 向量错误脱敏、poisoned 早退、批事务入口准入与 staging 补偿隔离。升级请优先使用 0.8.2。

发布日期：2026-12-27。上一发布：0.8.0。本版是安全与一致性补丁：磁盘 schema 仍为 **6**，线协议仍为 **v6**，
核心与随源码提供的协议 crate 均为 **0.8.1**（后者仍 `publish = false`），可选 C ABI 预览仍为 `agfm-core-ffi` 0.1.0。
没有新增存储层、命令或依赖。**0.8.0 的 crates.io 制品不含这些修正，建议升级。**

## 修正内容

### 确认权成为字段边界

- 原生 `MemorySession::remember` / `update_metadata` 以及 `MemorySession::write_batch` 的 `Remember` 预检现在检查确认字段。
  请求设置 `verified=true`、`provenance=user` 或 `source=user-confirmed` 时，除 `write` 外还必须持有目标命名空间的 `confirm`。
- 只有 `write` 的会话仍可写普通未确认记录、更新标签 / 分类等元数据；仅把 `verified` 设为 `false` 也不要求额外权利
  （若同时声明 `provenance=user` 或 `source=user-confirmed`，仍按上面的确认字段规则检查）。
  同时持有 `write + confirm` 的会话可以明确写入已确认记录，专用 `confirm_knowledge` 路径保持原语义。
- 原生 `ScopedEngineMemory` 复用的 `MemorySession` 检查因此同样生效；批次中任一项缺确认权会在写盘前整批 `permission_denied`。
- 这是对原先可绕过路径的收紧；若旧的自定义宿主给“写入代理”授予了 `write` 却让它直接设置已验证字段，升级后需显式补发 `confirm`，
  或改为先写未确认记录再由持确认权的主体调用 `confirm_knowledge`。

### 已建立的会话持续受令牌生命周期约束

- 原生 `MemorySession` 不再只保存一次性权利快照；每个非元数据操作都会重新检查能力记录的撤销 / 过期状态。
  超过 `expires_at` 后，检索、读取、写入、更新和批次均返回 `PermissionDenied` 并记录 `expired` 拒绝审计；不存在的文档 / 目标也不会绕过拒绝。
- 过期后无返回错误的只读列表（`list` / `list_episodes` / `list_concepts` / `list_relations`）返回空集合；
  `token_id` / `label` / `rights` / `namespaces` 仍是会话建立时的公开元数据快照，不包含知识正文。
- `ScopedEngineMemory` 原本每条命令重新建立核心会话，继续逐条检查。恢复调用方应在截止时间前使用令牌重开会话，而不是长时间持有旧会话。

### 会话、自动快照与归档都有门禁

- 原生 `MemorySession` 的增长性入口（`remember` / `confirm` / `update_metadata` / `reinforce` / `record_episode` /
  `retract_episode` / `correct_episode` / `upsert_concept` / `relate`）现在先检查 hub 可用性与 workspace 高水位；
  删除、移除概念 / 关系继续可用。`MemorySession::write_batch` 仍经 `MemoryHub::write_batch` 的门禁与事务。
- poisoned 之后，poisoned 前建立的旧会话也不能再通过单条写、更新、删除或空批绕过；只读查询 / 统计 / `doctor` 保留。必须丢弃旧会话并重开。
- `clear_context` 在 `create_snapshot` 为真（包括默认自动快照）时先检查写入高水位；超限返回 `QuotaExceeded`，
  不创建快照也不清上下文。明确 `clear_context(Some(false))` 不增长快照，仍可执行。
- `process_archival`、`archive_to_category` 与经由归档步骤的 `full_cleanup` 属于增长路径，现在受高水位门禁。
  超限时不会把 staging 写入 archival。单条删除入口、`clear_all`、恢复与只读路径仍放行；
  `full_cleanup` 因先执行归档，超限会整体返回 `QuotaExceeded`，不会继续执行后续过期文件清理。需要先释放空间再归档 / cleanup。

### Episode 更正的配额原子性

- `EpisodeStore::correct` 在写第一条替代事件之前，一起预检两份最终记录（新替代事件 + 更正后的旧事件）的单条字节上限与合计账本。
  任意一项超限都直接返回 `QuotaExceeded`，内存与磁盘均不改变、不产生只有替代事件的半更正状态。
- 合计预算恰好等于两份最终记录时仍可成功，预检不会多算或漏算；已有“替代事件已写入但旧事件未标记”的历史中断重试路径保持兼容。
- 此保证针对配额拒绝。磁盘写入 / 进程中断等 I/O 失败仍沿用幂等重试与恢复契约，不把普通文件写入宣称为数据库日志事务。

## 文档、验证与兼容性

- 本版包含 0.8.0 发布后文档勘误：正确 schema 兼容范围、实际发布版本集合、v6 检索字段、`ScopedEngineMemory` 真实命令范围、
  协议解析容差、FFI NULL 语义、CLI 默认值与开发记录归档。依据当前行为重写了确认权、准入、poisoned 与配额的准确边界。
- Windows + Rust 1.100.1：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` **267** 项通过：61 单元、182 项 core 集成、10 项协议集成、2 项 FFI 集成、12 项文档测试。
  另有 demo、FFI DLL 的 Python ctypes smoke 与文档链接 / 锚点检查通过；CI 固定 Windows + Rust 1.85.1。
- 不提升磁盘 schema 或 `PROTOCOL_VERSION`，不改变公开函数签名、JSON 字段或存储格式；这是 0.8.0 上的兼容性收紧补丁。
  可替换 0.8.0，但调用方若依赖“仅有 write 就能通过 remember/update_metadata 设置 verified”或“旧会话永不过期 / 可绕过高水位”，需要按上述修正调整。
- 发布物：crates.io 仍仅发布核心 `agfm-core` 0.8.1；协议 crate 0.8.1 与 FFI 预览继续随源码 / tag 提供，不单独上 crates.io。

完整正式变更见 [CHANGELOG](../CHANGELOG.md)；行为与边界见 [使用手册](USAGE.md)，协议见 [PROTOCOL](PROTOCOL.md)。

许可：MIT。
