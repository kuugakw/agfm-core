# AGFM Core

[![tests](https://github.com/kuugakw/agfm-core/actions/workflows/tests.yml/badge.svg)](https://github.com/kuugakw/agfm-core/actions/workflows/tests.yml)
[![Rust](https://img.shields.io/badge/Rust-1.85.1%2B-orange.svg)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Release](https://img.shields.io/badge/release-0.10.0-blue.svg)](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.10.0)
[![crates.io](https://img.shields.io/crates/v/agfm-core.svg)](https://crates.io/crates/agfm-core)

> 给**本地 / 离线 AI 应用与 Agent** 用的通用分层记忆引擎：纯 Rust、纯文件（JSON / JSONL）、零网络依赖、无数据库。
>
> 上下文有明确上界，记忆默认可超过单次上下文窗口（写入侧也支持可选配额与高水位准入）；状态用快照精确恢复，知识用本地检索按需取出；模型自述默认未确认，
> 冲突改写必须先确认；高风险决策按结构闸门审查，而不是按文笔长度。

**仓库**：<https://github.com/kuugakw/agfm-core> · **crate**：`agfm-core` · **库导入名**：`agfm_core` · **命令行**：`agfm`

## 当前状态

| 通道 | 版本 | 内容 |
|---|---|---|
| **最新发布** | **0.10.0**（2026-12-29） | [crates.io](https://crates.io/crates/agfm-core/0.10.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.10.0) · tag `agfm-core-v0.10.0` · 磁盘 schema **6**、协议 **v9**。派生记忆证据审计与显式软归档隔离：识别 Retracted / Superseded / Missing Episode 来源，预览不改盘，隔离幂等可恢复。 |
| 上一发布 | **0.9.0**（2026-12-29） | [crates.io](https://crates.io/crates/agfm-core/0.9.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.9.0) · 磁盘 schema **6**、协议 v8。预算受限的跨层证据回忆 `recall_evidence`：四路候选、五信号可解释评分、引用与理由、确定性 token 装入。 |
| 较早发布 | **0.8.2**（2026-12-28） | [crates.io](https://crates.io/crates/agfm-core/0.8.2) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.8.2) · 磁盘 schema **6**、协议 v7。确认权语义纳入新协议版本；隐藏命名空间错误脱敏、作用域错误映射与 poisoned / 门禁 / 补偿边界。 |
| 较早发布 | **0.8.1 / 0.8.0**（2026-12-27） | [0.8.1](https://crates.io/crates/agfm-core/0.8.1) · [0.8.0](https://crates.io/crates/agfm-core/0.8.0) · 磁盘 schema **6**。确认权与配额 / 会话门禁修正；资源配额与原子批量事务、固定窗口 passage 与持久索引、外部向量倒排、命名属性冲突诊断、线协议 v6 与 C ABI 预览源码。 |
| 更早发布 | **0.7.0**（2026-12-27） | [crates.io](https://crates.io/crates/agfm-core/0.7.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.7.0) · tag `agfm-core-v0.7.0` · 磁盘 schema **6**。引入独立可选宿主协议 v1。 |
| 历史发布 | **0.2.1**（2026-12-27） | [crates.io](https://crates.io/crates/agfm-core/0.2.1) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.2.1) · 发布提交 `d2b3ee0` · 磁盘 schema **2**。包含保护域（0.2.0）与共同底座加固（0.2.1）。 |
| 早期发布 | **0.1.0** | [crates.io](https://crates.io/crates/agfm-core/0.1.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.1.0) · 通用内核初版。 |

从 crates.io 或 `agfm-core-v0.10.0` 标签安装得到的是 **0.10.0**；已发布版本是 0.1.0、0.2.1、0.3.0–0.10.0。**0.2.0 未单独发布**，它的保护域能力随 0.2.1 首次进入发布包。0.9.0 新增只读的预算证据回忆；0.10.0 补上来源撤回 / 更正后的派生证据审计与显式隔离，不改变磁盘格式或自动改写知识。
核心磁盘 schema 仍为 6：0.7.0 的 schema 6 workspace 无需迁移；0.6.0 起已声明 schema 6，0.2.x–0.5.x 二进制不能读写 schema 6。升级前请备份。迁移细节见 [运行与数据](docs/OPERATIONS.md)。

> **未发布主线**：当前本地 `main` 正在累积 **0.11.0（未发布）**：主张级时间区间 / 取代链 / `as_of` 查询（schema 升 7、协议 v10）
> 与显式确定性维护、记忆质量基准、带统一残留报告的定向硬擦除已实现，并已接入协议 v10 与 CLI（`timeline` / `maintain` / `erase`）。**尚未发版**，不推送 tag、不发布 crate。进度见
> [0.11.0 开发说明](docs/release-notes-agfm-core-v0.11.0.md)。以上稳定版本号与安装示例仍指已发布 0.10.0。

## 这是什么

`agfm-core` 是能嵌进离线 Agent、桌面本地 AI、本地服务等应用的**通用记忆内核**：它不绑定业务领域，只通过宿主传入的动作、事实、决策与状态工作。

```text
本地 AI 应用 / Agent 宿主
   │  写入动作、对话、事实、决策、状态
   ▼
MemoryHub（Rust 库 / agfm CLI）
   ├── staging   临时流水：每一步过程追加写 JSONL
   ├── archival  分类归档：按粗分类整理，幂等可重放
   ├── snapshots 快照：保存 / 精确恢复任意状态与上下文
   ├── knowledge 知识库：可检索、可审查、可更新
   ├── decisions 决策审查：正反合 + 可逆性 / 恢复路径闸门
   ├── behaviors 行为三态：可复用、可完成、可退场
   ├── context   上下文窗口：有 token 上界，清空前自动快照
   ├── access    保护域：命名空间 + 能力令牌 + 访问审计（0.2.0）
   ├── episodes  Episode 事件记忆（0.4.0）：谁 / 何时 / 发生了什么 / 直接因果
   ├── graph     概念关系图（0.5.0）：概念、加权有向关系、有界多跳联想
   └── checkpoints 全量记忆检查点（0.6.0）：完整副本、恢复事务、时间线分支
```

它**不是** DSH 插件、聊天记录收藏夹、向量数据库或托管服务，也不是生产级分布式存储或安全边界。它和另外两条线的关系：

- [`dsh-ai-for-memory`](https://github.com/kuugakw/dsh-ai-for-memory)：面向 DSH 的项目级记忆插件，提供产品与治理经验；
- [`ai-game-for-memory`](https://github.com/kuugakw/ai-game-for-memory)：面向游戏的角色记忆 / 存档，提供有状态、多角色、长周期场景的结构经验；
- **本仓库**：把上述验证过的通用机制做成宿主无关的 crate + CLI。OS 是当前的选题与排序方向（隔离、回收、恢复、审计、稳定接口），**不是领域限定**。

为什么这样取舍，见 [设计说明](docs/DESIGN.md) 与 [OS 方向](docs/OS_DIRECTION.md)。

0.10.0 源码随附独立的 opt-in 宿主协议 crate `agfm-core-protocol` 0.10.0（`publish = false`，单向依赖本 crate，核心不反向依赖）：
类型化 `EngineCommand` / `EngineReply` 与带 `protocol_version` 的 JSON envelope，稳定错误 `code`。见 [协议参考](docs/PROTOCOL.md)。
协议当前为 **v9**：在 0.7.0 发布的 v1 基础上，v2 增加 `write_batch` 与 `quota_exceeded`；v3 增加 `get_quota` / `set_quota_policy`；
v4 增加 `get_workspace_usage`；v5 为 `write_batch` 增加知识 / Episode 删除；v6 为 `write_batch` 增加概念图操作，
并为检索增加 `required_tags` 与可选 passage 字段 / 响应（22 个命令）；v7 收紧确认字段与作用域错误语义；v8 新增第 23 个只读命令
`recall_evidence`；v9 新增第 24、25 个宿主管理命令 `audit_derived_memory` / `quarantine_invalid_derived_memory`。v1–v8 请求被明确拒绝。
Rust 侧另有 `ScopedEngineMemory` 令牌作用域句柄：只开放权限内的知识与 Episode 单条命令及 `write_batch`（v6 起
该批次可含概念图操作），不暴露 `MemoryHub`，写 / 删批次逐项预检（含概念图）；宿主管理命令一律 `permission_denied`。
需要非 Rust 宿主直接接入时，另有可选的 C ABI 预览 crate `agfm-core-ffi`（`protocol/ffi`，`publish = false`）：
提供全权 / 受限打开、JSON 执行与释放函数及 C 头文件，仍基于同一 JSON 协议、不是安全沙箱；见
[FFI 说明](https://github.com/kuugakw/agfm-core/blob/main/protocol/ffi/README.md)。
0.8.0 增加显式写侧配额（知识 / Episode 计数、单条与合计字节、批量长度、运行时调整与可选策略持久化）、`write_batch`
原子批量写 / 删事务、workspace 实际占用观测与高水位准入；检索增加有界 LRU、固定窗口 passage 与 CLI、可显式激活并自动维护的持久词频索引，以及外部向量非零维度倒排的精确累加。
0.8.1 修复 0.8.0 的实现缺口：只有 `write` 的受限会话不能再通过请求字段自行声明已验证；已建 `MemorySession` 每步重检过期与撤销；单条会话写、自动快照和归档增长统一受 poisoned / 高水位门禁；`correct_episode` 在首写前预检两份最终记录的配额。
0.8.2 把上述可观察语义收紧正式纳入 **v7**，并封堵受限会话通过跨命名空间 ID / 向量维度错误探测隐藏信息；同时让 poisoned 早退返回值、批事务内二次高水位误拒和 staging 补偿失败状态都遵守既定契约。见 [0.8.2 发布说明](docs/release-notes-agfm-core-v0.8.2.md)。
0.9.0 新增 `MemoryHub::recall_evidence` / `MemorySession::recall_evidence`、`agfm evidence` 与协议 `recall_evidence`：
一次从知识、固定窗口 passage、Active Episode 与图关联取候选，按可配置权重评分，再以确定性贪心装入 token 预算。
不调用模型、不写盘，不承诺背包最优；返回每条的稳定引用、原始 / 归一化信号、总分、理由和图路径。见 [0.9.0 发布说明](docs/release-notes-agfm-core-v0.9.0.md)。
0.10.0 新增 `audit_derived_memory` 与 `quarantine_invalid_derived_memory`：沿 `Evidence{kind:"episode"}` 找出引用已撤回、已更正或缺失
Episode 的派生知识；审计只读，隔离是显式、幂等、可恢复的软归档，不删正文 / 证据，也不自动改写 verified 或证据链。见 [0.10.0 发布说明](docs/release-notes-agfm-core-v0.10.0.md)。

## 快速开始

### 作为库使用

```toml
# Cargo.toml
[dependencies]
agfm-core = "0.10.0"

# 或直接依赖 GitHub tag / 本地仓库：
# agfm-core = { git = "https://github.com/kuugakw/agfm-core", tag = "agfm-core-v0.10.0" }
# agfm-core = { path = "../agfm-core" }
```

```rust,no_run
use agfm_core::{MemoryHub, RememberRequest, SearchOptions};

fn main() -> Result<(), agfm_core::MemoryError> {
    let mut hub = MemoryHub::open("project_memory")?;

    // 模型写入默认是未确认的“模型自述”；冲突改写需要 confirm。
    hub.remember(
        RememberRequest::new("项目默认端口是 8080", "project_facts")
            .source("dialogue")
            .tag("network"),
    )?;

    for hit in hub.search("默认端口", &SearchOptions::default().top_k(3))? {
        println!("{:.4} {} {}", hit.score, hit.doc_id, hit.snippet);
    }
    Ok(())
}
```

- 完整可运行示例：`cargo run --example demo`
- 各层字段、完整的 Rust API 与边界：[使用手册](docs/USAGE.md)（0.2.1 对应第 1–9 节；0.3.0–0.8.2 见第 10–14 节；0.9.0 预算证据回忆见第 15 节；0.10.0 派生证据审计见第 16 节）

### 作为命令行工具使用

```bash
cargo install agfm-core --version 0.10.0 --locked

agfm -w project_001_memory stage action "打开设置页" --source app_loop
agfm -w project_001_memory archive
agfm -w project_001_memory remember "项目默认端口是 8080" --category project_facts --source dialogue
agfm -w project_001_memory recall "默认端口" --top-k 3
agfm -w project_001_memory snapshot create before_change --state '{"theme":"dark"}' --include-context
agfm -w project_001_memory doctor
```

命令参数、JSON 输出、退出码与令牌用法见 [CLI 参考](docs/CLI.md)。

## 能力地图

| 能力 | 提供什么 | 状态 / 详见 |
|---|---|---|
| 临时流水 · 归档 | 按小时滚动追加过程；按粗分类幂等归档 | 0.2.1 · [使用手册](docs/USAGE.md) 第 1–2 节 |
| 快照 · 上下文 | 调用方 JSON state 与上下文精确恢复；有上界的窗口与自动淘汰 | 0.2.1 · 第 3、8 节 |
| 全量记忆检查点 | 保存 / 恢复全部业务层的完整副本；命名分支保留独立时间线；不包含 `access/` 保护域 | **0.6.0 已发布** · [第 13 节](docs/USAGE.md) |
| 知识库与本地检索 | 来源 / 置信度治理、冲突闸门、证据与版本；BM25 + 哈希向量 RRF | 0.2.1 · 第 4–5 节 |
| 决策审查 · 行为三态 | 结构闸门（不可逆一律拒绝）；`in_progress / done / retired` | 0.2.1 · 第 6–7 节 |
| 保护域 | 命名空间、能力令牌、受限会话、访问审计 | 0.2.0 引入，0.2.1 已发布 · 第 9 节 |
| 生命周期与回收 | 重要度 / `pinned`、逻辑时钟衰减、TTL、不删除的软归档、强化复活 | **0.3.0 已发布** · [第 10 节](docs/USAGE.md) |
| 通用事件记忆 | Episode 的参与者角色、直接因果、撤回 / 更正、显式巩固为知识 | **0.4.0 已发布** · [第 11 节](docs/USAGE.md) |
| 概念关系图 | 概念 / 有类型权重关系、知识概念引用、最多 8 跳的加权联想 | **0.5.0 已发布** · [第 12 节](docs/USAGE.md) |
| 宿主命令协议 | 独立 crate 的类型化命令 + JSON envelope；25 个写入 / 检索 / 预算证据包 / 派生证据管理 / 检查点 / 批量写删 / 配额管理 / workspace 占用观测命令、稳定错误 `code`、可选令牌作用域句柄 | **0.10.0 随版提供 v9（协议 crate 0.10.0，publish=false；v1–v8 请求拒绝）** · [协议参考](docs/PROTOCOL.md) |
| 配额与批事务 | 显式写侧配额；`knowledge + episodes` 与概念关系图的原子批量写 / 删、`.agfm-batch-tx` 崩溃恢复；回滚成功后仅暴露批前 / 批后，poisoned、高水位和错误文本边界覆盖受限会话 | **0.8.2 已发布** · [第 14 节](docs/USAGE.md) |
| 预算证据回忆（0.9.0） | 知识 / passage / Active Episode / 图关联统一候选；可配置五信号评分、引用、理由、图路径；同文档单粒度、超大项让位、硬 token 预算、确定性顺序 | **0.9.0 已发布** · [第 15 节](docs/USAGE.md) |
| 派生证据审计与隔离（0.10.0） | 按 `Evidence{kind:"episode"}` 发现 Retracted / Superseded / Missing 来源；只读预览，显式软归档 Active 受影响知识，幂等可恢复，不自动改写 | **0.10.0 已发布** · [第 16 节](docs/USAGE.md) |

## 文档

完整导航见 **[文档总索引](docs/README.md)**。最常用的入口：

| 文档 | 什么时候看 |
|---|---|
| [使用手册](docs/USAGE.md) | 查某一层的行为、字段、Rust API 与边界；0.2.1 至 0.10.0 的发布能力与修正均已标注 |
| [协议参考](docs/PROTOCOL.md) | 非 Rust / 跨语言宿主：版本化 JSON 命令信封、命令字段、稳定错误码与版本升级约定 |
| [CLI 参考](docs/CLI.md) | 安装 `agfm`、查命令 / 参数 / 退出码、令牌与 JSON 约定 |
| [运行与数据](docs/OPERATIONS.md) | 配置、目录布局、持久化保证、体检、schema 升级与兼容、测试门禁 |
| [设计说明](docs/DESIGN.md) | 架构、关键设计决策、不变量、测试策略与开放问题 |
| [OS 方向](docs/OS_DIRECTION.md) | 为什么按当前顺序做、已吸收的机制与路线图 |
| [共同底座](docs/SHARED_CORE.md) | 与游戏线共享的模块、0.2.1 回灌清单与同步约定 |
| [CHANGELOG](CHANGELOG.md) · [0.10.0 发布说明](docs/release-notes-agfm-core-v0.10.0.md) · [0.9.0 发布说明](docs/release-notes-agfm-core-v0.9.0.md) · [0.8.2 发布说明](docs/release-notes-agfm-core-v0.8.2.md) | 版本变化与升级说明 |

## 兼容与边界

- **单写者、单机本地文件**：每个 workspace 由操作系统级独占文件锁保护；没有多写者协调、加密或 WAL。
- **保护域只覆盖知识与 0.4.0 / 0.5.0 起的 Episode / 概念图**；令牌是宿主签发的句柄，不是用户身份认证；staging / 上下文 / 快照 / 决策 / 行为仍是宿主私有。
- **检索是词面 BM25 + 词袋哈希向量**，不是语义 embedding；可传外部向量补语义通道。
- **决策审查是流程约束，不是安全边界**；可信度字段由宿主负责如实填写。
- 详细配置、磁盘格式、从 `ai-game-for-memory` 与 Python 原型迁移的差异见 [运行与数据](docs/OPERATIONS.md)；
  设计边界见 [设计说明](docs/DESIGN.md)。

## 开发与许可

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run --example demo
cargo run --release --example retrieval_bench   # 可重复的检索冒烟基准，见运行说明
```

主要面向 Windows（`x86_64-pc-windows-msvc`）；CI 固定 Rust 1.85.1，当前 workspace 有 285 项测试。README / 协议 / 使用手册 / 运行数据中的 Rust 代码块已纳入文档编译测试。详见 [运行与数据](docs/OPERATIONS.md) 与 [设计说明](docs/DESIGN.md) 的测试章节。

- 来源与致谢：本仓库 Python 原型、同作者的 [`dsh-ai-for-memory`](https://github.com/kuugakw/dsh-ai-for-memory) 与 [`ai-game-for-memory`](https://github.com/kuugakw/ai-game-for-memory)。
- 依赖：`serde` / `serde_json`、`chrono`、`clap`、`thiserror`、`sha2`、`crc32fast`、`unicode-normalization`、`fs4`、`getrandom`。
- 许可证：MIT，见 [LICENSE](LICENSE)。
