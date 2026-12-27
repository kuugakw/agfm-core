# AGFM Core 0.1.0 — 通用内核初版

发布日期：2026-12-18。`agfm-core` 是从 `ai-game-for-memory` 通用引擎派生的独立并行线，
能力基线为 `ai-game-for-memory 0.1.2`。原仓库与原包继续保留，两条线独立演进；这是新包名的初版，版本号重新从 `0.1.0` 开始。

## 本版重点

- **命名与定位**：新线以 `agfm-core` 为包名，库导入名 `agfm_core`；可执行文件仍是 `agfm`。
  定位为本地优先、可审查的分层记忆引擎，面向离线 AI 应用与 Agent，不再把游戏当作默认宿主。
- **通用化文档与示例**：README、crate/CLI 帮助、`examples/demo.rs` 和设计说明使用中性场景
  （设置页、配置保存、项目端口与用户偏好）。所有记忆能力、公开 API、检索与治理规则不变。
- **干净的新 workspace 标识**：新 workspace 的 `meta.json` 写 `"format": "agfm-core"`。
- **旧 workspace 可继续使用**：当前版本接受旧标识 `"ai-game-for-memory"`，打开时不改写旧文件，
  `doctor` 也认两种标识。staging、archival、snapshots、knowledge、workflow 与上下文文件布局不变。
- **默认目录更新**：默认 workspace 改为 `agfm_core_data/`。旧版的 `ai_game_for_memory_data/`
  不会自动移动，可显式传 `-w ai_game_for_memory_data`，或先备份后改名。

## 从 `ai-game-for-memory` 接入

1. 关闭使用该 workspace 的旧 `MemoryHub` / `agfm` 进程，并备份整个 workspace。
2. Rust 依赖改为 `agfm-core = "0.1.0"`，`use ai_game_for_memory::...` 改为 `use agfm_core::...`。
3. CLI 仍用 `agfm`，环境变量仍为 `AGFM_WORKSPACE`。使用默认目录时，记得把旧目录改名或传 `-w`。
4. 旧二进制可以打开带旧标识的 workspace；它不能打开由 `agfm-core` 新建、标识为新格式的 workspace。

完整说明见 [运行与数据「与 ai-game-for-memory 并行及数据兼容」](OPERATIONS.md#3-与-ai-game-for-memory-并行及数据兼容)。

## 验证

- `cargo fmt --all --check` 通过；
- `cargo clippy --all-targets -- -D warnings` 通过；
- `cargo test` 通过：119 项（39 单元 + 79 集成 + 1 文档）；
- `cargo run --example demo` 通过，输出为通用本地应用场景；
- `cargo package --locked` 的归档校验通过，解包后的独立目录也跑通全部 119 项测试。

## 许可

MIT。
