# AGFM Core 0.5.0 — 概念关系图

发布日期：2026-12-27。上一发布：0.4.0。本版磁盘 schema 为 **5**。

0.5 新增宿主显式维护的概念关系图：概念、带类型 / 权重的关系、知识对概念的引用，以及带路径解释的有界多跳联想。

## 本版重点

- `GraphStore` 与 CLI 的 `graph concept / relation / associate` 命令：概念和关系按命名空间隔离，
  原子写入 `graph/graph.json`；结构、ID、端点或权重非法时 fail-closed，`doctor` 只读检查同一套规则。
- 关系为有向边，权重 `(0,1]`，`kind` 由宿主定义；同一 `(from, kind, to)` 重提更新权重 / 备注；删除概念级联
  其关系；关系 ID 由命名空间 / 端点 / kind 规范化派生。
- `AssociationOptions` / `associate`：词面种子 + 显式种子，双向遍历、最多 8 跳、`hop_decay`、`min_score`、
  关系 kind 过滤；返回分数、跳数、路径与命中的知识。最终知识只引用同命名空间且已到达的概念。
- `KnowledgeDoc.concepts` 与 remember / update 的 concept builder；CLI 支持 `--concept` / `--clear-concepts`。
- 访问控制扩展到概念图；受限联想只在可读命名空间播种、遍历和返回知识，不提供隐藏命中数量。

## 兼容性与迁移

- 磁盘 schema 4 → 5；新增 `graph/` 目录和知识 `concepts` 缺省空字段；旧 workspace 打开自动升级 meta，
  0.4.x 及更早二进制会拒绝 v5。
- `RememberRequest` / `KnowledgeUpdate` 新增 concepts 字段；旧 struct literal 需补字段。

## 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过。
- `cargo test`：**189** 项（47 单元 + 141 集成 + 1 文档）；本版新增 9 项图与 CLI 测试。

许可：MIT。完整行为与边界见概念图 / 使用手册章节。
