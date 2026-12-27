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

截至 2026-12-27，**0.3.0–0.7.0 已发布到 crates.io 并创建 GitHub Release**；最新发布是 **0.7.0**（磁盘 schema 6）。

- 已发布：[0.3.0 — 生命周期与回收](release-notes-agfm-core-v0.3.0.md)、[0.4.0 — 通用事件记忆](release-notes-agfm-core-v0.4.0.md)、[0.5.0 — 概念关系图](release-notes-agfm-core-v0.5.0.md)、[0.6.0 — 全量记忆检查点与时间线分支](release-notes-agfm-core-v0.6.0.md)、[0.7.0 — 版本化宿主命令协议](release-notes-agfm-core-v0.7.0.md)。
  [0.7.0 crates.io](https://crates.io/crates/agfm-core/0.7.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.7.0)。
- **`main` 预览：0.8**，包括写侧配额、批量写 / 删事务、poisoned 加固以及后续检索 / 协议 / C ABI 增强；尚未发布，未改变磁盘 schema（仍为 6）。
  当前 `main` 的协议 crate 为 `agfm-core-protocol` 0.8.0（`publish = false`）、`protocol_version = 6`；其中 0.7.0 发布的协议 v1 为 18 个命令，v2–v6 是 0.8 预览。
- 0.2.1（schema 2）是历史发布。0.2.x–0.6.x 二进制不能读写 schema 6 workspace；升级前请备份。
  最新发布包不包含 `main` 上的 0.8 预览。`main` 的核心 Cargo 清单仍用开发占位版本 0.2.1。

## 文档地图

| 文档 | 内容 | 主要读者 | 版本范围 |
|---|---|---|---|
| [根 README](../README.md) | 定位、当前状态、安装、最小示例、文档入口 | 所有人 | 已发布版本 + 当前预览 |
| [使用手册](USAGE.md) | 13 层能力的行为、字段与 Rust API + 0.8 资源边界 | 使用者 / 集成者 | 第 1–9 节 0.2.1；第 10–13 节 0.3.0–0.7.0；第 14 节 0.8 预览 |
| [CLI 参考](CLI.md) | `agfm` 安装、全局约定、命令、参数与退出码 | CLI 使用者 | 0.3.0–0.7.0 已发布命令 + 当前预览 |
| [协议参考](PROTOCOL.md) | 独立 `agfm-core-protocol`：22 个命令、JSON envelope、稳定错误码、版本约定与令牌作用域句柄 | 宿主 / 语言桥接入者 | 0.7.0 发布 v1；当前 v6 预览（crate 0.8.0） |
| [运行与数据](OPERATIONS.md) | 配置、目录布局、持久化保证、体检、兼容、测试、限制 | 部署者 / 维护者 | 0.3.0–0.7.0 已发布 + 当前预览 |
| [设计说明](DESIGN.md) | 架构、关键设计决策、不变量、测试策略与开放问题 | 维护者 | `main`（版本处已标注） |
| [OS 方向](OS_DIRECTION.md) | 插件线 / 游戏线的反哺依据、版本排序与路线图 | 维护者 | 0.3.0–0.7.0 已发布；0.8 为 `main` 预览 |
| [共同底座](SHARED_CORE.md) | 与 `ai-game-for-memory` 的共享模块、0.2.1 回灌清单与同步约定 | 维护者 | 0.2.1 对账基线 |
| [CHANGELOG](../CHANGELOG.md) | 按版本倒序的完整变更记录 | 所有人 | 已发布历史；`main` 的 0.8 条目标为未发布 |
| `release-notes-*.md` | 每个发布版本的面向用户说明 | 升级用户 | 见下 |

## 发布说明

**`agfm-core`**

- [0.7.0 — 版本化宿主命令协议](release-notes-agfm-core-v0.7.0.md)（最新发布）
- [0.6.0 — 全量记忆检查点与时间线分支](release-notes-agfm-core-v0.6.0.md)
- [0.5.0 — 概念关系图](release-notes-agfm-core-v0.5.0.md)
- [0.4.0 — 通用事件记忆](release-notes-agfm-core-v0.4.0.md)
- [0.3.0 — 生命周期与回收](release-notes-agfm-core-v0.3.0.md)
- [0.2.1 — 共同底座对齐](release-notes-agfm-core-v0.2.1.md)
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
