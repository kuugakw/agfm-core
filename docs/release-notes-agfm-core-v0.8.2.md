# AGFM Core 0.8.2 — 协议 v7 与受限作用域错误边界

发布日期：2026-12-28。上一发布：0.8.1。本版是 0.8.1 之后的兼容性与边界补丁：核心与随源码提供的协议 crate
均为 **0.8.2**（后者仍 `publish = false`），可选 C ABI 预览仍为 `agfm-core-ffi` 0.1.0；磁盘 schema 仍为 **6**。
**线协议提升到 v7，v1–v6 请求被 `unsupported_protocol_version` 拒绝。** 不新增命令、字段或存储格式。

## 为什么本版提升到 v7

0.8.1 已在同一 `protocol_version = 6` 下收紧了确认字段权限：只持 `write` 的受限会话提交 `verified=true` 等请求，
从 0.8.0 的成功变为 `permission_denied`。这是可观察的命令语义变化，而协议契约明确要求这种变化提升协议版本；
保留 v6 会让宿主无法仅凭协议版本判断应采用哪套权限语义。0.8.2 因此保留安全修复，但将当前协议设为 **v7**：

- `PROTOCOL_VERSION = 7`，`agfm_protocol_version()` 返回 **7**，响应信封报告 7；所有 v1–v6 请求在业务执行前拒绝。
- v7 与 v6 拥有相同 22 个命令和 JSON 形状；变化来自确认权的拒绝结果与下述作用域错误边界，不是新增字段。
- 从 0.8.1 / v6 升级的客户端必须改为发送 `protocol_version: 7`；旧版本二进制继续只接受其自身协议版本。
  核心 Rust API 的公开函数签名、枚举与磁盘 schema 不变。

## 受限会话不泄露隐藏命名空间

- **所有权错误脱敏**：令牌未获某命名空间时，`MemorySession` 返回的 `PermissionDenied` 正文不再包含该隐藏命名空间名。
  宿主可读的 `access/audit.log` 仍保留真实目标与 `namespace_not_granted`，便于全权运营者审计。
- **跨命名空间 ID 冲突不再成为探测渠道**：知识 / Episode 的全局唯一 ID、`caused_by` 引用、概念 ID、关系端点若已由令牌不可见的
  命名空间占用（Episode ID / `caused_by` 按核心同样 trim 前后空白后比较），受限会话现在返回正文脱敏的
  `permission_denied`（协议错误码 `permission_denied`），不再把核心的跨命名空间
  `invalid_input` 及隐藏命名空间名交给调用方。`remember` / `update_metadata` / `upsert_concept` / `relate`、Episode 因果关系和
  `write_batch` 的 `remember` / `record_episode` / `upsert_concept` / `relate` 预检都覆盖；批次在任一项隐藏冲突时任何写入都不落盘。
  若另一命名空间本就在令牌授权范围内，它仍是可见诊断，核心的跨命名空间 `InvalidInput` 语义保留。
- **外部向量维度错误去标识化**：全 workspace 只能使用一个外部向量空间，维度不匹配仍返回 `invalid_input` / `InvalidInput`，
  但错误只报告**调用请求的维度**，不再包含已有文档 ID 或现有向量维度。因此受限 `search` / `recall` 与写入 / 更新无法借错误文本
  获取隐藏文档的 ID 或现有向量维度；全权宿主也使用同一安全错误文本。全局维度是否被接受仍是可观察的规则，
  调用方可能据接受 / 拒绝推断存在某个维度的向量；本版不把“错误正文不含身份”夸大为消除这一全局约束的侧信道。

## 门禁与补偿边界

- **poisoned fail-stop 覆盖早退路径**：`MemorySession` 的所有变更方法现在在查目标之前检查 `ensure_usable`。
  poisoned 后调用 `confirm` / 更新 / 强化 / 删除 / Episode 操作 / 概念图操作时，即使目标不存在也返回 poisoned 的 `Io`
  错误，而不是 `NotFound` 或成功的 `removed:false`。只读查询 / 统计 / `doctor` 仍可用于诊断。
- **批事务只做一次入口准入**：`write_batch` 在复制目录备份前测量一次 workspace 高水位；进入事务后的逐项核心写不再被自己刚创建的
  `.agfm-batch-tx` 副本触发第二次准入门槛。因此从线下通过的批能使用文档承诺的“单次跨线”余量，批内 `QuotaPolicy` 精确配额、
  回滚 / 重建与 poisoned 行为不变。批完成或回滚后，下一次独立增长写仍重新测量；删型批仍不需要增长准入。
- **staging 补偿失败隔离**：`stage` 写 staging 成功但写上下文失败时仍先截断回滚；若该回滚本身失败，`MemoryHub` 现在进入
  poisoned 并返回包含两项失败原因的 `Io`，后续变更拒绝直到 drop 重开。尚未进入上下文的流水行不会被静默当作成功记录，
  也不会在重开时被自动猜测删除；运营者应按错误检查 staging 内容并显式清理。此路径不把两个文件宣称为原子事务。

## 文档与验证

- 清理 0.8.1 文档审计残留：DESIGN 明确原生会话自 0.8.1 起逐条查 `ensure_active`（权利 / 命名空间仍是创建时快照）；
  不再把信封解析称为严格互斥校验；明确 poisoned 早退、批备份准入与 staging 补偿失败的真实边界。
- Windows + Rust 1.100.1：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` **270** 项通过：62 单元、184 项 core 集成、10 项协议集成、2 项 FFI 集成、12 项文档测试。
  另做 demo、FFI DLL 的 Python ctypes smoke、cargo package 与文档链接检查；CI 固定 Windows + Rust 1.85.1。
- 新增：staging 补偿失败 poisoned 单元测试；批事务备份跨线仍可使用与下一次独立写拒绝；隐藏文档 / Episode / 概念 / 关系的
  脱敏与统一 `permission_denied`（含批次）、向量维度不泄露隐藏 ID / 维度的原生与协议测试。

完整变更见 [CHANGELOG](../CHANGELOG.md)，行为见 [使用手册](USAGE.md)，协议迁移见 [PROTOCOL](PROTOCOL.md)。

许可：MIT。
