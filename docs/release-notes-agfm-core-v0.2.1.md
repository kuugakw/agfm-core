# AGFM Core 0.2.1 — 共同底座对齐：从游戏线回灌通用加固

发布日期：2026-12-27。`agfm-core` 与游戏线 `ai-game-for-memory` 同源派生、共用十几个引擎模块（staging / archival / knowledge /
context / snapshot / decision / behavior / doctor / util / lock…）。游戏线在 0.2.1–0.8.x 之间对这些**通用模块**做的加固，
经逐文件对账后回灌 core；游戏语义（Episode、视角、生命周期、检查点、GameMemory…）不搬。共享模块清单、判定标准与剩余差异见
[`docs/SHARED_CORE.md`](SHARED_CORE.md)。

## 本版重点（全部是通用修复，无新功能）

### 文件与持久化安全

- **只把 `NotFound` 当不存在**：`util::read_json_file`、snapshot / context / staging / hub 的读取不再用 `Path::exists()` 吞掉权限等元数据错误。
- **长文件名有界**：`safe_stem` ≤ 223 字节、`hashed_stem` ≤ 250 字节（+`.json` ≤ 255），仍以原始 ID 的 8 位哈希结尾；
  原子写临时文件名不再拼接目标文件名（长目标名不再卡在临时文件阶段）。Windows 设备名（`CON` / `PRN` / `AUX` / `NUL` / `COM1–9` / `LPT1–9`，
  不区分大小写）经 `safe_stem` 自动哈希。
- **路径身份工具**：`util::path_identity`（Windows / macOS 大小写不敏感）、`has_json_extension`、`path_entry_exists`（`NotFound` 才是 false）。
- **哈希碰撞 / 占用拒写**：知识或行为的新文件若已被其它 ID 的路径身份占用（哈希碰撞）或存在受保护文件，返回 `MemoryError::Corrupt`，不覆盖。
- **损坏 / 错绑知识文件受保护**：`knowledge/` 里 JSON 损坏、`doc_id` 与文件名不匹配或重复的文件加载时跳过，但**永不覆盖**
  （`protected_paths`）；`clear_all` 后解除保护。行为文件遇错绑 / 重复 ID 时整组 `blocked_ids` 失败关闭。
- **快照按绝对时刻排序**：`(绝对秒, 纳秒, 名称冲突序号, id)`；同名 `_2` 不再压过毫秒更晚的快照；损坏候选 ID 的本地钟面在 DST 回拨取较晚实例、
  gap 返回 `None`（保守报损坏）。
- **staging `close()` 返回 `Result`**：`flush` 失败不再被吞；滚动边界 / `clear_all` 的关闭失败向上返回；`rollback_last` 关闭失败保留 `last_append`。
- **`fs4` 1.1.1**（`TryLockError`，只有 `WouldBlock` 映射 `Locked`；只读诊断共享锁以只读方式打开锁文件，只读锁文件不再阻断 doctor）；
  `sha2` 升到 `=0.11.0`（与游戏线一致，兼容 Rust 1.85）；新增 SHA-256 已知答案向量测试。

### 知识 / 检索

- **外部向量维度**：确认覆盖可替换条目自己的向量维度；新建才与全库比较；`search` 在空查询和 `Bm25` 模式下也校验 `query_vector` 维度。
- **检索参数先校验**：`top_k == 0`、非法 `namespace`、空 / 非有限 `query_vector` 在空查询早退前返回 `InvalidInput`。
- **确认覆盖保留证据**：旧证据保留并与请求证据去重合并；清空需显式 `KnowledgeUpdate::evidence(vec![])`。
- **改分类不能绕过相似闸门**：`update_metadata` 移入目标分类时在“同命名空间 + 目标分类”内再做 Jaccard 相似检查；
  同文检查补上同命名空间约束（此前跨命名空间的同文会误判为冲突）。

### 上下文 / 体检 / 恢复

- **超限恢复窗口规范化**：带更小 `max_tokens` 重开时，下一次 `add` 先按当前上限淘汰 / 截断旧窗口，调用后严格 `current_tokens <= max_tokens`；
  新条目被立即淘汰时 `add` 返回 `Ok(false)` 并回滚本次淘汰副作用。
- **doctor**：扩展名大小写不敏感；新增 `check_bound_json_files`（知识 `doc_id` / 行为 `behavior_id` 与 `hashed_stem` 文件名绑定、非空、不重复）；
  新增 `check_transactions`（遗留 `.agfm-clear-tx` 目录以 `transactions` 层报告不健康，只读不恢复）。
- **恢复 / 清空**：`recover_clear_transactions` 用 `file_type()` / `symlink_metadata` 区分 `NotFound` 与其它错误；`manifest.json` 只有 `NotFound`
  才当作尚未移动；清理已提交事务的 `remove_dir_all` 失败不再忽略；`meta.json` 读取用 `NotFound` 分支；`clear_all` 的 staging 关闭失败会清理事务壳并返回错误；
  `MemoryHub::close` 把 staging 的 `flush` 错误向上返回。

## 没有跟进的（有意）

- `config.rs` 的默认值调参（`context_max_tokens` 60_000 / `conflict_threshold` 0.55 / `hybrid_vector_weight` 0.1）会改变 0.2.0 用户默认行为，
  留作单独决定。
- 游戏线的 `poisoned` 状态机（回滚失败后拒绝后续写入直到重开）按路线图 0.8 整体设计。
- `chrono → jiff` 迁移（`util::now_local` 返回类型会变）留作 0.3.0 候选（chrono 的 RUSTSEC-2026-0543 是 INFO，非漏洞）。
- 游戏语义 `scope / holder / perspective / uncertainty / valid_from / valid_until`、生命周期、Episode、graph、checkpoint、GameMemory 都不搬；
  通用化在路线图 0.3–0.7。

## 兼容性

- **磁盘格式不变**：`SCHEMA_VERSION` 仍为 2，无字段 / 布局变化；0.2.0 workspace 直接打开。
- **行为变化**（都是收敛到更安全的语义）：确认覆盖不再清空旧证据；改分类受相似闸门约束；空查询先校验选项；
  超限恢复窗口下一次 `add` 后严格不超上限；损坏 / 错绑 / 碰撞文件拒绝覆盖。
- **依赖**：`fs4` 0.13 → 1.1.1；`sha2` 0.10 → `=0.11.0`；其余不变。

## 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1 stable）。
- `cargo test`：**149** 项（43 单元 + 105 集成 + 1 文档）。
  新增 16 项：`tests/shared_core_regressions.rs` 12 项 + `util` / `staging` 单元 4 项。
- 既有 133 项测试全部仍通过。

## 许可

MIT。
