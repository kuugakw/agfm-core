# AI Game for Memory v0.1.1

发布日期：2026-12-17 · 数据安全、故障恢复与文档修复版本

本版是 v0.1.0 的补丁版本，重点修复审计中发现的故障语义与边界问题，不改变核心数据模型和正常路径上的检索 / 治理语义。建议所有 v0.1.0 用户升级。

## 修复

- **过期清理不再吞掉坏数据**：归档扫描把无法解析的坏行计入 `failed`；`full_cleanup` 只要看到失败条目（包括坏行）就跳过过期 staging 清理，避免把尚未归档或可人工抢救的原始记录删掉。
- **损坏的 UTF-8 尾部不再卡死整层**：staging / archival 的 JSONL 按字节切行，单行截断只算该行损坏，不再让 `read_all_staging`、`process_archival`、`stats` 或后续 `append` 全部失败。追加中途 I/O 失败会关闭并丢弃行数缓存，下次重新修复尾部。
- **更完整的失败回滚**：
  - `ContextWindow` 的 `add / clear / restore_*` 保存失败时恢复内存状态；
  - `MemoryHub::stage` 在上下文保存失败时截断回滚刚追加的 staging 行；
  - `KnowledgeStore::remove` 先删除文件再更新内存，`clear_all` 遇到中途失败会从磁盘重建视图；
  - 行为状态变化使用 `pending_transition` 写前意图和带 `transition_id` 的迁移日志；普通写入失败会恢复旧状态，进程在“状态落盘”和“日志追加”之间中断则由下次打开自动补齐或清理。`append_json_lines` 写入失败会截断到追加前长度。
- **只读体检 `doctor`**：新增 `diagnose_workspace(path)`；`agfm doctor` 不再先构造 `MemoryHub`，不会创建 workspace、写 `meta.json` 或抢独占锁。损坏的 `meta.json` / `context_state.json`、workspace 不存在、目录读取失败都会进入 `DoctorReport`；`--json` 输出报告并以 2 退出。
- **知识检索边界**：`conflict_threshold = 0` 仍保留同分类规范化同文的幂等去重；查询向量与写入向量的非空 / 有限 / 维度校验加强，一个知识库只能使用一种外部向量维度；`text::cosine` 不再静默截断比较不同长度向量；`hybrid_vector_weight = 0` 不再返回零分向量命中；摘要定位使用整串 NFKC + 小写和前缀映射，修复全角与组合字符的命中定位。
- **快照**：按内嵌创建时间和同秒数值序号决定“最新”，不再依赖文件 mtime；损坏候选只在可能比当前最佳有效快照更新时报告错误，不会不报错地恢复旧状态，也不会被较旧的损坏同名文件或仅共享名称前缀的其它快照错误阻断。
- **输入 / 格式校验**：`meta.json` 校验 `format` 与合法的整数 `schema_version`；极小正的 `context_eviction_ratio` 不再导致上下文超过 token 上限。

## CLI 与 API 变化

- 退出码固定为：`0` 成功；`1` 运行期错误；`2` 数据不健康 / 部分归档失败 / 缺 `--yes`（clap 参数错误也使用 2，但输出在 stderr 且不是 JSON）；`3` 需要补充确认或信息（`remember` 的 `needs_confirmation`、`decide` 的 `needs_more_info`）；`4` 决策被拒绝。
- `--json` 下的运行期错误输出 `{"ok":false,"error":...}`；`clear-all` 缺 `--yes` 的 JSON 输出结构化 `refused` 对象。
- 低层 Store 的构造器改为 crate 内部可见，外部统一通过持有 workspace 锁的 `MemoryHub` 使用；`SnapshotStore::create/delete/clear_all`、`MemoryHub::delete_snapshot` 要求 `&mut self`；`MemoryHub::close` 改为 `&mut self`。
- `Behavior` 新增 `pending_transition: Option<BehaviorTransition>`（`None` 时不序列化，旧行为 JSON 仍可读），并导出 `BehaviorTransition`；迁移日志每行新增 `transition_id`。
- 同文 `remember` 仍只返回 `unchanged`，不应用请求里的元数据修改；升级确认状态请使用 `confirm_knowledge`。这一点已在 README 与 `RememberRequest` 文档中明确。

## 安装

```toml
# Cargo.toml
[dependencies]
ai-game-for-memory = "0.1.1"
```

```bash
cargo install ai-game-for-memory --version 0.1.1 --locked
```

也可以在 [crates.io](https://crates.io/crates/ai-game-for-memory/0.1.1) 查看本版本。

## 验证

- **Windows**（`x86_64-pc-windows-msvc`，Rust 1.85.1，原生）：`cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（108 项）、`cargo run --example demo` 全部通过。
- WSL Debian（Rust 1.85.1）上同一套检查（含 108 项测试）也通过。
- 测试构成：37 个单元测试 + 70 个集成测试 + 1 个文档测试；CI 只运行 `windows-latest`，工具链固定 Rust 1.85.1。

## 已知边界

- 默认单写者、本地文件；不是分布式存储或数据库事务，没有逐条 fsync。
- `diagnose_workspace` 不取锁；与活跃写者并发时，正在追加的 JSONL 尾行可能被报告为损坏，需要稳定结果时请在写者空闲时运行。
- 检索是词面 BM25 + 词袋哈希向量，不做真正的语义 embedding（可外传向量）。
- 可信度字段与决策审查的结构声明都由宿主负责如实填写；库不提供安全边界。
- 旧 Python 原型的 `rag_index/documents` 知识不自动迁移；旧 `context_state.json` 与快照中的纯文本上下文可读。

完整变更见 [CHANGELOG](https://github.com/kuugakw/ai-game-for-memory/blob/v0.1.1/CHANGELOG.md)。
