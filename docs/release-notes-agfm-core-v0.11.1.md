# AGFM Core 0.11.1 发布说明

> 2026-12-30。核心包版本 **0.11.1**。磁盘 schema 仍为 **7**，JSON 线协议仍为 **v10（28 个命令）**；
> 协议 crate 版本随核心到 0.11.1 但继续 `publish = false`，C ABI 预览保持独立版本 0.1.0。

0.11.1 是 0.11.0 的持久化与安全边界修订版。它没有扩展命令 / schema，主要让**已经返回成功的每小时 JSONL 流水**
默认要求同步到稳定存储，修复一个 Windows 同步失败回滚缺陷，并加入可由宿主主动选择的证据信任下限与 CLI 窗口覆盖。
0.11.0 的主张时间、确定性维护、质量基准和定向硬擦除仍在，见[0.11.0 发布说明](release-notes-agfm-core-v0.11.0.md)。

## 安装与升级边界

```toml
[dependencies]
agfm-core = "0.11.1"
```

```bash
cargo install agfm-core --version 0.11.1 --locked
cargo add agfm-core@0.11.1
```

- 从 0.11.0 升级**不需要 workspace schema 迁移**；schema 7 文件保持不变。0.10.0 及更早程序仍不能打开 schema 7。
- `agfm-core-protocol` 是源码树内的独立 `publish = false` crate，版本 0.11.1，仍依赖核心 0.11.1；不会单独发布到
  crates.io。线协议版本仍是 10，因此 0.11.0 已有的 JSON 请求 / 响应兼容，不新增 `min_trust` 字段。
- FFI 仍是预览版本 0.1.0；`agfm_protocol_version()` 继续返回 10。
- `Config` 新增公开布尔字段 `sync_jsonl_writes`。用 `Config::new(...).with_*` 的源码不受影响；如果下游逐字段写完整
  `Config { ... }` 且没有 `..Config::default()`，需要补这个字段（或改用构造器与 builder）。
- 升级真实数据前备份整个 workspace。定期同步的自动备份不能替代 schema / 版本回退前的离线副本。

## 1. 每小时流水默认逐条持久化

0.11.0 的小时文件只是按本地时间分组：每次追加 `write_all` / `flush` 后即返回，数据通常只在操作系统页缓存。
进程崩溃通常不丢，但突然断电可能丢掉尚未写回设备的一段记录；若这一小时还没有写回窗口，损失范围可能包含多条。
**文件按小时命名从来不代表只在内存或小时结束才写，也不代表每条已写回磁盘。**

0.11.1 默认 `Config::sync_jsonl_writes = true`：

| 路径 | 成功返回前的动作 | 失败时 |
|---|---|---|
| staging 每条流水 | 写整行、flush、`sync_data`，成功才推进序号并返回 | 返回 I/O 错误并丢弃该句柄 |
| archival 单条 / 批量归档 | 写完整批次、flush、`sync_data` | 向上返回错误，由调用方检查后重试 |
| 行为迁移日志 | 追加后同步 | 向上返回错误，保留原有写前意图 / 恢复约束 |
| 访问审计 | 追加后也尝试同步 | 仍是尽力写；审计 I/O 失败不改变授权结果 |

调用入口：

- 库：`Config::new(path)` 默认开启；`.with_sync_jsonl_writes(false)` 显式只 flush。
- CLI：默认开启；全局 `--no-sync-jsonl-writes`，或环境变量 `AGFM_NO_SYNC_JSONL_WRITES=true` 仅对本次打开关闭。
- 低层工具：`util::append_json_lines_durable` 要求同步；原 `util::append_json_lines` 保持只 flush 的低层语义。

因此，**升级后已成功返回并同步的本小时记录不依赖稍后的整点轮转或 OS 写回**。这不把多个文件变成事务：staging 成功、
随后写 context 失败仍可能形成跨 Store 不一致，恢复用快照、事务与 `dedup_id` 对账，没有全局 WAL。
`sync_data` 也不能替代存储栈的真实保证：Windows 上新建小时文件的目录项没有额外 fsync，硬件 / 固件 / 文件系统可能
违反或无法完成持久化承诺。本次没有真实断电仪验证；旧版本此前已写的记录也不能追溯变成已同步。

### 写后同步失败的语义

- **底层 `append_json_lines*`**：写入 / flush / 最终同步失败时，会先关闭 append 句柄，再用普通写句柄把文件截断回
  调用前长度并 `sync_all`。若截断或同步回滚也失败，返回组合 I/O 错误，不谎称恢复成功。
- **staging**：写完整行之后同步才失败时，该行可能已对读者可见。0.11.1 不自动截断它，而是返回错误、丢弃句柄，
  下次从文件实际行数恢复序号。调用方应把失败当作**结果不确定**，需要按 `dedup_id` 对账，不能直接假设“没写所以重试安全”。

逐项保证和备份边界见[持久化与失败语义](OPERATIONS.md#4-持久化与失败语义)。

## 2. 证据回忆的可选信任下限

`EvidenceOptions::min_trust(f64)`（默认 `0.0`）及 CLI `evidence --min-trust N` 接受 `[0.0, 1.0]`：

- 过滤在评分、`top_k`、去重和预算选择之前；
- 默认 0 保持 0.11.0 行为；`1.0` 只保留已确认知识及其 passage / 图关联，并排除中性 Episode；
- 它只筛候选，不修改可信度、派生关系或写入治理；不保证未确认内容一定虚假。

该选项在 Rust / CLI 可用，线协议 v10 没有新增字段。

## 3. 单次 CLI 的有界上下文覆盖

`--context-max-tokens N` 与 `--context-eviction-ratio R`，环境变量 `AGFM_CONTEXT_MAX_TOKENS` /
`AGFM_CONTEXT_EVICTION_RATIO`，只覆盖本次 CLI 打开的活动窗口估算上限和淘汰比例，不改变 workspace 默认，缺省仍是
128000 / 0.5。token 是 Core 的正文估算，不是具体模型的 tokenizer；真实服务预算还需留输出和系统提示余量。
它不改变 staging / archival 留存，也不是长期记忆检索方案。

## 兼容与升级

- **磁盘**：schema 7 不变；0.11.0 与 0.11.1 可读同一目录（不同时写，始终单写者）。schema 1–6 的旧形状由打开流程
  补缺省字段 / 目录并升到 7；本轮用独立旧形状夹具覆盖了 schema 1–6，但没有拿每个历史发布二进制逐一生成真实安装矩阵。
- **协议 / FFI**：线协议仍 v10，28 个命令不变；FFI ABI 版本 0.1.0 不变。
- **API**：新增 `Config::sync_jsonl_writes`、`EvidenceOptions::min_trust` 与 `util::append_json_lines_durable`；
  原 `append_json_lines` 的 flush-only 行为保留。没有删除公开入口。完整字段型 `Config` literal 的兼容注意见上。
- **行为变化**：默认 JSONL 追加比 0.11.0 多了稳定存储同步，吞吐会下降；需要原来 flush-only 性能的宿主必须显式关闭，
  并接受相应断电风险。升级本身不会回写或追溯同步旧流水。

## 验证结果与未证明边界

- 2026-12-30 发布门禁：`cargo fmt --all -- --check`、严格 workspace clippy、`cargo test --workspace --locked`
  与 release 模式测试通过；**48 个测试目标、311 项**。示例 `demo`、质量示例与完整发布包检查结果见发布提交记录。
- 本轮新增的证据包括：真实另一 OS 进程的 workspace 锁拒绝 / 释放、FFI NULL 与非 UTF-8 误用边界、真实 CLI
  `cleanup`、schema 3 / 4 / 6 旧形状升级、同步失败注入、Windows 真实只读文件、环境变量关闭同步。
- 24 次持续批写进程被真实强杀后的整批恢复（216/216 项）与一次本机逐条同步成本测量：
  直接 JSONL 追加平均延迟约为 flush-only 的 1.44 倍（5.345 → 7.705 ms），`stage_action` 约 1.30 倍。
  这些是 Windows / Intel 临时目录、有限负载的观测，不是跨设备 SLA 或百万级性能证明。
- **没有验证**：实际断电 / OS 内核崩溃 / 设备缓存、真实 ENOSPC、内核或硬件返回的同步失败、写入中途权限变化、
  Linux / macOS 分支、C 内存安全工具、每个历史二进制的完整升级矩阵和大规模长期负载。没有 LLVM 行 / 分支覆盖率数字。
  可复核证据与剩余缺口见[benchmarks 说明](../benchmarks/README.md)和[测试缺口审计](../benchmarks/TEST_AUDIT.md)。
