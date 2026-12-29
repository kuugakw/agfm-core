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

> **未发布主线**：本地源码当前为 **0.11.0 开发中**（schema 7、协议 v10，尚无 tag / crates.io / GitHub Release）。
> 已实现主张级时间语义、取代链、`as_of` 查询、显式确定性维护、记忆质量基准与带统一残留报告的定向知识硬擦除，并接入协议 v10 与 CLI。见
> [0.11.0 开发说明](release-notes-agfm-core-v0.11.0.md)。下面的已发布版本信息保持 0.10.0 基线，不代表 0.11.0 已发布。

截至 2026-12-29，已发布到 crates.io 并创建 GitHub Release 的版本是 **0.1.0、0.2.1、0.3.0–0.10.0**；最新发布是 **0.10.0**（磁盘 schema 6、协议 v9）。**0.2.0 未单独发布**，其能力随 0.2.1 首次进入发布包。

- **最新发布：[0.10.0 — 派生记忆的证据审计与显式隔离](release-notes-agfm-core-v0.10.0.md)**。
  [0.10.0 crates.io](https://crates.io/crates/agfm-core/0.10.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.10.0)。
  本版新增只读 `audit_derived_memory` 与显式可重试的 `quarantine_invalid_derived_memory`（CLI `derived audit|quarantine`、协议 v9），
  沿既有 Episode 证据链识别撤回 / 更正 / 缺失来源，只软归档 Active 受影响知识，保留正文 / 证据 / verified。无存储字段或 schema 变化。
- 上一发布：[0.9.0 — 预算受限的跨层证据回忆](release-notes-agfm-core-v0.9.0.md)。
  [0.9.0 crates.io](https://crates.io/crates/agfm-core/0.9.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.9.0)。
  本版新增只读 `recall_evidence`（`MemoryHub` / `MemorySession`、`agfm evidence`、协议 v8）：知识整条、固定窗口 passage、Active Episode
  与图关联统一候选，五信号评分、稳定引用 / 理由 / 图路径，确定性贪心装入硬 token 预算。不写盘、不调用模型，磁盘 schema 仍 6。
- 上一发布：[0.8.2 — 协议 v7 与受限作用域错误边界](release-notes-agfm-core-v0.8.2.md)。
  [0.8.2 crates.io](https://crates.io/crates/agfm-core/0.8.2) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.8.2)。
  该版把 0.8.1 的确认权语义收紧提升为 **协议 v7**，并脱敏隐藏命名空间 / 向量维度错误；另修复 poisoned 早退、批事务备份触碰二次高水位与
  staging 补偿失败未隔离。无新增命令、字段、层或存储格式。
- 上一发布：[0.8.1 — 确认权、会话门禁与配额原子性修正](release-notes-agfm-core-v0.8.1.md)。
  [0.8.1 crates.io](https://crates.io/crates/agfm-core/0.8.1) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.8.1)。
  该版已包含确认字段权限、旧会话持续检查、会话 / 自动快照 / 归档门禁与 Episode 更正配额预检，但线协议仍为 v6；
  0.8.2 纠偏其协议版本并补齐错误边界。
- 更早发布：[0.8.0 — 资源有界、事务一致与检索增强](release-notes-agfm-core-v0.8.0.md)。
  [0.8.0 crates.io](https://crates.io/crates/agfm-core/0.8.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.8.0)。
  该版收口写侧配额、批量写 / 删事务、固定窗口 passage 与持久索引、检索优化和协议 v6；**不含 0.8.1 的安全与门禁修正**。
- 历史发布：[0.3.0 — 生命周期与回收](release-notes-agfm-core-v0.3.0.md)、[0.4.0 — 通用事件记忆](release-notes-agfm-core-v0.4.0.md)、[0.5.0 — 概念关系图](release-notes-agfm-core-v0.5.0.md)、[0.6.0 — 全量记忆检查点与时间线分支](release-notes-agfm-core-v0.6.0.md)、[0.7.0 — 版本化宿主命令协议](release-notes-agfm-core-v0.7.0.md)。
  [0.7.0 crates.io](https://crates.io/crates/agfm-core/0.7.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.7.0)。
- 0.10.0 源码随附 `agfm-core-protocol` **0.10.0**（`publish = false`，不单独上 crates.io）与 C ABI 预览 `agfm-core-ffi` 0.1.0（同样不单独发布）。
  协议从 v1 的 18 个命令到 v8 的 23 个，v9 新增两个派生证据管理命令共 25 个；**v1–v8 请求被拒绝**。
  C ABI 仍是源码随附的预览，但 `agfm_protocol_version()` 随 0.10.0 返回 9。
- 0.1.0 是最早的正式发布；0.2.1（schema 2）是历史发布，包含未单独发布的 0.2.0 保护域里程碑。0.6.0 起已声明 schema 6；0.2.x–0.5.x 二进制不能读写 schema 6 workspace。
  0.7.0–0.9.0 的 schema 6 workspace 可由 0.10.0 直接打开，无需迁移；升级前仍建议备份。
  `main` 当前等于 0.10.0 发布内容。

## 文档地图

| 文档 | 内容 | 主要读者 | 版本范围 |
|---|---|---|---|
| [根 README](../README.md) | 定位、当前状态、安装、最小示例、文档入口 | 所有人 | 0.10.0 已发布 |
| [使用手册](USAGE.md) | 13 层能力的行为、字段与 Rust API + 预算证据回忆、派生证据审计、资源 / 协议 / 错误边界 | 使用者 / 集成者 | 第 1–14 节 0.2.1–0.8.2；第 15 节 0.9.0；第 16 节 0.10.0 |
| [CLI 参考](CLI.md) | `agfm` 安装、全局约定、命令、参数与退出码 | CLI 使用者 | 0.3.0–0.10.0 已发布 |
| [协议参考](PROTOCOL.md) | 独立 `agfm-core-protocol`：25 个命令、JSON envelope、稳定错误码、版本约定与令牌作用域句柄 | 宿主 / 语言桥接入者 | 0.10.0 随版提供 v9（crate 0.10.0，publish=false） |
| [运行与数据](OPERATIONS.md) | 配置、目录布局、持久化保证、体检、兼容、测试、限制 | 部署者 / 维护者 | 0.3.0–0.10.0 已发布 |
| [设计说明](DESIGN.md) | 架构、关键设计决策、不变量、测试策略与开放问题 | 维护者 | 0.10.0 发布状态（版本处已标注） |
| [OS 方向](OS_DIRECTION.md) | 插件线 / 游戏线的反哺依据、版本排序与路线图 | 维护者 | 0.3.0–0.10.0 已发布 |
| [共同底座](SHARED_CORE.md) | 与 `ai-game-for-memory` 的共享模块、0.2.1 回灌清单与同步约定 | 维护者 | 0.2.1 对账基线 |
| [CHANGELOG](../CHANGELOG.md) | 按版本倒序的完整变更记录 | 所有人 | 已发布至 0.10.0 |
| [0.8.0 开发过程记录](development-history-agfm-core-v0.8.0.md) | 发布前增量工程记录原文（状态与测试数是当时快照） | 维护者 | 历史归档，不代表最终状态 |
| `release-notes-*.md` | 每个发布版本的面向用户说明 | 升级用户 | 见下 |

## 发布说明

**`agfm-core`**

- [0.10.0 — 派生记忆的证据审计与显式隔离](release-notes-agfm-core-v0.10.0.md)（最新发布）
- [0.9.0 — 预算受限的跨层证据回忆](release-notes-agfm-core-v0.9.0.md)
- [0.8.2 — 协议 v7 与受限作用域错误边界](release-notes-agfm-core-v0.8.2.md)
- [0.8.1 — 确认权、会话门禁与配额原子性修正](release-notes-agfm-core-v0.8.1.md)
- [0.8.0 — 资源有界、事务一致与检索增强](release-notes-agfm-core-v0.8.0.md)
- [0.7.0 — 版本化宿主命令协议](release-notes-agfm-core-v0.7.0.md)
- [0.6.0 — 全量记忆检查点与时间线分支](release-notes-agfm-core-v0.6.0.md)
- [0.5.0 — 概念关系图](release-notes-agfm-core-v0.5.0.md)
- [0.4.0 — 通用事件记忆](release-notes-agfm-core-v0.4.0.md)
- [0.3.0 — 生命周期与回收](release-notes-agfm-core-v0.3.0.md)
- [0.2.1 — 共同底座对齐](release-notes-agfm-core-v0.2.1.md)
- [0.2.0 — 保护域（开发里程碑，未单独发布，能力随 0.2.1）](release-notes-agfm-core-v0.2.0.md)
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
- **历史不重写**：已发布的发布说明与旧 `CHANGELOG` 条目保留当时记录，只追加勘误；数字与验证结果是当时快照，不改写成今天的口径。
  若旧条目把开发里程碑误标为可下载发布，须追加状态勘误并明确实际发布版本；开发期原始快照可另行归档，不能当作当前契约。
- **协议版本独立**：线格式 / 语义变化同步提升 `PROTOCOL_VERSION`、更新 `docs/PROTOCOL.md` 与协议测试；
  协议 crate 的包版本不是核心 `agfm-core` 的版本，也不是磁盘 schema 版本。
- **新增 / 调整能力时**：按上面的单一事实来源更新对应文档；若影响入口概览，再同步根 README 与文档地图。
