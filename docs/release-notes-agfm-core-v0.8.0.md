# AGFM Core 0.8.0 — 资源有界、事务一致与检索增强

发布日期：2026-12-27。上一发布：0.7.0。本版核心磁盘 schema 仍为 **6**。

0.8.0 把原 `main` 预览的全部开发内容收口为正式发布：核心包版本由 0.7.0 升至 0.8.0；独立协议 crate
`agfm-core-protocol` 为 0.8.0（`publish = false`，协议 v6），可选 C ABI 预览 `agfm-core-ffi` 为 0.1.0
（`publish = false`）。crates.io 发布物只有核心 `agfm-core`；协议与 FFI 源码随 0.8.0 的 GitHub 源码发布与 tag 提供，
不单独上 crates.io。

## 本版重点

### 资源有界但不冒充全局配额

- 知识 / Episode 写侧 `QuotaPolicy`：每命名空间条目计数、单条持久化大小、两者合计状态字节与批量操作数上限；
  默认不限制，超限写前拒绝。支持运行时替换策略与用量观测；`Config.persist_quota_policy` 默认关闭，启用时只由
  `set_quota_policy` 原子持久化。
- `workspace_usage` / `agfm usage` 只读报告 13 个区域的实际磁盘占用，不等于配额。
- `Config.workspace_admission_bytes` / `AGFM_WORKSPACE_ADMISSION_BYTES` 是可选高水位准入：在受检的 `MemoryHub`
  增长入口到线后拒绝写入，仍允许读取、删除、清理、恢复；允许单次写入从线下跨线，不是绝不超线的硬配额。
  当前原生 `MemorySession` 单条写、自动快照与归档等路径存在覆盖缺口，不能把它当作全入口强制边界；精确范围和缺口见使用手册。

### 批量写 / 删与失败隔离

- `MemoryHub::write_batch` 覆盖知识写入 / 删除、Episode 记录 / 删除、概念 upsert / 关系 relate / 概念与关系删除。
  整批结果只在提交后返回；失败后若回滚与 Store 重建成功，`knowledge/`、`episodes/`、`graph/` 与内存视图恢复批前状态。
  回滚或重建失败则进入 poisoned，live 可能暂时保留部分变更或事务残留，必须放弃句柄并重新打开以继续恢复。
- `.agfm-batch-tx` 的 `preparing` / `committed` 残留由下次打开继续恢复，`doctor` 报告，`agfm recover` 可显式完成并复检；
  doctor 同时报告残留年龄与可配置 stale 阈值。
- `MemorySession::write_batch` 对令牌可写命名空间逐项预检；协议 `ScopedEngineMemory` 同样支持权限内知识、Episode
  与概念图批处理，管理命令仍返回 `permission_denied`。
- `MemoryHub` 进入 poisoned 后拒绝范围补齐到 `close` 等变更入口；必须释放后重新打开，不能把 poisoned 当作已回滚成功。

### 长文档与检索性能

- 新增固定字符窗口 passage BM25：Rust API `search_passages`、独立 `agfm passage <query>` 与
  `agfm recall --passages`，协议 v6 `recall` 可选返回 `passages`（仅 BM25）。窗口可配置字符数与重叠，不切词语义、
  不改原文；默认整篇 `search` 的评分与结果不变。
- passage 有独立有界 LRU、跨查询复用的进程内窗口词频索引；`MemoryHub::build_passage_index` /
  `agfm knowledge build-passage-index` 可显式预构建持久固定窗口词频缓存。写入活动参数清单后，正常获准的知识新增 /
  改正文会按清单参数自动刷新对应单篇，删除清理，显式换参重建全部；缓存写失败不阻止知识写入，损坏清单只关闭自动
  维护 / 复用，显式构建可修复。
- 知识、Episode、passage 与图关联结果都有容量有界缓存；知识 / Episode 支持 `required_tags`；支持显式关闭结果缓存复核。
- BM25 / 哈希向量从 token postings 取候选并复用语料 df / total_len；相似冲突用最稀有前缀 postings 收窄并复用内存
  索引。外部 `query_vector` 使用按非零维度组织的紧凑外部向量倒排与预计算范数，精确累加点积；Vector / Hybrid 保留
  原余弦 f64 分数、正分门槛、RRF、trust 与 hidden 语义。稠密向量仍是精确计算，不是 ANN。
- 新增可重复的 `examples/retrieval_bench.rs` 冒烟入口，并保留 2000 / 10000 文档查询观测。它们不是十万级容量或
  稳定吞吐承诺。

### 诊断与宿主接口

- `RememberResult.structured_conflicts` 在原 `number` / `url` / `switch` 之外新增 `attribute`：对显式非布尔
  `key=value` / `key:value` 规范化报告命名属性变化（例如 `默认端口=8080 → 默认端口=9090`）。它只在原
  `existing_doc_id` / `similar_text` 已触发确认后出现，不改变 Jaccard、冲突候选或确认闸门；布尔值仍只归 `switch`。
- 协议升至 **v6**：在 0.7.0 发布的 v1（18 个命令）基础上，v2 增加 `write_batch` 与 `quota_exceeded`；v3 增加
  `get_quota` / `set_quota_policy`；v4 增加 `get_workspace_usage`；v5 增加知识 / Episode 批删；v6 增加概念图批操作，
  同时为检索增加 `required_tags` 与可选 passage 字段 / 响应，最终 22 个命令。`EngineMemory`、JSON envelope 与稳定错误 `code` 的边界不变。
- `ScopedEngineMemory` 是令牌作用域的 Rust 协议句柄，不暴露 `MemoryHub`；它不是操作系统沙箱。可选 `agfm-core-ffi`
  提供全权 / 受限打开、JSON 执行、释放与 C 头文件，仍是源码预览，完成的是 Windows DLL 的 Python ctypes smoke，
  不是生产稳定 C ABI 或真实 C 编译器全矩阵验证。
- 文档中的 Rust 示例纳入编译测试，README / 使用手册 / 协议 / 运行数据 / 设计与本发布说明统一到 0.8.0。

## 兼容性与迁移

- **磁盘 schema 6 不变**：0.8.0 可直接打开 0.7.0 的 schema 6 workspace，无需迁移；升级前仍建议备份并关闭所有 hub。
  0.6.0 起已声明 schema 6；0.2.x–0.5.x 二进制不能读写 schema 6，不要用旧二进制回写新版本 workspace。
- 核心 `agfm-core` 0.8.0 提供从 0.7.0 的升级路径，但需按 1.0 前 minor 的 Rust API 变化检查代码（见下条的枚举 / 结构增量，
  不能视为无条件直接替换）。`0.2.1` 本身是已发布的历史版本；0.7.0 之后 `main` 清单曾继续用该号作未发布的
  开发占位，那些后续提交不属于 0.2.1 发布包，本次以 0.8.0 正式收口。
- **协议破坏性升级**：v6 服务拒绝 v1–v5 请求与响应；客户端必须发送 `protocol_version = 6` 并处理 `quota_exceeded`。
  协议 crate 仍 `publish = false`，独立于核心包版本和磁盘 schema。
- 1.0 前的 minor 包含公开枚举 / 结构增量：新增 `StructuredConflictKind::Attribute` 等，对扩展枚举做穷尽 `match`
  或直接构造已扩展公开结构的下游可能需要更新；builder 用法保持。批事务仅覆盖知识、Episode 与概念图，不是整个
  workspace 的 WAL。
- 保留边界：没有硬配额预留 / 速率限制，没有语义分块 / 向量 chunk index，没有后台定时清理或外部告警投递，
  没有独立进程隔离 / OS 安全沙箱；`agfm-core` 仍是单写者本地文件内核。

## 验证

- Windows + Rust 1.100.1：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` **261** 项通过：60 单元、177 项 core 集成、10 项协议集成、2 项 FFI 集成、12 项文档测试。
  单跑 `cargo test --doc --workspace --locked` 是重跑同一批 12 项文档测试，不额外加到 261。
- `cargo run --example demo --locked`、FFI DLL 构建与 Python ctypes smoke、文档链接检查均通过；
  `cargo package -p agfm-core --locked` 的发布包清单与独立打包验证见发布提交。
- CI 为 `windows-latest` + Rust 1.85.1；macOS / Linux 与大规模稳定吞吐仍不在保证内。

正式变更总览见 [CHANGELOG](../CHANGELOG.md)，发布前逐项工程快照见
[0.8.0 开发过程记录](development-history-agfm-core-v0.8.0.md)；使用与边界见 [USAGE](USAGE.md)，协议迁移见 [PROTOCOL](PROTOCOL.md)。

许可：MIT。

## 发布后勘误

本说明在 0.8.0 发布后校正了四处文档偏移：schema 6 不兼容范围应为 0.2.x–0.5.x（0.6.0 已发布 schema 6）；
`0.2.1` 是正式历史版本，只有 0.7.0 之后的延续开发态是占位；批量失败“无部分写入”以回滚 / 重载成功或重开恢复成功为前提；
261 项测试已包含 12 项文档测试。v6 摘要另补齐了同版新增的标签过滤与 passage 字段。已发布的 crates.io 制品和
`agfm-core-v0.8.0` tag 不可改写；这里的 261 项、旧行为与限制仍是 0.8.0 制品的真实说明。
后续审计确认该版还存在确认字段、会话过期、poisoned / 高水位覆盖与 Episode 更正配额的实现缺口；
这些修正在 **[0.8.1 发布说明](release-notes-agfm-core-v0.8.1.md)** 中交付，**不在 0.8.0 制品内**。
高水位 / poisoned / 确认权的准确边界、`ScopedEngineMemory` 命令范围、协议解析容差与 CLI 选项说明也随
[0.8.1 源码发布与主分支文档](README.md) 更正。
