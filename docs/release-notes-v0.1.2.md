# AI Game for Memory v0.1.2

发布日期：2026-12-18 · 元数据更新、清理事务与诊断协调

本版在 v0.1.1 基础上补齐知识元数据更新入口，把 `clear_all` 升级为可回滚、可恢复的全 workspace 清理事务，并让独立 `doctor` 与活跃写者协调，不再误报正在写入的尾行。所有 v0.1.1 用户建议升级。

## 新增

- **知识元数据更新 API**：`KnowledgeUpdate` + `KnowledgeStore::update_metadata` / `MemoryHub::update_knowledge_metadata`，用于正文不变时显式更新 `category / source / provenance / verified / confidence / tags / evidence / vector`。
  - 未设置字段保持原值；`clear_confidence()`、`tags([])`、`evidence(vec![])`、`clear_vector()` 显式清空可选值。
  - 无实际变化时原样返回、不增加 `revision`；有变化时原子写盘、`revision + 1`，追加 `changes.reason = "metadata_updated"`，并重建分类 / 标签 / 向量索引。
  - 空分类、越界置信度、空 / 非有限 / 错维外部向量、无此 `doc_id` 都在写盘前报错，内存不变；把条目移入已有规范化同文条目的分类会被拒绝。
  - CLI 新增 `agfm knowledge update <doc_id>`，支持 `--category / --source / --provenance / --verified true|false / --confidence / --clear-confidence / --tag / --clear-tags`；evidence 与外部 vector 通过 Rust API 更新。
- **可恢复的 `clear_all` 事务**：把 staging、archival、snapshots、knowledge、workflow 的业务数据与 `context_state.json` 先原子 rename 到 workspace 下的 `.agfm-clear-tx/` 备份，清单先写 `preparing`，全部移走后才写 `committed`，随后重置内存、重建空目录并清理备份。
  - 移动 / 提交前失败会把已移走的路径逆序移回原处，内存状态不变。
  - 进程中途退出后，下次打开 workspace 会自动回滚 `preparing` 事务，或丢弃 `committed` 事务的备份完成清理。
  - `meta.json`、`.agfm.lock` 与目录结构保留；返回的文件数现在包含 `context_state.json`。
- **诊断与写者协调**：`DoctorReport` 新增 `busy`。独立 `diagnose_workspace` 会对已存在的 `.agfm.lock` 取共享锁并持有到扫描结束；若已有活跃写者，返回 `healthy=false, busy=true, checked_files=0` 与一条 `layer="workspace"` 的“未扫描，请稍后重试”提示，而不是把正在追加的尾行报告为损坏。已经持有独占锁的 `MemoryHub::doctor()` 直接扫描自己的 workspace，仍可正常诊断。

## 自 v0.1.1 以来的其它加固

- `clear_context` 在上下文清空保存失败时回滚本次自动创建的 `before_context_clear` 快照。
- 同一批 staging 扫描内重复的 `(category, dedup_id)` 只写入一条 `ARCHIVE_ENTRY`，重复项计入 `skipped`。
- 决策审查 ID 从 32 位 `decision_<8hex>` 加长到 64 位 `decision_<16hex>`，写盘前检查目标文件未占用，避免覆盖历史审查记录。

## 兼容性说明

- 新增公开导出 `KnowledgeUpdate` 与两个更新方法；`RememberRequest::remember` 的规则不变（同文仍返回 `unchanged`，改正文仍走冲突确认 / 覆盖路径）。
- `DoctorReport` 的 Rust 结构与 `--json` 输出新增 `busy` 字段；`busy=true` 表示未扫描，不代表损坏。
- `MemoryHub::clear_all` 语义升级为事务，返回的文件数包含 `context_state.json`；成功提交后仍保留 `meta.json`、锁、空目录与空上下文文件，hub 可继续使用。

## 安装

```toml
# Cargo.toml
[dependencies]
ai-game-for-memory = "0.1.2"
```

```bash
cargo install ai-game-for-memory --version 0.1.2 --locked
```

也可以在 [crates.io](https://crates.io/crates/ai-game-for-memory/0.1.2) 查看本版本。

## 验证

- **Windows**（`x86_64-pc-windows-msvc`，Rust 1.85.1，原生）：`cargo fmt --all --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`（118 项）、`cargo run --locked --example demo`、`cargo doc --no-deps --locked`（`RUSTDOCFLAGS=-D warnings`）全部通过。
- WSL Debian（Rust 1.85.1）上 fmt / clippy / 118 项测试 / demo 也通过。
- 测试构成：39 个单元测试 + 78 个集成测试 + 1 个文档测试；CI 只运行 `windows-latest`，工具链固定 Rust 1.85.1。

## 已知边界

- 默认单写者、本地文件；没有多写者 / 分布式 / 加密 / WAL，也没有百万级文档性能验证。`clear_all` 的事务只覆盖本方法触及的业务数据，不把跨分类归档追加变成数据库事务。
- JSONL 追加是写入 + flush，没有逐条 fsync；掉电可能丢失最后若干条已 flush 的记录。归档跨多个分类文件仍靠 `(category, dedup_id)` 幂等重放收敛。
- 独立 `diagnose_workspace` 遇到活跃写者时返回 `busy=true`（不扫描）；`hub.doctor()` 在持锁 hub 内不受影响。诊断仍不做跨层一致性校验。
- `update_metadata` 不修改正文；改正文使用 `remember`。它也不提供按 JSON Patch / 任意字段写入。
- 检索是词面 BM25 + 词袋哈希向量，不做真正的语义 embedding（可传外部向量）。
- 可信度字段与决策审查的结构声明都由宿主负责如实填写；库不提供安全边界。
- 旧 Python 原型的 `rag_index/documents` 知识不自动迁移；旧 `context_state.json` 与快照中的纯文本上下文可读。

完整变更见 [CHANGELOG](https://github.com/kuugakw/ai-game-for-memory/blob/v0.1.2/CHANGELOG.md)。
