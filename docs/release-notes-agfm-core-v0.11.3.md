# AGFM Core 0.11.3 发布说明

> 2027-01-02。核心包版本 **0.11.3**，协议 crate 版本随核心到 0.11.3 但继续 `publish = false`，C ABI 预览仍为独立版本 0.1.0。
> 磁盘 schema 仍为 **7**，JSON 线协议仍为 **v10（28 个命令）**。本版是 0.11.2 后的安全、隐私与耐久性审计修复。

0.11.3 不新增记忆功能，也不改变默认检索、排序、token 估算或持久化格式。它修复 0.11.2 中已经确认的越权读取、
擦除报告／误删风险、状态文件缺失时 flow guard 失败开放，以及无界读取和误导性的会话空表语义。

## 安装与升级

```bash
cargo install agfm-core --version 0.11.3 --locked
agfm --version
```

```toml
[dependencies]
agfm-core = "0.11.3"
```

### 兼容性

- 0.11.2 的 schema 7 workspace 可直接打开，无需迁移；线协议没有新增字段、错误码或命令。默认 token 估算和检索结果不变。
- Rust API 为增量兼容：新增 `MemoryHub::access_audit_tail(limit)` 与受限会话的
  `try_list` / `try_list_episodes` / `try_list_concepts` / `try_list_relations`。旧列表方法保留原签名，
  但会话撤销或过期时仍返回空表；依赖“空表即成功”的调用方应改用 `try_` 变体。
- **Basalt 宿主 guard 的运维契约更严格**：0.11.2 把缺失状态当作无 pending；0.11.3 要求显式初始化证据。
  首次部署或状态丢失后，先确认引擎已清理并空闲，再运行 `--init-guard --workspace DIR`（或同一显式 `--state-file FILE`）。
  成功擦除后保留不含目标 ID、模型名或引擎／CLI 路径细节的 `completed` 标记；只保留 workspace 初始化元数据。
  未初始化、缺失、pending、损坏或不可读都由 guard 退出 2，必须拒绝推理流量。`--init-guard` 不会覆盖 pending。
  `--guard`、`--status`、`--resume`、`--init-guard` 均须提供 `--workspace DIR` 或显式 `--state-file FILE`。
- 其余公开类型形状、错误码和 CLI 既有参数保持兼容；唯一有意的行为变化是已撤销／过期会话的 CLI 与协议列表读取
  现在返回权限错误，不再伪装成成功空表。

## 1. 安全与隔离

- **受限渲染命名空间隔离**：`MemorySession::render_evidence_for_model` 现在只解析令牌可读命名空间内的概念和关系。
  即使调用方手工构造或反序列化 `EvidencePack`，把隐藏命名空间的概念 ID 放入 `graph_path`，也不会再读出其名称、
  关系类型、权重或备注。全权 `MemoryHub` 的渲染行为不变；合法可读图关系仍正常解析。
- **访问审计有界读取**：`capability audit --limit N` 逐行扫描审计日志并只保留最后 N 条有效事件，不再先读入整份日志
  和全部事件再截断；`MemoryHub::access_audit_tail(limit)` 提供同类流式 API。擦除统计审计事件数同样逐行计数。
  全量 `access_audit()` 保留，但其内存随日志增长的性质已在文档中明确。
- **失效会话明确拒绝**：新增可失败的 `try_list*` 列表入口并由 CLI、受限协议句柄采用。令牌过期或撤销后返回
  `PermissionDenied`，不再把“没有权限”误报成成功空数组。

## 2. 擦除、快照与恢复

- **残留报告覆盖名称**：`residual_files` 现在也报告文件名或目录名中出现目标 ID 的未知 workspace 路径。
  命中目录本身会列入，其内部仍继续扫描；擦除不会擅自删除未知导出。此类残留使 `verified_clean=false`。
- **上下文清除计数纠正**：`ErasureReport.context_entries_cleared` 改为真实清空的上下文条目数，
  不再误用 `ContextWindow::clear()` 返回的 token 数。删除动作本身不变。
- **快照身份绑定**：快照内嵌 `snapshot_id` 必须等于文件名派生 ID。不一致的快照被拒绝用于恢复或按内嵌 ID 删除，
  `doctor` 会报告该问题；擦除只处理身份有效的快照，不再可能因损坏或手工改名文件删除另一个有效快照。
- **doctor 事务可见性**：遍历事务目录时传播目录项类型／元数据读取错误并报告，不再用吞掉错误的 `is_dir()` 把尚未检查的
  未恢复事务当作不存在。

## 3. 宿主引擎擦除协作

Basalt 宿主适配器仍按“先持久写 pending 意图，再 Core erase、引擎 clear、unload／reload 核对”的顺序工作，
但现在使用可证明已初始化且已完成的持久标记，而不是完成后删除唯一状态文件：

- `--init-guard` 是显式初始化入口；已初始化且空闲时幂等，pending 或损坏时拒绝覆盖。
- `--guard` 只在已初始化、无 pending 且状态可读时退出 0；未初始化、状态丢失、pending、损坏或不可读都退出 2。
- 成功后只写入 `completed` 标记，并用新 ID 清空目标 ID、模型、baseline、引擎／CLI 路径与阶段执行细节；
  pending 文件仍按原流程保留恢复所需信息。
- 完整流程、退出码和边界见[使用手册](USAGE.md#15-0110-新增时间维护质量与擦除)与[运行与数据](OPERATIONS.md#6-生命周期维护与擦除)。
  它仍只保护调用 `--guard` 的流量，不能替代备份、外部分布治理或硬件清零。

## 4. 发布门禁与验证

本版在 Windows `x86_64-pc-windows-msvc` 上完成：

- Rust **1.85.1（MSRV）**：`cargo fmt --check`、严格 workspace Clippy、debug 全量测试，**49 个目标、335 项通过**。
- 当前 stable：严格 workspace Clippy、debug 与 release 全量测试，均为 **49 个目标、335 项通过**；严格 rustdoc、
  `demo` 与 `memory_quality --json` 示例、根 crate 打包与校验通过。
- 宿主擦除 Node 故障注入：**9 项通过**，覆盖显式初始化、幂等、pending 不被覆盖、缺失／损坏失败关闭、Core 失败、
  clear 失败、unload／reload 响应丢失与 reload 失败恢复。
- 文档链接／锚点、`git diff --check`、`cargo package --list` 与 `cargo publish --dry-run` 检查通过。
  GitHub Actions 在 MSRV 与当前 stable 双矩阵验证发布提交。

相比 0.11.2 的 49 个目标、330 项 Rust 测试，本版新增五项回归：受限渲染越权、名称残留、上下文条目计数、
损坏快照身份和审计尾读；Node 测试由八项增至九项。测试数量只陈述本次运行结果，不代表真实模型质量或通用引擎保证。

## 5. 与 0.11.2 的关系

[0.11.2 发布说明](release-notes-agfm-core-v0.11.2.md)中的 token 预算校准、宿主真实计数、查询融合、可读图证据、
原始历史回找和有界扫描能力全部保留。该页的发布后勘误记录了 0.11.2 已发布树存在的问题；本版包含对应修复，
但不重写 0.11.2 标签、crate 或历史测试结果。0.11.2 用户若依赖受限会话渲染、擦除证明或宿主 guard，应升级到 0.11.3。
