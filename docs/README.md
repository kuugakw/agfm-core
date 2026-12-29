# AGFM Core 文档索引

> 不知道从哪读，先看下面的“当前版本”和“从这里开始”。安装与项目概览见[根 README](../README.md)。

## 当前版本

| 通道 | 版本与格式 | 先用哪份文档 |
|---|---|---|
| **最新发布** | **0.10.0** · 磁盘 schema 6 · 协议 v9（25 个命令）· 可从 crates.io 安装 | [0.10.0 发布说明](release-notes-agfm-core-v0.10.0.md) · [CHANGELOG](../CHANGELOG.md) |
| **本地预览（未发布）** | **0.11.0** · 磁盘 schema 7 · 协议 v10（28 个命令）· 只在源码中 | **[0.11.0 预览指南](release-notes-agfm-core-v0.11.0.md)** |

**0.11.0 尚未发布**：没有版本 tag、没有 crates.io 包、没有 GitHub Release。它的文档以“预览 / 未发布”标注；没有这种标注的稳定行为仍以 0.10.0 为基线。

## 从这里开始

| 你想做什么 | 先读这份 |
|---|---|
| 第一次了解、安装稳定版、跑最小示例 | [根 README](../README.md) |
| 试用未发布的 0.11.0：时间线、维护、质量基准、擦除 | **[0.11.0 预览指南](release-notes-agfm-core-v0.11.0.md)** |
| 查 `agfm` 命令、参数、JSON 输出与退出码 | [CLI 参考](CLI.md) |
| 从 Rust 嵌入：逐层行为、字段与 API | [使用手册](USAGE.md) |
| 非 Rust 宿主接入：JSON 信封、命令和错误码 | [协议参考](PROTOCOL.md) |
| 配置、目录、持久化保证、体检、升级和门禁 | [运行与数据](OPERATIONS.md) |
| 理解设计取舍和不变量 | [设计说明](DESIGN.md) · [OS 方向与路线图](OS_DIRECTION.md) |
| 查看全部版本变化 | [CHANGELOG](../CHANGELOG.md) · [发布历史](#发布历史) |

## 0.11.0 预览怎么读

一份指南集中讲清楚“为什么、怎么用、返回什么、不保证什么”：

1. [最短上手路径](release-notes-agfm-core-v0.11.0.md#最短上手路径)：临时 workspace、主张版本、时间点查询。
2. [主张级时间语义](release-notes-agfm-core-v0.11.0.md#1-主张级时间语义)：区间、永久遮蔽、单链规则和完整版本链。
3. [显式确定性维护](release-notes-agfm-core-v0.11.0.md#2-显式确定性维护)：固定步骤顺序、完整策略 JSON、失败和重试边界。
4. [可重复的记忆质量基准](release-notes-agfm-core-v0.11.0.md#3-可重复的记忆质量基准)：每个指标的含义、当前基线与不能得出的结论。
5. [定向硬擦除与残留报告](release-notes-agfm-core-v0.11.0.md#4-定向硬擦除与残留报告)：清除范围、`ErasureReport` 字段表、退出码 3 与不可逆警告。
6. [兼容与升级](release-notes-agfm-core-v0.11.0.md#兼容与升级)：schema 7 / 协议 v10 对旧二进制与旧 workspace 的影响。

查精确签名或所有参数时再用参考手册：[CLI](CLI.md) 的“0.11 未发布”小节、[协议](PROTOCOL.md) 的 v10 命令表、[使用手册第 17 节](USAGE.md#17-0110-未发布增量主张时间维护质量与擦除)。

## 文档地图

| 文档 | 内容 | 版本范围 |
|---|---|---|
| [根 README](../README.md) | 项目定位、版本状态、快速开始、文档导航 | 稳定 0.10.0 + 0.11.0 预览入口 |
| [0.11.0 预览指南](release-notes-agfm-core-v0.11.0.md) | 新能力的任务导向说明、示例、字段、限制和升级注意事项 | **仅本地 0.11.0，未发布** |
| [使用手册](USAGE.md) | 各层行为、字段、Rust API 与边界 | 第 1–16 节为 0.10.0 及以前已发布能力；第 17 节为 0.11.0 预览 |
| [CLI 参考](CLI.md) | 安装、全局约定、命令、参数、JSON 与退出码 | 0.10.0 已发布；0.11.0 新参数 / 命令单独标“未发布” |
| [协议参考](PROTOCOL.md) | `agfm-core-protocol`：信封、已发布 v9 与本地预览 v10（28 个命令）、错误与版本约定、作用域句柄 | 0.10.0 发布版 v9；本地未发布 v10 |
| [运行与数据](OPERATIONS.md) | 配置、目录布局、保证、体检、schema 升级、质量门禁与限制 | 0.10.0 基线 + 已标注的 0.11.0 schema 7 / 边界说明 |
| [设计说明](DESIGN.md) | 为什么这样设计、关键不变量、测试策略、开放问题 | 0.10.0 发布基线；0.11.0 详细取舍以预览指南为准 |
| [OS 方向](OS_DIRECTION.md) | 责任顺序、经验来源与后续路线 | 长期方向文档，不代替版本发布说明 |
| [共同底座](SHARED_CORE.md) | 与 `ai-game-for-memory` 的共享模块和同步约定 | 0.2.1 对账基线，历史参考 |
| [CHANGELOG](../CHANGELOG.md) | 按版本倒序的变更记录 | 已发布到 0.10.0；顶部为未发布 0.11.0 |

## 发布历史

**最新发布：[0.10.0 — 派生记忆的证据审计与显式隔离](release-notes-agfm-core-v0.10.0.md)**
[crates.io](https://crates.io/crates/agfm-core/0.10.0) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.10.0) · 磁盘 schema 6 · 协议 v9。

按时间倒序的已发布版本：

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
- [0.2.0 — 保护域](release-notes-agfm-core-v0.2.0.md)（开发里程碑，未单独发布，能力随 0.2.1）
- [0.1.0 — 通用内核初版](release-notes-agfm-core-v0.1.0.md)

发布包包括 0.1.0、0.2.1、0.3.0–0.10.0；**0.2.0 未单独发布**。更早的 [0.1.2](release-notes-v0.1.2.md) / [0.1.1](release-notes-v0.1.1.md) / [0.1.0](release-notes-v0.1.0.md) 是 `ai-game-for-memory` 的共同历史，不是 `agfm-core` crate 的版本。

## 维护约定

- **单一事实来源**：任务说明与新功能用法在预览指南 / 发布说明；逐层语义在 `USAGE.md`；CLI 参数在 `CLI.md`；协议字段在 `PROTOCOL.md`；
  配置、存储格式、迁移与门禁在 `OPERATIONS.md`；设计取舍在 `DESIGN.md`；历史在 `CHANGELOG.md`。根 README 只做概览和导航。
- **状态优先**：未发布能力必须标“本地预览 / 未发布”，不能写成已发布安装项。正式发布时才把预览说明改为发布说明并同步版本状态。
- **历史不重写**：旧发布说明和旧 CHANGELOG 条目保留当时口径；数字和测试结果是当时快照。发现误标须追加勘误。
- **版本独立**：Cargo 包版本、磁盘 schema、协议版本是三件不同的事；变更时分别检查文档和测试。
