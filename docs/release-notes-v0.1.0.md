# AI Game for Memory v0.1.0

发布日期：2026-12-17 · 首个正式 Rust 版本

Python 原型（`prototype` 分支，已冻结、不再更新）重构为独立的 Rust 记忆引擎：
库 `ai_game_for_memory` + 命令行 `agfm`。纯 Rust、纯文件（JSON / JSONL）、零网络依赖、无数据库。

## 本版亮点

- **七层记忆**：临时流水 staging、分类归档 archival、精确快照 snapshots、知识库 knowledge、决策审查 decisions、行为三态 behaviors、有上界的上下文 context。
- **知识治理**：知识卡片带 `source / provenance / verified / confidence / tags / evidence / revision / changes`；模型自述默认未确认，检索降权；`confirm_knowledge` 才升级为已验证。
- **冲突闸门**：改写已有 `doc_id` 或与同分类已有条目高度相似 → 返回 `needs_confirmation`，不改盘；`confirm=true` 才覆盖 / 更新，旧正文入 `changes`，`revision + 1`。
- **本地检索**：NFKC 归一化、中文单字 + bigram、BM25 + 128 维哈希向量 RRF 融合、标签 / 分类入索引、命中摘要、可选外部向量；未确认模型知识的 trust 权重 0.70。
- **决策审查**：不再按理由长度判定；`irreversible=true` 一律拒绝，可逆必须给出 `recoverable_via`，缺信息返回 `needs_more_info`。长度统计仅作审计。
- **持久化硬化**：整文件 JSON 原子写；workspace 独占锁；JSONL 半行修复、坏行跳过；`doctor()` 体检；`meta.json` 格式版本。
- **CLI `agfm`**：stage / archive / remember / recall / snapshot / decide / behavior / context / cleanup / stats / doctor / clear-all，全部支持 `--json`。
- **工程**：89 项测试（37 单元 + 51 集成 + 1 文档测试）、[`examples/demo.rs`](https://github.com/kuugakw/ai-game-for-memory/blob/v0.1.0/examples/demo.rs)、[README](https://github.com/kuugakw/ai-game-for-memory/blob/v0.1.0/README.md)、[设计说明](https://github.com/kuugakw/ai-game-for-memory/blob/v0.1.0/docs/DESIGN.md)、Windows CI（fmt + clippy + test + demo）。

## 安装

```toml
# Cargo.toml
[dependencies]
ai-game-for-memory = { git = "https://github.com/kuugakw/ai-game-for-memory", tag = "v0.1.0" }
```

```bash
cargo install --git https://github.com/kuugakw/ai-game-for-memory --tag v0.1.0 --locked
```

crates.io 尚未发布。

## 验证

- **Windows**（`x86_64-pc-windows-msvc`，Rust 1.85.1，原生）：`cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（89 项）、`cargo run --example demo` 全部通过。
- WSL Debian（Rust 1.85.1）上同一套检查也通过。
- CI 只运行 `windows-latest`，工具链固定 Rust 1.85.1。

## 已知边界

- 默认单写者、本地文件；不是分布式存储或数据库事务，没有逐条 fsync。
- 检索是词面 BM25 + 词袋哈希向量，不做真正的语义 embedding（可外传向量）。
- 可信度字段与决策审查的结构声明都由宿主负责如实填写；库不提供安全边界。
- 旧 Python 原型的 `rag_index/documents` 知识不自动迁移；旧 `context_state.json` 与快照中的纯文本上下文可读。

完整变更见 [CHANGELOG](https://github.com/kuugakw/ai-game-for-memory/blob/v0.1.0/CHANGELOG.md)。
