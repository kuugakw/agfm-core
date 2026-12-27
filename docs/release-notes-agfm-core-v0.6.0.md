# AGFM Core 0.6.0 — 全量记忆检查点与时间线分支

发布日期：2026-12-27。上一发布：0.5.0。本版磁盘 schema 为 **6**。

0.6 增加不可变的全量记忆检查点、命名时间线分支和可恢复的恢复事务；`access/` 保护域不进入检查点。

## 本版重点

- `MemoryCheckpointStore` / `MemoryHub`：创建检查点、列出 / 获取 / 删除检查点、列出分支、恢复检查点。
  检查点覆盖 staging、archival、普通快照、知识、Episode、概念图、行为 / 决策工作流与上下文；
  不包含 `checkpoints/` 自己、`access/`、`meta.json`、锁和事务目录。
- `checkpoints/<id>/manifest.json` 记录版本、元数据及每个文件的相对路径、大小和 SHA-256；复制拒绝对固定业务路径
  的符号链接逃逸。分支注册表保存活动分支、分支头、父链与序号。
- 恢复默认先保存 `before-restore-<名称>` 自动保护检查点，可 `.save_current(false)` 关闭；`branch` 可从目标状态
  创建新分支，旧分支保留。仍被分支头或父链引用的检查点拒绝删除。
- `.agfm-restore-tx` 恢复事务先校验副本，再备份旧业务文件 / 安装新状态 / 重建 Store，最后提交；普通失败回滚
  文件、注册表和旧内存，回滚也失败时 Hub 进入 poisoned，变更 API 拒绝直到重开。
- CLI `checkpoint create|list|restore|branches|delete`（`restore --branch / --no-save`）；它是宿主命令，不接受令牌。
  `doctor`、`HubStats`、`CleanupReport` 与 `clear_all` 同步覆盖检查点 / 恢复事务。

## 兼容性与迁移

- 磁盘 schema 5 → 6；新增 `checkpoints/`，业务文件形状不变；旧 workspace 自动升级 meta，旧版本二进制拒绝 v6。
- `HubStats` / `CleanupReport` 新增公开字段，可能影响 struct literal；既有方法用法保持。

## 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过。
- `cargo test --locked`：**202** 项（51 单元 + 150 集成 + 1 文档）；本版新增 13 项检查点、CLI、事务与毒化测试。

许可：MIT。完整行为与边界见检查点 / 使用手册章节。
