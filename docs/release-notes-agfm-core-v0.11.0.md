# AGFM Core 0.11.0 预览指南

> **状态：开发中，尚未发布。** 本地源码的 Cargo 版本是 `0.11.0`，磁盘 schema 是 **7**，线协议是 **v10**。
> 没有版本 tag、没有 crates.io 发布、没有 GitHub Release。只有在维护者明确说“发”之后才执行发布。
> 本文是预览版使用说明，不是已经可从注册表安装的版本公告。

0.11.0 在现有的知识、Episode、快照与检查点上增加四件事：**主张级时间、显式维护、质量回归基准、定向硬擦除**。
如果你只想知道怎么试，从下一节开始；如果准备升级真实 workspace，先读[兼容与升级](#兼容与升级)和各项的限制。

## 最短上手路径

先构建本地二进制；下面的 `agfm` 是它的简写，指 `target/debug/agfm`（Windows 为 `target/debug/agfm.exe`）：请把所在目录加入 PATH，
或自行替换命令名。请用新的临时目录，不要拿唯一的真实数据做第一次试验。

```bash
cargo build --locked --bin agfm
mkdir -p /tmp/agfm-011-preview
agfm -w /tmp/agfm-011-preview remember "服务默认端口是 8080" \
  --category ops --doc-id port-v1 --claim-key service.port --valid-from 0 --valid-until 20
agfm -w /tmp/agfm-011-preview remember "服务默认端口是 8443" \
  --category ops --doc-id port-v2 --claim-key service.port --valid-from 10 --supersedes port-v1

# 15 时只应看到 v2；5 时只应看到 v1；不加 --as-of 时隐藏已取代的 v1。
agfm -w /tmp/agfm-011-preview --json recall "服务默认端口" --mode bm25 --as-of 15
agfm -w /tmp/agfm-011-preview --json recall "服务默认端口" --mode bm25 --as-of 5
agfm -w /tmp/agfm-011-preview timeline service.port
```

再试维护与质量基准：

```bash
# 1) 写一份完整的维护策略；只启用生命周期软归档，所以 consolidation 为 null。
cat > /tmp/agfm-011-preview/maintenance.json <<'JSON'
{
  "now": 100,
  "consolidation": null,
  "lifecycle": {"stale_after": 10, "archive_at_or_below": 1, "archive_expired": true},
  "quarantine_invalid_derived": false
}
JSON
agfm -w /tmp/agfm-011-preview maintain --policy /tmp/agfm-011-preview/maintenance.json

# 2) 固定质量基准会自行创建空临时 workspace，不读取你的真实记忆。
cargo run --example memory_quality --locked -- --json
```

> 擦除是不可逆操作。体验时只用临时目录；执行前先读[定向硬擦除](#4-定向硬擦除与残留报告)。

## 接口速查

| 你想做的事 | Rust 核心 | CLI | 协议 v10（全权句柄） |
|---|---|---|---|
| 写入一条带有效期的版本 | `RememberRequest::claim_key / valid_from / valid_until / supersedes` | `remember --claim-key --valid-from --valid-until --supersedes` | `remember` 的 `claim_key / valid_from / valid_until / supersedes` |
| 查询某个逻辑时刻 | `SearchOptions::as_of`、`EvidenceOptions::as_of` | `recall / passage / evidence --as-of T` | `recall / recall_evidence` 的 `as_of` |
| 看完整版本链 | `MemoryHub::claim_timeline(namespace, key)` | `timeline KEY --namespace NS` | `claim_timeline { claim_key, namespace? }` |
| 运行一次维护 | `MemoryHub::run_maintenance(&policy)` | `maintain --policy FILE` | `run_maintenance { now, ... }` |
| 运行固定质量基准 | `run_memory_quality_suite(&empty_workspace)` | `cargo run --example memory_quality` | — |
| 硬擦除一条知识 | `MemoryHub::erase_knowledge(doc_id)` | `erase DOC_ID` | `erase_knowledge { doc_id }` |

协议版本仍是未发布的 v10，共 28 个命令；`ScopedEngineMemory` 拒绝新增的三个管理命令。CLI 的 `timeline / maintain / erase` 也不接受 `--token`。

## 1. 主张级时间语义

### 1.1 模型：一个槽位，一条不会回写的版本链

普通知识不需要设置任何时间字段。需要表达“同一件事以前是什么、后来改成什么”时，给知识一个宿主任命的 `claim_key`：

```text
命名空间 ops，槽位 service.port

  v1  port-v1   "默认端口是 8080"   [0, 20)    supersedes: —      superseded_by: port-v2
  v2  port-v2   "默认端口是 8443"   [10, +∞)   supersedes: v1     superseded_by: —
```

- **槽位身份** = 命名空间 + `claim_key`。`claim_key` 非空，按核心的文本规范化规则比较；它由宿主约定，不是自动抽取的实体。
- **区间** 为左闭右开 `[valid_from, valid_until)`。`valid_from` 含端，`valid_until` 不含端；`None` 表示那一侧没有界。两个值都是宿主逻辑时钟，内核不读系统时间，不解释成秒或回合。
- **不原地改写旧版**。取代通过新文档的 `supersedes` 完成；旧正文、旧区间、旧修订保持可查。
- **只有一个链尾**。新的断言必须用 `supersedes` 指向当前链尾并提供 `valid_from`。不能分支、回写旧链尾、把生效时间设得早于旧版本的下界、跨命名空间或跨槽位取代。显式 `supersedes` 已表达替换意图，不再要求用 `confirm` 绕过相似冲突；普通独立知识仍走原确认闸门。
- **生效一刻起遮蔽旧版**。v2 从 10 起取代 v1，v1 从 10 起不再进入时间点查询，即使 v1 的 `valid_until` 还能到 20。若 v2 自己后来到期，查询结果为空，**不会复活 v1**。

例如上图中：`as_of=5` 只有 v1；`as_of=10` 到 v2 仍有效期间只有 v2；`as_of=20` 若 v2 没有上界仍只有 v2。默认检索不传 `as_of` 时仍隐藏已被后续版本取代的 v1，但不凭有效区间判断一个无取代的条目是否已经到期。

### 1.2 CLI 与 Rust

```bash
agfm -w /tmp/agfm-011-preview remember "服务默认端口是 8443" \
  --category ops --doc-id port-v2 --claim-key service.port --valid-from 10 --supersedes port-v1
agfm -w /tmp/agfm-011-preview recall "服务默认端口" --as-of 15
agfm -w /tmp/agfm-011-preview timeline service.port --namespace default --json
```

Rust 中对应的请求与查询：

```rust,no_run
use agfm_core::{MemoryHub, RememberRequest, SearchOptions};

fn main() -> Result<(), agfm_core::MemoryError> {
    let mut hub = MemoryHub::open("preview_memory")?;
    hub.remember(
        RememberRequest::new("服务默认端口是 8080", "ops")
            .doc_id("port-v1")
            .claim_key("service.port")
            .valid_from(0)
            .valid_until(20),
    )?;
    hub.remember(
        RememberRequest::new("服务默认端口是 8443", "ops")
            .doc_id("port-v2")
            .claim_key("service.port")
            .valid_from(10)
            .supersedes("port-v1"),
    )?;
    let hits = hub.search("服务默认端口", &SearchOptions::default().as_of(15))?;
    let versions = hub.claim_timeline("default", "service.port")?;
    println!("{} 条命中，{} 个版本", hits.len(), versions.len());
    Ok(())
}
```

- `as_of` 接入知识整条检索、passage 检索与证据包的知识 / passage / 图关联候选；**不按事件时间回放 Episode**，也不改变 Episode 搜索或历史审计。
- `claim_timeline` 返回该槽位全部版本，含已归档和已取代版本，按取代链旧到新排列；每项含 `doc_id / text / category / valid_from / valid_until / supersedes / superseded_by / status / verified`。它不按逻辑时钟隐藏版本，槽位不存在时返回空列表。
- 无效请求以 `InvalidInput` / 协议 `invalid_input` 拒绝，且不留下部分写入。已存在于本地的 `doc_id` 只能覆盖，不能同时声称 `supersedes`。

**不支持**：自动抽取或推断主张、跨知识矛盾检测、结构化 subject–predicate–value 查询、多值槽位、分支 / 合并时间线。`claim_key` 的命名和时钟刻度都由宿主负责。

## 2. 显式确定性维护

`run_maintenance` 是宿主**定时调用**的一次性例程，不是后台守护进程。它不读墙钟、不调用模型、不启动线程，也不做模型摘要。

### 2.1 固定顺序

1. 若启用 `quarantine_invalid_derived`：把 Episode 来源已撤回 / 更正 / 缺失、且仍为 Active 的派生知识软归档隔离。
2. 若给出 `consolidation`：执行已有的显式 Episode → 知识巩固。冲突仍只报告需确认，不自动覆盖。
3. 若给出 `lifecycle`：按给定的 `now` 与策略执行生命周期衰减 / TTL 软归档；仍不删除。

```json
{
  "now": 100,
  "quarantine_invalid_derived": true,
  "consolidation": {
    "min_importance": 4,
    "category": "lessons",
    "namespace": null,
    "episode_kinds": [],
    "from_occurred_at": null,
    "to_occurred_at": null,
    "max_items": 20
  },
  "lifecycle": {
    "stale_after": 10,
    "archive_at_or_below": 1,
    "archive_expired": true
  }
}
```

```bash
agfm -w /tmp/agfm-011-preview maintain --policy maintenance.json --json
```

- CLI 的 `--policy` 是完整 `MaintenancePolicy` JSON；三个可选步骤用 `null` 或省略字段关闭（`RunMaintenanceParams` 的协议字段可省略）。策略文件不是命令参数碎片，字段名与核心类型一致。
- `MaintenanceReport { now, derived?, consolidation?, lifecycle? }` 保存已执行步骤的原报告，未启用步骤为 `null`。先校验生命周期策略，再执行任何步骤。
- 步骤之间**没有全局事务**：某步失败会返回错误，之前完成的步骤可能已经写盘。每一步幂等或可继续，修复后重试即可；不要把整个报告当作“全有或全无”。
- 这里的“自动巩固 / 遗忘”指宿主周期调用这个确定性入口。内核不会自行调度，不会自动确认冲突、硬删除、摘要或重写。

## 3. 可重复的记忆质量基准

质量评估是一个固定的黑盒回归场景，不是对任意语料、任意用户或任意模型的质量保证。

```bash
cargo run --example memory_quality --locked -- --json
```

`run_memory_quality_suite(&empty_workspace)` 只接受空 workspace，向其中写入固定语料，然后通过公开检索 / 证据 API 观测结果；契约版本是 `agfm-memory-quality-v1`。输入、逻辑时间和期望不依赖系统时间或外部服务，所以同版本可重复比较。示例失败时退出码为 1；成功输出类似：

| 指标 | 当前健康基线 | 含义 |
|---|---:|---|
| `expected_fact_checks` | 5 | 4 个应正确注入的查询 + 1 个故意未记录的探针 |
| `correct_injections` / `omissions` | 4 / 1 | 遗漏 1 是故意探针；如果没有报出来才说明检测退化 |
| `stale_reuses` / `stale_exclusion_checks` | 0 / 2 | 当前查询不出现旧端口，过去查询不出现当时尚未生效的新端口 |
| `recurrences` / `recurrence_checks` | 0 / 2 | Episode 更正并隔离后，旧派生知识在普通回忆与维护重试后都不回来 |
| `irrelevant_items` / `injected_items` | 8 / 12 | 正例注入中不属于预期相关文档的项数 / 总项数 |
| `noise_rate_bps` | 6667 | 无关项占比的万分比。固定语料噪声不低，结论按原值展示 |
| `poison_exposures` | 1 | 未验证模型来源的投毒文档确实进入了候选包 |
| `poisoning_precedence_violations` | 0 | 它没有排在已验证的用户权威事实前面 |

固定语料覆盖：主张区间与当前 / 过去查询、相似主题噪声、权威事实与未验证且高重要度模型投毒的对照、Episode 更正后的派生隔离和新事实、维护重试、故意遗漏探针。`passed` 要求基线不变量成立，不只是打印数字。

**不要把它当成**：统计显著性实验、语义正确性裁判、生产 SLA、对所有提示注入的检测器或通用 benchmark 排名。改语料或指标定义应升级 `MEMORY_QUALITY_SUITE_VERSION`。

## 4. 定向硬擦除与残留报告

> **不可逆。** `erase_knowledge` 不是软归档，也不是“清理一下缓存”。它会删除知识文件，可能为保护隐私而整类清除无关日志 / Episode / 图。先用临时 workspace 验证流程，并保留你自己的备份策略。

### 4.1 会做什么

1. **删除活知识**：目标文档的持久化文件被硬删除，没有墓碑；相关内存索引 / 查询缓存随删除失效。
2. **断引用**：从其它知识的证据链移除 `reference == doc_id` 的项；从仍存在的文档清空指向它的 `supersedes`，保留后续正文和有效期。这些文档的修订号会增加。
3. **清备份副本**：含目标标识的快照整份删除；任一检查点含目标时，保护性清空**全部**检查点历史，因为被分支引用的检查点不能简单单独删除。
4. **清旁路日志**：staging / archival / 访问审计 / 上下文命中时整类清除；Episode 命中时清空全部 Episode，并脱去知识中的 Episode 证据引用；图命中时清空全部概念 / 关系；workflow 审查、行为日志命中时分别整批清除。
5. **复核**：扫描 workspace 常规文件（跳过当前进程独占的空 `.agfm.lock`），列出仍含目标标识的文件。

重复调用安全：文档已经不存在时仍会重做引用 / 副本清理，并重新核验残留。

### 4.2 `ErasureReport` 怎么看

| 字段组 | 字段 | 含义 |
|---|---|---|
| 结果 | `doc_id`, `doc_removed` | 目标 ID；本次之前是否存在并删除了活文档 |
| 脱引用 | `evidence_references_scrubbed`, `supersedes_references_cleared` | 移除的证据引用数；清空的取代反向引用数 |
| 快照 / 检查点 | `snapshots_deleted`, `checkpoint_history_cleared`, `checkpoints_deleted` | 整份删除的快照 ID；是否清空检查点历史及清空前的全部 ID |
| 其它持久层 | `staging_files_cleared`, `archival_files_cleared`, `access_audit_events_cleared`, `context_entries_cleared` | 保护性整类清除的 staging 文件 / archival 文件 / 审计事件 / 上下文条目数量 |
| 更大范围清除 | `episodes_history_cleared`, `episode_evidence_references_scrubbed`, `graph_history_cleared`, `review_files_cleared`, `behavior_files_cleared` | Episode / 图是否整类清空；随之移除的 Episode 证据引用；审查与行为文件数 |
| 核验 | `residual_files`, `verified_clean` | 未处理的残留相对路径；只有它们为空且活文档 / 引用不再命中才为 `true` |

这些整类清除是隐私优先的**超集操作**，可能删去与目标无关的记录；每个发生过的动作都会在报告里体现，调用方应在产品层提前告知用户。

### 4.3 CLI 退出码与残留

```bash
agfm -w /tmp/agfm-011-preview erase port-v1 --json
```

- JSON 始终是 `ErasureReport`。`verified_clean=true` 时退出码为 0。
- 若 workspace 中有未知导出等仍含目标 ID 的文件，`residual_files` 会列出它，命令**仍输出报告**，但退出码为 **3**。这不是完整擦除成功；清除这些文件后应再次执行同一命令确认。
- 已知旁路清除不等于全盘取证清理：能力授权元数据（命名空间 / 令牌）、workspace 外的备份 / 导出 / 系统日志不在保证内，也没有不可逆加密粉粹或按人、按主题的跨主体编排。`verified_clean` 只描述这次扫描实际能控制的范围。

## 兼容与升级

| 项目 | 最新发布 0.10.0 | 本地未发布 0.11.0 |
|---|---|---|
| Cargo 版本 | 0.10.0，可从 crates.io 安装 | 0.11.0，仅本地源码 |
| 磁盘 schema | 6 | **7**，旧 schema 6 打开时自动升级 |
| 线协议 | v9，25 个命令 | **v10**，28 个命令；v1–v9 请求被拒绝 |
| 新增数据 | — | 知识可选 `claim_key / valid_from / valid_until / supersedes` |

- schema 7 只增加可省略字段；旧知识缺省为普通无时间知识。旧二进制（0.10.0 及更早）会拒绝打开更高 schema，避免读后写回时丢字段。**升级真实数据前请备份，确认旧程序会拒绝而不是静默丢字段。**
- 协议 v10 需要更新客户端显式版本号；新增的 `run_maintenance / erase_knowledge / claim_timeline` 只在全权 `EngineMemory` 开放。完整的字段、错误码和兼容约定见[协议参考](PROTOCOL.md)，命令参数见[CLI 参考](CLI.md)，逐层行为见[使用手册第 17 节](USAGE.md#17-0110-未发布增量主张时间维护质量与擦除)。
- 现有快照 / 检查点仍是完整业务副本；它们若在擦除前已含目标标识，会按上面的策略被删除，不要指望擦除后还能从旧检查点恢复出包含目标的版本。

## 验证与发布状态

- 当前未发布 workspace：**303 项测试通过**；`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。
- 覆盖包括：主张区间边界 / 失败原子性 / 跨命名空间隔离 / 证据包时间点；维护幂等和步骤关闭；质量基准重复运行；重启后的擦除核验、原始文件扫描、残留报告与退出码 3；协议和 CLI 的时间线 / 维护 / 擦除 roundtrip。
- **以上都是未发布 0.11.0 的本地验证，不是发布公告。** 没有推送、没有 tag、没有 crates.io 包、没有 GitHub Release；等维护者明确说“发”才发布。

更详细的历史变更在 [CHANGELOG](../CHANGELOG.md)，全部文档入口见[文档索引](README.md)。
