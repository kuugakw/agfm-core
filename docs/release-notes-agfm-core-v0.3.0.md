# AGFM Core 0.3.0 — 生命周期与回收

发布日期：2026-12-27。上一发布：0.2.1。本版磁盘 schema 为 **3**。

0.3 把“哪些知识值得保留”做成显式、可审计的逻辑回收：不按真实时间偷偷删除，不启动后台线程，文件始终保留。

## 本版重点

- `KnowledgeDoc` 新增 `importance`（1..=5）、`pinned`、`status`（Active / Archived）、`reinforcement_count`、
  `last_reinforced_at` 与 `ttl`；旧文档按缺省值读取。
- `LifecyclePolicy` + `MemoryHub::sweep_lifecycle(now, policy, apply)`：由宿主传入逻辑时钟；先预览，`apply=true`
  才原子地软归档。衰减按 `stale_after` 与重要度计算，TTL 到期可单独归档；`pinned` 不被自动归档。
- `reinforce_knowledge(doc_id, now)`：重要度 +1（封顶 5）、强化计数 +1、刷新锚点并复活 Archived；拒绝倒拨时钟。
- `SearchOptions::include_archived` 可显式检索归档；默认检索跳过 Archived，但归档文档仍参与冲突闸门。
- CLI：`agfm lifecycle`、`knowledge reinforce`、`recall --include-archived`，以及 remember / knowledge update 的
  生命周期字段参数；`lifecycle` 是宿主命令，不接受能力令牌。
- `doctor` 只读报告越界 importance / 非正 TTL；强化在受限会话中按文档所在命名空间要求 `write`。

## 兼容性与迁移

- 磁盘 schema 2 → 3；打开旧 workspace 自动升级 meta，0.2.x 二进制会拒绝 v3，升级前请备份并关闭 Hub。
- `KnowledgeDoc` / `SearchHit` 新增公开字段；`RememberRequest::new` / `KnowledgeUpdate::new` /
  `SearchOptions::default` 的 builder 用法不变。

## 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过。
- `cargo test`：**167** 项（47 单元 + 119 集成 + 1 文档）；本版新增 18 项生命周期与 CLI 测试。

许可：MIT。完整行为与边界见仓库根 [README](../README.md) 与 [设计说明](DESIGN.md)。
