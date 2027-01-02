# 参与 AGFM Core 开发

> 面向修改源码、文档或发布流程的贡献者。使用说明见[使用手册](docs/USAGE.md)，整体设计见[设计说明](docs/DESIGN.md)。

## 先看什么

- **我要使用它**：从[根 README](README.md)开始，不需要读本文件。
- **我要改核心行为**：先读[设计说明](docs/DESIGN.md)的分层、一致性、扩展约定，再读相关公开类型和测试。
- **我要改命令或协议**：分别看 [CLI 参考](docs/CLI.md)与[协议参考](docs/PROTOCOL.md)；协议 crate 是独立的 `publish = false` 包。
- **我要升级数据或部署**：看[运行与数据](docs/OPERATIONS.md)。
- **我要理解 0.11.3 发布内容**：读[0.11.3 发布说明](docs/release-notes-agfm-core-v0.11.3.md)；0.11.2 的检索预算、宿主协作与模型可读证据及发布后勘误见[上一版发布说明](docs/release-notes-agfm-core-v0.11.2.md)。改未来版本时不要把当前发布行为当作可以悄悄改变的实现细节。

## 环境与工作方式

主要验证平台是 Windows（`x86_64-pc-windows-msvc`），MSRV **Rust 1.85.1**，edition 2021。不要引入网络服务、数据库或运行时后台线程；
新增依赖要有明确理由并更新 lockfile。`#![forbid(unsafe_code)]` 是核心约束，C ABI 预览只封装同一协议，不复制业务规则。

```bash
cargo +1.85.1 fmt --all -- --check
cargo +1.85.1 clippy --workspace --all-targets --locked -- -D warnings
cargo +1.85.1 test --workspace --locked
cargo run --example demo --locked
cargo run --example memory_quality --locked -- --json
```

测试数会随改动变化，不在贡献指南中维护；验证时记录实际命令、通过数量和是否有已知环境限制。`retrieval_bench` 是可选性能观测，不是合并门槛。
CI 工作流在 `.github/workflows/tests.yml`。提交前检查 `git diff --check`；不要提交生成的 `target/`、临时 workspace 或本机路径。

## 修改代码时

1. **先确定层和退场语义**：新状态是过程、结论、事件、关系还是宿主工作记忆？它如何归档 / 删除 / 恢复？不要把一切塞进知识文档。
2. **保持单一写入入口**：公开写路径经 `MemoryHub` 协调锁、内存索引、顺序与失败语义。不要从 Store 外部直接改盘上文件。
3. **覆盖失败路径**：考虑写盘失败、损坏文件、中断恢复、回滚失败后的 poisoned、重开重建、配额 / 高水位与旧句柄。
4. **权限是逐次检查的**：新 API 若要进入 `MemorySession` / `Session`，明确所需 read / write / confirm 权利、命名空间、隐藏数据与错误脱敏；
   普通单条业务保持全权与受限两条路径测试。宿主管理默认不进令牌作用域。
5. **不改旧语义偷偷变强**：软归档不是删除；模型自述不因写入便利变 verified；检查点不包含访问控制；恢复检查点不会撤销令牌。
6. **外部向量 / 模型相关行为不内置网络**：嵌入与重排由宿主提供；本地算法必须确定性、可解释、可复算。
7. **公共 API 文档**：公开类型、字段、builders 和错误条件写 rustdoc；模块级说明要能让读者知道它解决哪类问题。只改内部实现才不必改手册。

## 修改协议、CLI 与数据格式

- **协议**：新增命令、字段或枚举值属于线格式变化，提升 `PROTOCOL_VERSION`，更新 `docs/PROTOCOL.md`、时间线 / 版本表、JSON 往返与受限句柄拒绝测试。
  不要给现有字段塞未经声明的新形状。`EngineMemory::execute` 与 `execute_json` 必须走同一逻辑。
- **CLI**：`--help` 是参数事实来源；更新 `docs/CLI.md` 的任务分组、退出码与示例。参数校验在打开 / 写入前尽量完成，破坏性命令保留显式确认或不可逆提示。
- **持久化**：新增字段或目录时提升 `SCHEMA_VERSION`；说明旧文件缺省与升级、旧二进制拒绝更高 schema、备份与恢复。不要在不提醒的情况下让旧版本写回丢字段。
- **版本号是三种**：Cargo 包版本、磁盘 schema、线协议版本独立维护；核对 `Cargo.lock`、协议 / FFI 声明与文档，不把三者互相当版本号。

## 文档写作约定

- **读者和任务优先**：根 README 只做定位、版本状态和导航；使用手册讲概念 / 用法 / 边界；CLI 按命令任务分组；协议是字段与线格式契约；
  运行与数据讲部署与失败；设计说明讲取舍，不复述逐版本发布记录。
- **单一事实来源**：字段默认值与签名以 rustdoc / `--help` 为准；不要在四份文档里各维护一套长参数表。行为说明必须与代码一致。
- **状态优先**：未发布能力标“本地预览 / 未发布”，不写成可从注册表安装；正式发布后才把预览说明改为发布说明并更新版本表。
- **历史不重写**：已发布说明与旧 CHANGELOG 条目保留当时结果；可修错误链接，但不能把过去数字改成今天口径。开发过程日志、内部路线图与跨仓库对账表不放进公开文档；
  Git 历史保留它们即可。
- **示例是契约**：README / OPERATIONS / USAGE 的 Rust 代码块由文档测试编译；没准备把示例编译通过就标为 `text`，不要写假 API。
  参数、退出码、数据影响必须先运行验证。质量 / 性能示例注明它不能证明什么。
- 修改后至少做相对链接、删除文档引用、重复 / 矛盾版本声明的搜索。`docs/README.md` 是唯一导航真相来源，不再为每个旧文档保留入口。

## 发布流程（维护者）

**只有维护者明确说“发”才可以发布。** 日常修复不推送发布 tag、不发布 crates.io、不创建 GitHub Release，也不要把“WIP 版本”写成已发布。
得到指令后按下面的顺序走；已经发布的版本不可覆盖，任一步失败都应停在失败点，先确认哪些外部副作用已完成，不能把旧版本号重新包装成同版。

1. **定版本与状态**：确认 `Cargo.toml`、`protocol/Cargo.toml` 与 `Cargo.lock`；FFI 的 `0.1.0` 是独立 ABI 预览版本，协议仍是 `publish = false`。
   把 README、文档索引、使用手册、CLI / 协议参考、运行文档、CHANGELOG 和发布说明里的预览 / 未发布口径改为实际版本与日期，
   文件名用 `docs/release-notes-agfm-core-v<version>.md`。搜索残留的“未发布 / 仅本地源码 / 0.10 是当前版”等矛盾声明。
2. **跑完整门禁**：MSRV `1.85.1` 与当前 stable 都运行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
   `cargo test --workspace --locked`、release 模式全量测试、`cargo run --example demo --locked` 与质量示例 `--json`；检查本地 Markdown 链接 / 锚点与 `git diff --check`。
   本地 stable 通过不能替代 MSRV；发布前还必须有待发布提交的 GitHub CI 两条矩阵均通过，不能先发布再修门禁。
   测试数写入文档时必须来自这次实际输出，旧版本数字不能沿用。
3. **检查发布物**：核对 `cargo package --list --locked -p agfm-core` 的文件范围与 `cargo publish -p agfm-core --dry-run --locked`。
   根 crate 的打包范围不包含作为独立 workspace 成员的 `protocol/`；发布说明、许可证与 README 必须进包，`target/`、凭据、临时 workspace 不得进包。
4. **提交并标记**：把版本与正式文档一起提交。annotated tag 名是 `agfm-core-v<version>`，它的 peeled commit 必须等于待发布提交。
   先核对远端 main / tag 未被他人推进；得到发布授权后推送 main，再推该 tag。
5. **发布不可逆包**：运行 `cargo publish -p agfm-core --locked`。只发布核心包；不要为了“顺手”发布标记为 `publish = false` 的协议 / FFI crate。
   若 crates.io 已发出但 GitHub Release 失败，不要改号重发同一版本；继续完成或如实报告剩余步骤。
6. **GitHub Release**：从同一 tag 创建非 draft、非 prerelease 的 Release，标题 / 正文用本次发布说明的事实，并链接对应文档；
   不要用 main 当前文档替代该 tag 的说明。发布物默认是源码包与 crates.io 包，不要虚构附加二进制资产。
7. **发布后核验**：从远端确认 main、tag 对象和 peeled commit；确认 crates.io 目标版本存在、未 yank，下载的实际 `.crate` checksum 与 API 一致；
   在隔离目录 `cargo install agfm-core --version <version> --locked` 并运行 `agfm --version` / 新命令帮助；确认 GitHub Release 非草稿且为预期最新版本。
   最后把远端校验结果和仍有残留的外部步骤写清楚。
