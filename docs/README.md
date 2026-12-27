# AGFM Core 文档

> 文档总索引。项目定位、安装与最小示例见仓库根 [README](../README.md)。

## 先看什么

| 你想做什么 | 从这里开始 |
|---|---|
| 第一次了解 / 安装 / 跑一个例子 | [根 README](../README.md) → [使用手册](USAGE.md) 第 1–9 节 |
| 查某个层的行为、字段或 Rust API | [使用手册](USAGE.md) |
| 查 `agfm` 命令与参数 | [CLI 参考](CLI.md) |
| 非 Rust 宿主 / 跨语言接入：版本化 JSON 命令 | [协议参考](PROTOCOL.md) |
| 配置、数据目录、持久化保证、升级与体检 | [运行与数据](OPERATIONS.md) |
| 理解为什么这样设计、有哪些不变量 | [设计说明](DESIGN.md) |
| 看为什么做这些版本、接下来做什么 | [OS 方向与路线图](OS_DIRECTION.md) |
| 参与维护两条 Rust 线的共同模块 | [共同底座](SHARED_CORE.md) |
| 看每个版本改了什么 | [CHANGELOG](../CHANGELOG.md) · [发布说明](#发布说明) |

## 版本状态

仓库的 `main` 文档同时描述**已发布版本**与**开发中的预览**，文中会明确标注：

- **最新发布：0.2.1**（2026-12-27）。对应 [crates.io](https://crates.io/crates/agfm-core/0.2.1)、
  GitHub Release [`agfm-core-v0.2.1`](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.2.1)
  与提交 `d2b3ee0`，磁盘 schema 为 **2**。使用手册第 1–9 节适用。
- **`main` 预览：0.3 生命周期 / 0.4 Episode / 0.5 概念关系图 / 0.6 全量记忆检查点与时间线分支**，磁盘 schema 为 **6**。
  这些内容已写进 `main` 与 [使用手册](USAGE.md) 第 10–14 节，但**未随 0.2.1 发布**，核心 Cargo 版本仍保持 0.2.1。
  0.2.x 二进制不能读写 schema 6 workspace；升级前请备份。
- **0.7 引入、当前 v6 的独立宿主协议 crate `agfm-core-protocol` 0.8.0**（`publish = false`），线协议 `protocol_version = 6`；
  它不是核心 crate 的依赖，也不改变磁盘 schema。v2 在 v1 的 18 个命令上加 `write_batch` 与 `quota_exceeded`；
  v3 再加 `get_quota` / `set_quota_policy`（21 个），v4 加 `get_workspace_usage`（共 22 个命令），
  v5 为 `write_batch` 增加删除知识 / Episode 的操作，v6 为 `write_batch` 增加概念图操作；Rust 侧新增 `ScopedEngineMemory` 令牌作用域句柄
  （开放权限内的知识、Episode 与概念图单条命令及 `write_batch`，批次逐项预检）；见 [协议参考](PROTOCOL.md)。
- **可选 C ABI 预览 `agfm-core-ffi`**：`protocol/ffi` 中的独立 `publish = false` crate，在上述协议 JSON
  信封外提供全权 / 令牌作用域句柄的打开、JSON 执行与内存释放函数及 C 头文件；不是新协议 / 安全沙箱，见
  [FFI 说明](../protocol/ffi/README.md)。
- **0.8 预览：写侧配额、批量写 / 删事务与 poisoned 加固**：显式 `QuotaPolicy`（知识 / Episode 每命名空间计数、
  单条与合计持久化 JSON 字节、批量操作数）、运行中 `quota_policy()` / `quota_usage()` / `set_quota_policy()`
  （默认仅当前句柄；`Config::with_quota_policy_persistence(true)` 可持久化到 `quota_policy.json`）、
  `workspace_usage()` 全 workspace 常规文件实际占用观测（不是配额）、`write_batch` 的
  `.agfm-batch-tx` 原子事务（知识 / Episode 写入与删除）、poisoned 后 `close` 也拒绝。
  不改变磁盘 schema（仍为 6）。见 [使用手册第 14 节](USAGE.md)。

因此：从 crates.io 或 `agfm-core-v0.2.1` 标签安装时，不会得到标有“预览 / 未发布”的功能。
发布快照的说明见 [0.2.1 发布说明](release-notes-agfm-core-v0.2.1.md)。

## 文档地图

| 文档 | 内容 | 主要读者 | 版本范围 |
|---|---|---|---|
| [根 README](../README.md) | 定位、当前状态、安装、最小示例、文档入口 | 所有人 | 已发布 + 预览概览 |
| [使用手册](USAGE.md) | 13 层能力的行为、字段与 Rust API + 0.8 资源边界 | 使用者 / 集成者 | 第 1–9 节 0.2.1；第 10–14 节预览 |
| [CLI 参考](CLI.md) | `agfm` 安装、全局约定、命令、参数与退出码 | CLI 使用者 | 0.2.1 + 预览命令 |
| [协议参考](PROTOCOL.md) | 独立 `agfm-core-protocol`：22 个命令、JSON envelope、稳定错误码、版本约定与令牌作用域句柄 | 宿主 / 语言桥接入者 | v6 预览（`protocol_version=6`；crate 0.8.0） |
| [运行与数据](OPERATIONS.md) | 配置、目录布局、持久化保证、体检、兼容、测试、限制 | 部署者 / 维护者 | 0.2.1 + 预览差异 |
| [设计说明](DESIGN.md) | 架构、关键设计决策、不变量、测试策略与开放问题 | 维护者 | `main`（版本处已标注） |
| [OS 方向](OS_DIRECTION.md) | 插件线 / 游戏线的反哺依据、版本排序与路线图 | 维护者 | 0.2.0–0.8 落地状态（0.3–0.8 未发布） |
| [共同底座](SHARED_CORE.md) | 与 `ai-game-for-memory` 的共享模块、0.2.1 回灌清单与同步约定 | 维护者 | 0.2.1 对账基线 |
| [CHANGELOG](../CHANGELOG.md) | 按版本倒序的完整变更记录 | 所有人 | 全部历史与未发布 |
| `release-notes-*.md` | 每个发布版本的面向用户说明 | 升级用户 | 见下 |

## 发布说明

**`agfm-core`**

- [0.2.1 — 共同底座对齐](release-notes-agfm-core-v0.2.1.md)（最新发布）
- [0.2.0 — 保护域](release-notes-agfm-core-v0.2.0.md)
- [0.1.0 — 通用内核初版](release-notes-agfm-core-v0.1.0.md)

**前身 `ai-game-for-memory`（历史记录）**

- [0.1.2](release-notes-v0.1.2.md)
- [0.1.1](release-notes-v0.1.1.md)
- [0.1.0](release-notes-v0.1.0.md)

后三份是 `agfm-core` 包名启用之前的共同历史，不是当前 crate 的版本；
`ai-game-for-memory` 原有仓库与包继续独立开发。

## 维护约定

- **单一事实来源**：功能行为与 Rust API 记在 `USAGE.md`；CLI 参数记在 `CLI.md`；配置、数据格式、迁移与质量门禁记在
  `OPERATIONS.md`；设计取舍与不变量记在 `DESIGN.md`；反哺依据与版本排序记在 `OS_DIRECTION.md`；
  共享模块同步记在 `SHARED_CORE.md`；历史记在 `CHANGELOG.md` 与发布说明。根 `README.md` 只做概览和导航，
  不复述细节。
- **状态优先**：新增尚未发布的能力要在对应章节写 `main 预览 / 未发布`，并在 `CHANGELOG.md` 的未发布段落登记；
  正式发布时统一改为版本号，并补 `docs/release-notes-agfm-core-v<version>.md`。不要把预览内容写成已发布能力。
- **历史不重写**：已发布的发布说明与旧 `CHANGELOG` 条目只追加勘误，不改写当时的数字与状态。
- **协议版本独立**：线格式 / 语义变化同步提升 `PROTOCOL_VERSION`、更新 `docs/PROTOCOL.md` 与协议测试；
  协议 crate 的包版本不是核心 `agfm-core` 的版本，也不是磁盘 schema 版本。
- **新增 / 调整能力时**：按上面的单一事实来源更新对应文档；若影响入口概览，再同步根 README 与文档地图。
