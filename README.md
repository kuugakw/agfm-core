# AGFM Core

[![tests](https://github.com/kuugakw/agfm-core/actions/workflows/tests.yml/badge.svg)](https://github.com/kuugakw/agfm-core/actions/workflows/tests.yml)
[![Rust](https://img.shields.io/badge/Rust-1.85.1%2B-orange.svg)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Release](https://img.shields.io/badge/release-0.11.1-blue.svg)](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.11.1)
[![crates.io](https://img.shields.io/crates/v/agfm-core.svg)](https://crates.io/crates/agfm-core)
[![docs.rs](https://docs.rs/agfm-core/badge.svg)](https://docs.rs/agfm-core)

> 给**本地 / 离线 AI 应用与 Agent** 用的分层记忆内核：纯 Rust、纯文件（JSON / JSONL）、零网络依赖、无数据库。
> 上下文有界，记忆跨会话保留；状态可快照恢复，知识可追溯与更正，模型自述默认未确认，高风险决策先过结构闸门。

**仓库**：<https://github.com/kuugakw/agfm-core> · **crate**：`agfm-core` · **Rust 导入名**：`agfm_core` · **CLI**：`agfm`

## 版本状态

> **0.11.1 已发布（2026-12-30）。** Cargo 版本 `0.11.1`，磁盘 schema **7**，线协议 **v10**（与 0.11.0 相同）。
> 安装、升级与行为变化见[0.11.1 发布说明](docs/release-notes-agfm-core-v0.11.1.md)。

| 通道 | 版本 | 磁盘 schema | 线协议 | 说明 |
|---|---|---|---|---|
| **最新发布** | **0.11.1**（2026-12-30） | **7** | **v10**（28 个命令） | [crates.io](https://crates.io/crates/agfm-core/0.11.1) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.11.1)。每小时流水默认逐条同步、证据信任下限、失败语义修正与测试证据。 |
| 上一版 | **0.11.0**（2026-12-29） | 7 | v10（28 个命令） | 主张时间线、确定性维护、质量基准、带残留报告的定向硬擦除；schema 6 自动升级到 7。 |

已发布版本为 0.1.0、0.2.1、0.3.0–0.11.1；0.2.0 是未单独发布的开发里程碑。完整历史和每版说明见[文档索引](docs/README.md#发布历史)。

## 0.11.1 新增什么

| 能力 | 解决什么问题 | 主要入口 |
|---|---|---|
| **每小时流水默认持久** | 小时文件不再只 flush 到 OS 缓存；每条成功追加要求数据同步，失败向调用方报错 | `Config::sync_jsonl_writes = true`；`--no-sync-jsonl-writes` / `.with_sync_jsonl_writes(false)` 可显式退出 |
| **证据信任下限** | 需要只读已确认事实时，在评分、top-k 与预算前过滤低信任候选；默认 0 保持原行为 | `EvidenceOptions::min_trust`、CLI `evidence --min-trust N` |
| **本次 CLI 窗口覆盖** | 在不改持久默认值的前提下，用模型可承受的估算窗口运行一次 CLI | `--context-max-tokens`、`--context-eviction-ratio` 及对应环境变量 |

本版还修复了 Windows 上底层 JSONL 追加最终同步失败后无法用 append 句柄回滚的问题。schema 7、协议 v10 与命令集不变；
`min_trust` 只在 Rust / CLI 暴露，没有新增线协议字段。完整示例、返回类型、失败语义和限制见
**[AGFM Core 0.11.1 发布说明](docs/release-notes-agfm-core-v0.11.1.md)**；0.11.0 的主张时间、维护、质量基准与擦除指南保留在
[0.11.0 发布说明](docs/release-notes-agfm-core-v0.11.0.md)。

## 这是什么

`agfm-core` 是宿主无关的通用记忆内核，不绑定聊天、游戏或某个模型，只处理宿主传入的动作、事实、事件、决策与状态。

```text
本地 AI 应用 / Agent 宿主
   │  写入过程、事实、事件、决策与状态
   ▼
MemoryHub（Rust 库 / agfm CLI / 版本化协议）
   ├── staging · archival     过程流水与分类归档
   ├── snapshots · checkpoints 状态快照、全量检查点与时间线分支
   ├── context               有界上下文窗口
   ├── knowledge             可检索、可追溯、可更正的知识
   ├── episodes              谁 / 何时 / 发生了什么 / 直接因果
   ├── graph                 概念、加权关系和有界多跳联想
   ├── decisions · behaviors  决策审查与行为三态
   └── access                命名空间、能力令牌与访问审计
```

它**不是** DSH 插件、聊天记录收藏夹、向量数据库、托管服务、分布式存储或安全沙箱。相关项目：

- [`ai-game-for-memory`](https://github.com/kuugakw/ai-game-for-memory)：角色记忆 / 存档，提供多角色、长周期、有状态场景经验；
- [`dsh-ai-for-memory`](https://github.com/kuugakw/dsh-ai-for-memory)：DSH 项目记忆插件，提供产品与治理经验；
- **本仓库**：把验证过的通用机制做成可嵌入的 crate、CLI 与宿主协议。

为什么这样分层、各层保证什么、扩展时要守住哪些不变量，见[设计说明](docs/DESIGN.md)。

## 快速开始（0.11.1）

### Rust 库

```toml
[dependencies]
agfm-core = "0.11.1"
```

```rust,no_run
use agfm_core::{MemoryHub, RememberRequest, SearchOptions};

fn main() -> Result<(), agfm_core::MemoryError> {
    let mut hub = MemoryHub::open("project_memory")?;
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

更多示例见[示例说明](examples/README.md)。升级或在空临时 workspace 验证 0.11.1 时，从[安装与升级边界](docs/release-notes-agfm-core-v0.11.1.md#安装与升级边界)开始；备份与兼容细节见[兼容与升级](docs/release-notes-agfm-core-v0.11.1.md#兼容与升级)。

### CLI

```bash
cargo install agfm-core --version 0.11.1 --locked

agfm -w project_memory remember "项目默认端口是 8080" --category project_facts --source dialogue
agfm -w project_memory recall "默认端口" --top-k 3
agfm -w project_memory snapshot create before_change --state '{"theme":"dark"}' --include-context
agfm -w project_memory doctor
```

`-w` 可放在子命令前后，也可用 `AGFM_WORKSPACE` 指定。完整参数、退出码与 JSON 形状见[CLI 参考](docs/CLI.md)。

### 作为宿主协议使用

`agfm-core-protocol` 是独立、`publish = false` 的单向依赖 crate，提供类型化命令与带 `protocol_version` 的 JSON 信封。

- 最新发布的 **0.11.1** 随附协议 **v10**（28 个命令，与 0.11.0 相同）：`run_maintenance`、`erase_knowledge`、`claim_timeline`，以及知识主张时间和 `as_of` 字段。
- 上一版 **0.10.0** 使用协议 **v9**（25 个命令）；v1–v9 请求被 v10 明确拒绝。

`EngineMemory` 是全权宿主句柄；`ScopedEngineMemory` 只允许令牌权限内的知识 / Episode 命令和批次写入，拒绝管理命令。非 Rust 宿主可使用同一源码树里的 C ABI 预览 `protocol/ffi`；它不是额外沙箱。详见[协议参考](docs/PROTOCOL.md)。

## 主要能力

- **可审查的知识**：来源 / 验证 / 置信度、冲突闸门、证据与修订记录；BM25 + 本地哈希向量，可补外部向量。
- **有选择的记忆**：重要度、`pinned`、逻辑时钟衰减、TTL、不会自动删除的软归档，以及显式强化。
- **可解释的回忆**：`recall_evidence` 按可替换的 token 计数在预算内从知识、passage、Episode 和图关联选证据（默认保守估算，
  Rust 宿主可传真实 tokenizer），返回引用、理由、分数分解与图路径；`render_evidence_for_model` / CLI `evidence --prompt`
  另把图路径渲染为模型可读的名称、方向、类型、权重和备注，不改变 JSON 中的稳定 ID。
  宿主模型生成的同义查询可经 `recall_evidence_with_query_variants` / CLI `--query-variant` 与原始查询融合，跨查询去重并共用一次预算；
  Rust 宿主还可用 `..._and_token_counter` 在最终融合排序后给仍需预算判定的候选做真实逐条计数；被最终 `top_k` 排除的变体候选不调用。
- **过程与事实分开**：Episode 保存事件、参与者、因果、撤回 / 更正；知识由 Episode 显式巩固，不自动改写。原始 staging /
  archival 可用宿主专属的 `search_raw_history` / CLI `history-search` 只读词面回找，带文件行号引用并报告坏行；默认按字节与
  非空行数限制扫描，预算耗尽明确标为不完整；不自动重注或变成知识。
- **写入安全与恢复**：显式配额与高水位准入、原子批量写删、快照、全量检查点、恢复事务、poisoned 状态与 doctor。
  Basalt 宿主可用独立脚本把 Core 定向擦除与引擎 clear／unload／重载串起来：workspace 外的持久意图先于删除落盘，`--guard`
  在确认完成前阻止流量，`--resume` 可从失败阶段继续；Core 残留扫描流式匹配原文／JSON 转义 ID，不再整文件读入内存；
  doctor 的 JSONL 校验也按行流式读取，并明确报告超过 8 MiB 的未校验行；Core 的 `verified_clean` 本身不声称模型 KV 已忘。
- **保护域**：命名空间、带范围和到期时间的令牌、受限会话与访问审计。

各层的字段、行为和边界以[使用手册](docs/USAGE.md)为准。

## 文档导航

| 你想做什么 | 从这里开始 |
|---|---|
| 了解 0.11.1 的持久化变化、升级与限制 | **[0.11.1 发布说明](docs/release-notes-agfm-core-v0.11.1.md)** |
| 回看 0.11.0 的主张时间、维护、质量与擦除指南 | [0.11.0 发布说明](docs/release-notes-agfm-core-v0.11.0.md) |
| 安装已发布版、查配置、数据目录、升级与体检 | [运行与数据](docs/OPERATIONS.md) |
| 系统地了解每一层：概念、常用 API、行为与边界 | [使用手册](docs/USAGE.md) |
| 查 `agfm` 命令、参数、JSON 与退出码 | [CLI 参考](docs/CLI.md) |
| 非 Rust 宿主 / 语言桥：JSON 命令和错误码 | [协议参考](docs/PROTOCOL.md) |
| 查公开类型、方法签名、默认值与返回结构 | [Rust API 文档（docs.rs）](https://docs.rs/agfm-core) |
| 看所有文档、发布历史和版本范围 | [文档索引](docs/README.md) |
| 跑示例、参与开发、跑完整验证 | [示例说明](examples/README.md) · [贡献指南](CONTRIBUTING.md) |
| 看每个版本改了什么 | [CHANGELOG](CHANGELOG.md) |

## 兼容与边界

- **0.10.0** 使用磁盘 schema 6、协议 v9。它不能打开已升级到 schema 7 的 workspace；要回退程序请恢复升级前的完整备份。
- **0.11.1 不改变磁盘格式**：schema 7 workspace 可直接使用，无需迁移。0.11.0 打开 schema 6 workspace 时已自动升级为 schema 7。
- **Config 新增公开字段 `sync_jsonl_writes`**：使用 `Config::new` / builder 的代码不受影响；写完整 struct literal 的下游需要补该字段或改用 builder。
- 单机本地文件、每 workspace 独占锁；没有多写者协调、加密静态存储或 WAL。保护域覆盖知识 / Episode / 概念图，不把宿主私有层变成安全边界。
- 检索是词面 BM25 与哈希词袋向量，不是语义模型；可信度字段、令牌签发与业务真实性由宿主负责。
- 0.11.0 的擦除、维护和质量指标都有明确边界，不能把它们当成通用数据销毁、后台自治或语义质量裁判；详见[0.11.0 发布说明](docs/release-notes-agfm-core-v0.11.0.md)。

## 开发与许可

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --example demo
cargo run --example memory_quality -- --json
```

MIT License，见 [LICENSE](LICENSE)。
