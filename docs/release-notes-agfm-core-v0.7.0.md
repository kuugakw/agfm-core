# AGFM Core 0.7.0 — 版本化宿主命令协议

发布日期：2026-12-27。上一发布：0.6.0。本版核心磁盘 schema 仍为 **6**。

0.7 在核心包之外新增独立、opt-in 的 `agfm-core-protocol` 0.1.0：把“写入 → 检索 → 检查点”的闭环封成版本化
命令协议，供非核心源码直接调用的宿主使用。该协议 crate 在本仓库内 `publish = false`，不随核心包发布到
crates.io；本版发布物的核心 crate 仍为 `agfm-core` 0.7.0，且排除 `protocol/`。

## 本版重点

- `agfm_core_protocol::PROTOCOL_VERSION = 1`。类型化 `EngineCommand` / `EngineReply`、各 `*Params`，以及 JSON
  envelope `{ protocol_version, ok, result?, error? }` 与稳定 snake_case `ErrorCode`；`message` 不保证稳定。
- `EngineMemory` 安全 Rust 句柄：`open` / `open_with_config` 独占一个 `MemoryHub`，`execute` 走类型化命令，
  `execute_json` 是线入口，提供规范编码与严格信封解析。方法需要 `&mut self`，没有线程安全 / 异步 / C ABI 承诺。
- v1 的 18 个命令覆盖状态、暂存、归档、知识写入 / 检索 / 确认、命名空间、Episode 记录 / 检索、上下文、
  以及检查点创建 / 列表 / 恢复 / 分支 / 删除。冲突闸门、权限、生命周期与检查点规则仍由核心执行。
- JSON 请求必须带整数 `protocol_version` 与 snake_case `op`；未知 op、坏 JSON、错误参数、版本不符各有稳定错误码，
  成功与失败字段互斥；虚假的 `ok:true`、版本不匹配或未知错误码会被 `parse_envelope` 拒绝。
- 协议 crate 单向依赖核心，不改变核心存储格式，不复制业务规则；`EngineMemory` 是宿主全权入口，不是能力令牌
  沙箱，也不是独立进程边界。

## 兼容性与迁移

- 核心 `agfm-core` 0.7.0，磁盘 schema 6；旧 workspace 可直接打开。协议包独立版本 0.1.0、`publish = false`。
- 根 manifest 成为 workspace，`default-members` 包含核心和协议；核心包 `exclude = ["protocol"]`。
- v1 只镜像闭环子集；概念图管理、生命周期、决策、行为、普通快照、Episode 更正 / 撤回 / 巩固、令牌与 doctor
  仍使用原生 Rust API 或 CLI。

## 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过。
- `cargo test --workspace --locked`：**206** 项（核心 202 项 + 协议 crate 4 项集成测试）。
  协议测试覆盖类型化与 JSON 入口、全链路、稳定错误码、无部分写入、严格信封解析、规范编码与锁归属。

许可：MIT。协议契约见 [协议参考](PROTOCOL.md)。
