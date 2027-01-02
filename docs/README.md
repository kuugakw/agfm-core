# AGFM Core 文档索引

> 不知道从哪读，先看下面的“当前版本”和“从这里开始”。安装与项目概览见[根 README](../README.md)。

## 当前版本

| 通道 | 版本与格式 | 先用哪份文档 |
|---|---|---|
| **最新发布** | **0.11.3** · 磁盘 schema 7 · 协议 v10（28 个命令）· 可从 crates.io 安装 | **[0.11.3 发布说明](release-notes-agfm-core-v0.11.3.md)** · [CHANGELOG](../CHANGELOG.md) |
| 上一版 | **0.11.2** · 磁盘 schema 7 · 协议 v10（28 个命令） | [0.11.2 发布说明](release-notes-agfm-core-v0.11.2.md)（连同发布后勘误） |

**0.11.3 已于 2027-01-02 发布**。schema 7、协议 v10 和 28 个命令不变；本版修复 0.11.2 的受限渲染越权、
擦除报告与快照身份、审计有界读取、失效会话错误语义和 Basalt guard 缺失失败开放。没有新增记忆功能或持久化格式。
升级前请先读[安装与升级](release-notes-agfm-core-v0.11.3.md#安装与升级)：host guard 现在需要显式初始化并失败关闭。

## 从这里开始

| 你想做什么 | 先读这份 |
|---|---|
| 第一次了解、安装稳定版、跑最小示例 | [根 README](../README.md) |
| 升级到 0.11.3：安全、擦除、审计、guard 初始化与兼容 | **[0.11.3 发布说明](release-notes-agfm-core-v0.11.3.md)** |
| 回看 0.11.2：检索预算、宿主协作、有界扫描与发布后勘误 | [0.11.2 发布说明](release-notes-agfm-core-v0.11.2.md) |
| 查 `agfm` 命令、参数、JSON 输出与退出码 | [CLI 参考](CLI.md) |
| 从 Rust 嵌入：逐层行为、字段与 API | [使用手册](USAGE.md) |
| 查准确的公开类型、方法签名、默认值与返回结构 | [Rust API 文档（docs.rs）](https://docs.rs/agfm-core) |
| 非 Rust 宿主接入：JSON 信封、命令和错误码 | [协议参考](PROTOCOL.md) |
| 配置、目录、持久化保证、体检、升级和门禁 | [运行与数据](OPERATIONS.md) |
| 理解架构、取舍和不变量 | [设计说明](DESIGN.md) · [贡献指南](../CONTRIBUTING.md) |
| 跑示例或新增示例 | [示例说明](../examples/README.md) |
| 查看全部版本变化 | [CHANGELOG](../CHANGELOG.md) · [发布历史](#发布历史) |

## 0.11.3 发布说明怎么读

1. [安装与升级](release-notes-agfm-core-v0.11.3.md#安装与升级)：schema／协议兼容、`try_list*` 与 host guard 初始化迁移。
2. [安全与隔离](release-notes-agfm-core-v0.11.3.md#1-安全与隔离)：受限渲染作用域、审计尾读和失效会话拒绝。
3. [擦除、快照与恢复](release-notes-agfm-core-v0.11.3.md#2-擦除快照与恢复)：名称残留、上下文条目计数、快照身份和 doctor。
4. [宿主引擎擦除协作](release-notes-agfm-core-v0.11.3.md#3-宿主引擎擦除协作)：`--init-guard`、pending、`completed` 标记与失败关闭。
5. [发布门禁与验证](release-notes-agfm-core-v0.11.3.md#4-发布门禁与验证)：本次实际测试和没有改变的边界。

## 0.11.2 历史发布说明怎么读

1. [安装与升级边界](release-notes-agfm-core-v0.11.2.md#安装与升级边界)：schema / 协议不变、默认估算变化和 API 兼容。
2. [token 预算校准与宿主计数](release-notes-agfm-core-v0.11.2.md#1-token-预算校准与宿主计数)：保守估算、单查询／融合回调及调用次数边界。
3. [查询融合、可读图证据与原始历史回找](release-notes-agfm-core-v0.11.2.md#2-查询融合可读图证据与原始历史回找)：宿主生成查询、模型可读渲染、
   只读 BM25、行号引用与扫描预算。
4. [宿主擦除协作与有界扫描](release-notes-agfm-core-v0.11.2.md#3-宿主擦除协作与有界扫描)：Basalt 专项 guard／resume、流式标识探测与 doctor 单行上限。
5. [验证结果与未证明边界](release-notes-agfm-core-v0.11.2.md#验证结果与未证明边界)：自动门禁、真实模型观测与没有验证的硬件／通用引擎边界。

## 0.11.1 历史发布说明怎么读

1. [安装与升级边界](release-notes-agfm-core-v0.11.1.md#安装与升级边界)：schema 与协议不变、`Config` 字段及升级注意。
2. [每小时流水默认逐条持久化](release-notes-agfm-core-v0.11.1.md#1-每小时流水默认逐条持久化)、
   [证据信任下限](release-notes-agfm-core-v0.11.1.md#2-证据回忆的可选信任下限)与[单次 CLI 窗口覆盖](release-notes-agfm-core-v0.11.1.md#3-单次-cli-的有界上下文覆盖)。

## 0.11.0 历史发布说明怎么读

一份指南集中讲清楚“为什么、怎么用、返回什么、不保证什么”：

1. [最短上手路径](release-notes-agfm-core-v0.11.0.md#最短上手路径)：临时 workspace、主张版本、时间点查询。
2. [主张级时间语义](release-notes-agfm-core-v0.11.0.md#1-主张级时间语义)：区间、永久遮蔽、单链规则和完整版本链。
3. [显式确定性维护](release-notes-agfm-core-v0.11.0.md#2-显式确定性维护)：固定步骤顺序、完整策略 JSON、失败和重试边界。
4. [可重复的记忆质量基准](release-notes-agfm-core-v0.11.0.md#3-可重复的记忆质量基准)：每个指标的含义、当前基线与不能得出的结论。
5. [定向硬擦除与残留报告](release-notes-agfm-core-v0.11.0.md#4-定向硬擦除与残留报告)：清除范围、`ErasureReport` 字段表、退出码 3 与不可逆警告。
6. [兼容与升级](release-notes-agfm-core-v0.11.0.md#兼容与升级)：schema 7 / 协议 v10 对旧二进制与旧 workspace 的影响。

查精确签名或所有参数时再用参考手册：[CLI 的生命周期 / 维护 / 擦除](CLI.md#生命周期维护与擦除)、
[协议 v10 命令表](PROTOCOL.md#命令一览)、[使用手册的 0.11.0 新增能力](USAGE.md#15-0110-新增时间维护质量与擦除)。

## 文档地图

| 文档 | 内容 | 版本范围 |
|---|---|---|
| [根 README](../README.md) | 项目定位、版本状态、快速开始、文档导航 | 最新发布 0.11.3 |
| [0.11.3 发布说明](release-notes-agfm-core-v0.11.3.md) | 安全隔离、擦除报告／快照身份、审计与会话、guard 显式初始化及迁移 | 0.11.3 |
| [0.11.2 发布说明](release-notes-agfm-core-v0.11.2.md) | token 预算、查询融合、可读图证据、原始历史、宿主擦除与有界扫描；含发布后勘误 | 0.11.2 |
| [0.11.1 发布说明](release-notes-agfm-core-v0.11.1.md) | 持久化、证据信任下限、CLI 窗口、失败语义和真实验证范围 | 0.11.1 |
| [0.11.0 发布说明](release-notes-agfm-core-v0.11.0.md) | 主张时间、确定性维护、质量基准、定向擦除与旧兼容说明 | 0.11.0 |
| [使用手册](USAGE.md) | 按“选层 → 写入 → 检索 → 生命周期 / 事件 / 图 → 恢复与治理”组织各层概念、常用 API 与边界 | 0.11.3 当前契约，含 0.11.0–0.11.3 增量 |
| [CLI 参考](CLI.md) | 安装、全局约定、命令、参数、JSON 与退出码 | 0.11.3 当前契约 |
| [协议参考](PROTOCOL.md) | `agfm-core-protocol`：信封、当前 v10（28 个命令）、错误与版本约定、作用域句柄 | 0.11.3 发布版 v10；与上一版相同 |
| [运行与数据](OPERATIONS.md) | 配置、目录布局、保证、体检、schema 升级、质量门禁与限制 | 0.11.3 当前契约（schema 7） |
| [设计说明](DESIGN.md) | 架构、各层职责、信任与一致性、扩展约定 | 0.11.3 当前设计 |
| [贡献指南](../CONTRIBUTING.md) | 开发环境、失败路径与权限测试、协议 / schema 升级规则、文档写作约定 | 当前贡献流程 |
| [示例说明](../examples/README.md) | demo、固定质量基准、检索性能烟测分别回答什么问题 | 当前源码 |
| [CHANGELOG](../CHANGELOG.md) | 按版本倒序的变更记录 | 已发布到 0.11.3 |

## 发布历史

**最新发布：[0.11.3 — 安全与耐久性审计修复](release-notes-agfm-core-v0.11.3.md)**
[crates.io](https://crates.io/crates/agfm-core/0.11.3) · [GitHub Release](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.11.3) · 磁盘 schema 7 · 协议 v10。

按时间倒序的已发布版本：

- [0.11.2 — token 预算校准、宿主协作与有界扫描](release-notes-agfm-core-v0.11.2.md)（含发布后勘误）
- [0.11.1 — JSONL 逐条持久化、证据信任下限与失败语义](release-notes-agfm-core-v0.11.1.md)
- [0.11.0 — 主张时间、确定性维护与定向擦除](release-notes-agfm-core-v0.11.0.md)
- [0.10.0 — 派生记忆的证据审计与显式隔离](release-notes-agfm-core-v0.10.0.md)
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

发布包包括 0.1.0、0.2.1、0.3.0–0.11.3；**0.2.0 未单独发布**。更早的 [0.1.2](release-notes-v0.1.2.md) / [0.1.1](release-notes-v0.1.1.md) / [0.1.0](release-notes-v0.1.0.md) 是 `ai-game-for-memory` 的共同历史，不是 `agfm-core` crate 的版本。

## 维护约定

- **单一事实来源**：任务说明与新功能用法在发布说明；逐层语义在 `USAGE.md`；CLI 参数在 `CLI.md`；协议字段在 `PROTOCOL.md`；
  配置、存储格式、迁移与门禁在 `OPERATIONS.md`；设计取舍在 `DESIGN.md`；历史在 `CHANGELOG.md`。根 README 只做概览和导航。
- **不把过程稿当产品文档**：版本规划、内部对账和超长开发日志不留在公开导航；它们属于 Git 历史与当时的发布记录。文档地图只列当前仍需维护的文档。
- **状态优先**：未发布能力必须标“本地预览 / 未发布”，不能写成已发布安装项。正式发布时才把预览说明改为发布说明并同步版本状态。
- **历史不重写**：旧发布说明和旧 CHANGELOG 条目保留当时口径；数字和测试结果是当时快照。发现误标须追加勘误。
- **版本独立**：Cargo 包版本、磁盘 schema、协议版本是三件不同的事；变更时分别检查文档和测试。
