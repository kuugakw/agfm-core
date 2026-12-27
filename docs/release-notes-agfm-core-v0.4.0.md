# AGFM Core 0.4.0 — 通用事件记忆

发布日期：2026-12-27。上一发布：0.3.0。本版磁盘 schema 为 **4**。

0.4 新增与领域无关的 Episode 事件层：记录何时、谁参与、发生了什么、因何而起，支持撤回 / 更正的审计历史，
并把巩固到知识保持为显式、无 LLM 的宿主动作。

## 本版重点

- `Episode` / `EpisodeStore`：逻辑时钟 `occurred_at`、命名空间、参与者及角色（Actor / Patient / Target /
  Beneficiary / Witness）、直接 `caused_by`、地点、重要度、标签、来源和详情；只追加，不覆盖已有事件。
- 撤回 `retract_episode` 与更正 `correct_episode`：保留旧原文，记录原因 / 时间 / 双向更正指针与 revision；
  相同参数重试幂等，链式更正保留完整历史。
- `EpisodeSearchOptions`：BM25 检索或空查询按发生时间浏览；按命名空间、参与者、角色、地点、kind、时间、
  重要度过滤；默认只返回 Active，`include_withdrawn` 纳入历史；受限会话另外返回 hidden 计数。
- 显式巩固：`consolidate_episodes(policy)` 与 `remember_from_episode` 把 Active Episode 摘要原样写入知识，
  沿用冲突 / 确认 / 证据规则；证据 `kind=episode` 提供幂等，不自动确认、不改写旧知识、不自动生成事实。
- 访问控制扩展到 Episode；CLI 增加 `episode record/get/list/search/retract/correct/remove/consolidate`；
  `doctor` 增加 episodes 层；`clear_all` / `HubStats` 同步覆盖事件。

## 兼容性与迁移

- 磁盘 schema 3 → 4；新增 `episodes/` 目录，打开旧 workspace 自动升级 meta；0.3.x 及更早二进制会拒绝 v4。
- 新增公开字段可能影响下游 struct literal 构造；builder 用法保持。

## 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过。
- `cargo test`：**180** 项（47 单元 + 132 集成 + 1 文档）；本版新增 13 项事件与 CLI 测试。

许可：MIT。完整行为与边界见文档中的 Episode / 使用手册章节。
