# AGFM Core 0.2.0 — OS 方向第一版：保护域（命名空间、能力令牌、访问审计）

> **发布状态勘误**：0.2.0 是开发里程碑，**未单独发布**到 crates.io，也没有独立的 GitHub Release 或 tag。
> 这里的保护域能力随 [0.2.1](release-notes-agfm-core-v0.2.1.md) 首次进入发布包；本文保留为里程碑技术说明，不构成 0.2.0 可下载的承诺。

里程碑记录日期：2026-12-26（非独立发布日期）。本版从同作者的插件线 [`dsh-ai-for-memory`](https://github.com/kuugakw/dsh-ai-for-memory) 与游戏线
[`ai-game-for-memory`](https://github.com/kuugakw/ai-game-for-memory) 反哺通用内核：把插件验证过的“对话隔离 / 单向授权”和游戏线验证过的
“宿主声明的 scope 不是权限边界”收敛为一个 OS 味道的保护模型。为什么是这些、接下来是什么，见
[`docs/OS_DIRECTION.md`](OS_DIRECTION.md)。

## 本版重点

- **命名空间**：同一个 workspace 的知识可以划成互不越权的地址空间；`default` 总是存在，旧数据全部归入它。
  名字 1–64 字节，小写字母 / 数字开头，仅含小写字母、数字、`_`、`-`、`.`。命名空间只增不删；
  `list_namespaces()` 返回每个命名空间的当前文档数。
- **能力令牌（capability）**：`MemoryHub::grant_capability(GrantRequest)` 用操作系统随机源签发
  `cap_<12hex>.<64hex>`。明文只在签发返回值里出现一次；`access/capabilities.json` 只保存 secret 的 SHA-256。
  令牌有 `label`、`rights`（`read` / `write` / `confirm`）、`namespaces`、可选 `expires_at`（RFC 3339），可撤销。
  `write` 与 `confirm` 蕴含 `read`；`confirm` 是独立权利，不随写入权自动下发。
- **受限会话**：`MemoryHub::session(&token) -> MemorySession<'_>` 提供 `remember / search / get / list /
  confirm / update_metadata / remove`。越权返回 `MemoryError::PermissionDenied`（新增错误变体），磁盘不变、
  不留幽灵条目。令牌无效 / 被篡改 / 已撤销 / 已过期同样返回 `PermissionDenied`。
- **受限检索**：`SearchOutcome { hits, hidden }`。`MemorySession::search` 只返回令牌可读命名空间的命中，
  `hidden` 统计按同一检索模式本应命中、但因命名空间未授权被排除的数量（只给数量、不泄露正文）。
  `SearchOptions::namespace(...)` 增加命名空间过滤；`SearchHit.namespace` 出现在每条命中里。
- **命名空间隔离的治理**：冲突闸门只在“同命名空间 + 同分类”内生效；同文 / 相似文本在另一个命名空间里是独立条目。
  `doc_id` 在整个 workspace 内唯一，跨命名空间复用会返回 `InvalidInput` 且不泄露另一侧正文。
- **访问审计**：`access/audit.log` 追加 JSONL：`namespace_created / capability_granted / capability_revoked /
  denied`。`MemoryHub::access_audit()` 读取全部事件。审计是旁路记录，写失败不改变授权结果；**永不记录 secret
  与知识正文**。
- **保护配置不随 `clear_all` 清空**：`clear_all()` 仍只清业务数据；命名空间与能力令牌保留（清空后旧令牌读不到已删除的文档）。
- **doctor**：只读体检新增 `access` 层（命名空间 / 能力文件语义校验、审计日志坏行）；`capabilities.json` 或
  `namespaces.json` 损坏时 `MemoryHub::open` fail-closed 返回 `Corrupt`。
- **CLI**：`agfm namespace create|list`；`agfm capability grant|list|revoke|audit`；
  `--token`（或 `AGFM_TOKEN`，隐藏环境变量值）让 `remember / recall / knowledge ...` 以令牌身份运行，
  其它命令带令牌会被拒绝；`remember / recall / knowledge list` 新增 `--namespace`。
  带令牌的 `recall --json` 输出 `{"hits":[...],"hidden":N}`（宿主不带令牌时仍是原来的命中数组）；
  人读输出会在有隐藏命中时提示“另有 N 条命中在令牌未授权的命名空间内”。
- **统计**：`HubStats` 新增 `namespaces` 与 `active_capabilities`；`agfm stats` 同步打印。

## 兼容性与迁移（破坏性：schema v1 → v2）

- `SCHEMA_VERSION` 从 **1 升为 2**。`KnowledgeDoc` 新增 `namespace`（旧 JSON 缺省读为 `default`）。
  0.1.0 的二进制不认识新字段，若允许它打开就会在改写时静默丢掉 `namespace`；因此升版本让它拒绝打开。
- 打开 v1 workspace 时自动迁移：把 `meta.json` 的 `schema_version` 写成 2（保留 `format` 等其它字段与 `created_at`），
  并补建 `access/`（`namespaces.json` 含 `default`）。旧知识无需改写，缺省归入 `default`。
- 升级前请关闭所有 `MemoryHub` / `agfm` 进程并**备份整个 workspace**。0.2.0 不能回退给 0.1.0 写同一个 workspace。
- 默认命名空间的自动 `doc_id` 派生方式保持 0.1.0 原样；其它命名空间把命名空间混入种子，避免跨空间撞 ID。
- 新增依赖 `getrandom = "0.2"`（操作系统随机源；之前 `util::unique_hex` 明确不可用于安全令牌）。

## 新增公开 API（`agfm_core`）

- `AccessRight`、`GrantRequest`、`GrantedCapability`、`CapabilityInfo`、`NamespaceInfo`、
  `AccessAuditEvent`、`AccessAuditKind`、`MemorySession`
- 常量 `DEFAULT_NAMESPACE`、`MAX_NAMESPACE_LEN`、`MAX_LABEL_CHARS`；函数 `validate_namespace_name`
- `MemoryHub::{create_namespace, list_namespaces, grant_capability, revoke_capability, list_capabilities,
  session, access_audit}`
- `SearchOutcome`、`SearchHit.namespace`、`SearchOptions.namespace`、`RememberRequest.namespace`、
  `KnowledgeDoc.namespace`、`MemoryError::PermissionDenied`
- `KnowledgeStore::search_scoped`（crate 外部通常通过 `MemorySession::search` 使用）

## 验证

- `cargo fmt --all --check` 通过；
- `cargo clippy --all-targets -- -D warnings` 通过；
- `cargo test` 通过：**133** 项（39 单元 + 93 集成 + 1 文档），新增 14 项：`tests/access_control.rs` 13 项与
  `tests/cli_access.rs` 1 项；
- `cargo run --example demo` 通过。

本地验证环境：Windows `x86_64-pc-windows-msvc` + Rust 1.100.1（stable）。CI 仍固定 Rust 1.85.1；本版没有使用
高于 MSRV 1.85 的语法 / 标准库 API（`div_ceil` 与 `Option::is_none_or` 分别在 1.73 / 1.82 稳定），
新增依赖 `getrandom 0.2` 兼容 1.85。为让新版 clippy 与旧版同时干净，顺手改了 `context.rs` 的二分写法与
`model.rs` 的 `Default` lint 标注（行为不变）。

## 边界（诚实声明）

- 能力令牌是宿主签发的**句柄**，不是用户身份认证：库只能证明“调用方持有哪张令牌”，不能证明“谁在调用”；
  宿主必须像保管文件描述符一样保管令牌明文。
- 宿主直接拿 `MemoryHub` 就是全权；受限会话是显式的 `MemorySession`。把 `MemoryHub` 暴露给不可信调用方不在保护范围内。
- 本版保护域只覆盖**知识层**（跨进程共享、可检索的部分）；staging / 上下文 / 快照 / 决策 / 行为仍是宿主私有的工作记忆，
  带令牌的 CLI 命令会被拒绝。
- 审计是尽力而为的旁路记录；没有加密、速率限制、每命名空间配额；命名空间不可删除。
- 没有多写者并发；仍是单写者 + workspace 独占锁。

## 许可

MIT。
