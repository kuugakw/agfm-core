# AGFM Core 运行与数据

> 面向部署者和维护者：配置、磁盘、持久化保证、备份升级、故障处理、安全边界和验证入口。
> 怎么用各层见[使用手册](USAGE.md)；命令见 [CLI 参考](CLI.md)；接口协议见[协议参考](PROTOCOL.md)。

## 1. 版本与格式

| 通道 | 核心版本 | workspace schema | JSON 协议 | 命令数 |
|---|---|---|---|---:|
| 最新发布 | 0.11.3 | 7 | v10 | 28 |
| 上一版 | 0.11.2 | 7 | v10 | 28 |

0.11.3 已于 2027-01-02 发布，是 0.11.2 的安全、隐私与耐久性审计补丁；磁盘 schema 7、线协议 v10 与命令集不变，
已有 schema 7 workspace 无需迁移。本次没有改变默认检索、排序或 token 估算；0.11.2 引入的保守估算仍是校准后的启发式，
不是具体模型的严格上界。Basalt guard 改为显式初始化与缺失失败关闭，升级前必须按[0.11.3 发布说明](release-notes-agfm-core-v0.11.3.md#安装与升级)迁移。
0.11.0 打开 schema 6 workspace 时会把 `meta.json` 升为 7；知识新增的
`claim_key / valid_from / valid_until / supersedes` 都可缺省。**0.10.0 及更早二进制会拒绝更高 schema**，避免读后写回丢字段。
真实数据升级前备份；要回退程序时恢复升级前的整个目录，而不是让旧程序强行打开新目录。完整变更见[0.11.0 发布说明](release-notes-agfm-core-v0.11.0.md#兼容与升级)。

## 2. 配置

Rust 用 `Config` 构造 `MemoryHub`；默认值适合单本地应用，资源上限需宿主按场景设置。

```rust,no_run
use agfm_core::{Config, MemoryHub, QuotaPolicy};

fn open_configured() -> Result<MemoryHub, agfm_core::MemoryError> {
    let config = Config::new("project_memory")
        .with_context_max_tokens(8_000)
        .with_rag_top_k(5)
        .with_conflict_threshold(0.6)
        .with_quota_policy(QuotaPolicy::new().with_max_record_bytes(64 * 1024));
    MemoryHub::with_config(config)
}
```

| 配置 | 默认 | 作用 |
|---|---|---|
| `workspace` | `agfm_core_data` | 数据目录；CLI 用 `-w` / `AGFM_WORKSPACE` 覆盖 |
| `context_max_tokens` | `128000` | 上下文估算 token 上限；淘汰比例默认 0.5 |
| `staging_roll_hours` | `1` | 流水按小时滚动；`retention_days` 默认 7 影响清理 |
| `sync_jsonl_writes` | `true` | 每条 JSONL 追加 flush 后再 `sync_data`；设 `false` 可退回纯 flush 换吞吐 |
| `rag_top_k` | `5` | 普通知识检索未给 `top_k` 时的默认值 |
| `review_high_risk_only` | `true` | 决策审查只对高风险要求完整论证；中风险可改为也审查 |
| `snapshot_on_context_clear` | `true` | 清空上下文前是否先快照 |
| `conflict_threshold` | `0.6` | 同命名空间、同分类相似正文的拦截阈值；0 只关闭“相似但不相同” |
| `hybrid_vector_weight` | `0.5` | Hybrid RRF 的向量权重，BM25 权重为 1；0 关闭向量通道 |
| `search_cache_entries` | `32` | 进程内各检索缓存上限；0 关闭缓存 |
| `quotas` | 不限制 | 知识 / Episode 条数、单条与合计持久化字节、批量长度上限 |
| `persist_quota_policy` | `false` | 是否把运行时替换的配额策略持久化 |
| `workspace_admission_bytes` | `None` | 整个 workspace 可选的写前高水位门槛 |

所有逻辑时钟（`occurred_at`、`now`、`valid_from`、TTL 起算点等）都由宿主传入 `i64`；单位与系统时间无关，内核不定义一单位等于几秒。

**两类“上限”不是一回事**：

- `QuotaPolicy` 是知识与 Episode 记录的写侧账本，超限返回 `QuotaExceeded`。已有超限状态仍可读、检索和删除。
  运行时 `set_quota_policy` 只改当前句柄；启用 `persist_quota_policy` 后才写根目录 `quota_policy.json`。
- `workspace_admission_bytes` 在增长写前测量整个目录；达到门槛拒绝该入口，删除 / 清理 / 读取仍可用。它只检查入口，
  一次已经开始的写入、批备份或快照仍可能跨线，所以是准入闸门而非硬磁盘配额。CLI 用环境变量 `AGFM_WORKSPACE_ADMISSION_BYTES`。

`workspace_usage()`（CLI `usage`）统计整个目录的常规文件字节；`quota_usage()` 只统计知识 + Episode 的配额账本，两者不要混用。

## 3. 数据目录

```text
<workspace>/
├── meta.json                       # 格式与 schema_version；不要手工降级
├── .agfm.lock                      # 操作系统级独占锁；不要删除或替换
├── context_state.json              # 上下文窗口
├── access/                         # 命名空间、令牌摘要、审计；不含明文 secret
├── staging/ · archival/            # 过程流水与分类归档（JSONL）
├── snapshots/                      # 调用方 state + 可选上下文的精确快照
├── knowledge/                      # 每条知识一个 JSON；.agfm-passage-index 是派生缓存
├── episodes/                       # 每个 Episode 一个 JSON
├── graph/graph.json                # 整张概念关系图，原子替换
├── checkpoints/                    # manifest + 完整业务副本 + 分支注册表
├── workflow/                       # 决策审查、行为状态与迁移日志
├── quota_policy.json               # 仅启用持久化配额时存在
└── .agfm-*-tx/                     # 中断事务的恢复目录；由打开 / recover 处理，不要手删
```

官方访问入口是 `MemoryHub`。不要绕过锁直接编辑 live 文件；需要人工导出的副本请离线保存，不要放回目录冒充正常记录。
`doctor` 与 `status` 是只读诊断入口，不会帮你修文件。

## 4. 持久化与失败语义

- **整文件 JSON**：临时文件写完、同步、rename 替换。知识 / Episode 单条独立文件；概念图整图保存在一个文件中。
- **JSONL 追加（默认逐条同步）**：staging、archival、访问审计、行为迁移日志逐行追加并 flush。默认
  `sync_jsonl_writes=true`：数据写完后调用 `sync_data`，成功后追加才返回；`archival::append` 与 behavior 的日志
  同步失败会作为错误返回，访问审计仍是尽力写入、不会改变授权结果。因此成功返回的流水不依赖进程退出或稍后的
  OS 写回；断电不会仅仅因为当前小时还没滚动就删掉已经成功同步的记录。每小时文件只是分组和轮转边界，不是延迟
  保存一小时。仍没有全局 WAL：staging、context 等跨文件可能不一致，靠 `dedup_id` 重放收敛，归档的幂等不要
  依赖某条 marker。`sync_data` 不能防硬件 / 文件系统撒谎，Windows 上新建小时文件的目录项没有额外的目录 fsync；
  严格物理掉电证明仍需目标机器与存储栈试验。
- **显式退回纯 flush**：CLI `--no-sync-jsonl-writes`（环境变量 `AGFM_NO_SYNC_JSONL_WRITES=true`）或库
  `Config::with_sync_jsonl_writes(false)` 只执行 write + flush。进程崩溃通常仍保有 OS 页缓存，但真实掉电可能丢
  最后一个写回窗口内的记录；窗口由 OS 写回策略决定，不保证恰好一小时，也不应把它当成可靠存档。
- **追加失败不一定是“没发生”**：staging 已写完整行但 `sync_data` 报错时返回 I/O 错误并丢弃该句柄，不暗中截断
  （它可能已对读者可见）；下一次追加从文件实际行数恢复序号，因此调用方应按可能已写、用 `dedup_id` 对账，不能
  把错误当成事务回滚。低层 `append_json_lines*` 在写入 / 最终同步失败时会关闭 append 句柄，再用普通写句柄截断
  本次字节并同步；若截断或该同步也失败，返回组合错误且承认回滚不可靠。它只处理单文件，不是跨文件补偿。
- **单写者**：每 workspace 一个操作系统级排他锁，同时只能一个句柄写；读缓存和内存索引由写入 / 删除失效。没有多写者协调。
- **有限批事务**：`write_batch` 覆盖知识、Episode、图的写删，先把这些目录备份到 `.agfm-batch-tx`，失败回滚，重开按清单收尾。
  它不覆盖上下文、归档、快照、检查点、访问审计或其它层。
- **检查点恢复**：先验证副本 manifest 的大小与 SHA-256，再交换 live 业务路径并重建 Store；失败尝试回滚。
  `checkpoints/`、`access/`、`meta.json` 与锁不在副本内，所以恢复业务记忆不会恢复权限、配额策略或回滚到旧 schema。
- **清空**：`clear_all` 是带备份的全业务层 rename 事务，保留目录结构、schema、锁与访问控制；不是删除整个 workspace 目录。
- **poisoned**：恢复 / 清空 / 批事务的回滚本身失败时，句柄进入不可继续写入的隔离状态，`poisoned_reason()` 说明原因。
  读取、统计、体检仍可用于诊断。丢弃 hub 及旧会话后重新 `open`，让持久事务清单收尾；不要继续写或手工拼回文件。

不要承诺“任意进程崩溃零丢数据”。可靠的备份单位是关闭写者后的整个 workspace 副本，以及完整性受校验的全量检查点；
普通快照和检查点都是明文，不加密，且检查点可能包含已撤回 / 已归档历史。

## 5. 日常运维

### 备份与恢复

- **小状态回滚**：`snapshot` 保存调用方提供的 JSON state 与可选 context，不等于整套记忆备份。
- **业务记忆回滚 / 试分支**：`checkpoint` 保存 staging 到 Episode / 图 / 工作流等全部业务层的完整明文副本。创建检查点不改旧状态；
  恢复默认先保存当前状态，可指定新分支。检查点不是跨 workspace 迁移包，也不包含 `access/`。
- **灾难备份**：关闭所有 `MemoryHub` 后完整复制 workspace 目录并保护它。数据库备份类工具未必理解 rename 事务与锁，不在保证范围。
- **擦除后**：不要用旧备份 / 旧检查点恢复被擦除的目标。详见[0.11.0 擦除边界](release-notes-agfm-core-v0.11.0.md#4-定向硬擦除与残留报告)。

### 健康检查与恢复

```bash
agfm -w project_memory doctor       # 只读；发现损坏时退出码 2，写者占用时 busy
agfm -w project_memory stats
agfm -w project_memory usage --json
agfm -w project_memory recover      # 只对已初始化 workspace；修改数据并重建索引后重新体检
```

`doctor` 检查 JSON / JSONL 可解析性、schema、ID 与文件绑定、摘要、图端点与关系 ID、检查点副本哈希、权限注册表结构、
中断的恢复 / 清空 / 批事务等。它不判断事实真假或跨层语义是否一致。报告中的 `stale=true` 只表示事务残留超过告警阈值（默认约 1 小时），
诊断不会自动删除残留。`recover` 会获取锁、完成正常打开时支持的恢复并重新体检；不接受能力令牌。
staging、archival 与访问审计的 JSONL 完整性检查按行流式读取，不再先载入整份日志；单行（不含换行）最多校验 8 MiB。
超限的非空行只保留流式读取缓冲，被完整消费后报一条“未校验，不表示合法”的 issue，因此 `healthy=false`；这不是在声称该行
必然损坏，也不会静默跳过。超长纯空白行仍按空行忽略。普通 JSON、图／检查点等其它 doctor 检查不在这个逐行边界内。

## 6. 生命周期、维护与擦除

三种操作的目的不同：

| 操作 | 删除文件？ | 典型入口 | 说明 |
|---|---|---|---|
| 生命周期软归档 | 否 | `sweep_lifecycle(now, policy, apply)` / `lifecycle` | 重要度衰减或 TTL 到期改 status；可强化复活；先预览再 `--apply` |
| 确定性维护 | 否 | `run_maintenance(policy)` / `maintain --policy FILE` | 按顺序隔离失效派生、巩固 Episode、生命周期软归档；宿主调用，不是后台线程 |
| 定向硬擦除 | 是，可能整类 | `erase_knowledge(doc_id)` / `erase` | 不可逆；隐私优先超集清除并报告残留；不是日常清理工具 |

维护的步骤之间没有全局事务，失败后重试；先用临时目录验证策略。擦除可能删除无关但共享容器层的日志 / Episode / 图 / 检查点，
产品应先告知用户。`verified_clean=false` 表示仍有未知残留；CLI 返回退出码 3，不能当作完成。

Core 的擦除范围止于它管理的持久副本。若宿主模型（例如 Basalt）曾把秘密载入 KV／提示缓存，宿主必须先持闸；可选协作脚本
`scripts/erase-with-basalt.mjs` 会先确认只有一个 loaded 模型和调用方 `--i-own-engine` 所有权的自述，把待处理意图原子写到
workspace 外（默认 `<workspace>.agfm-host-erase.json`），再在 Core erase 后调用引擎 cache clear、unload 并确认 loaded=false；
`--reload` 还会确认 loaded=true。每阶段确认后才推进 intent；完成时不再删除文件，而是替换为不含目标 ID、模型名或引擎／CLI
路径细节的 `completed` 标记（只保留 workspace 初始化元数据）。首次部署或状态丢失后，宿主必须在确认引擎干净且无待处理擦除后显式运行 `--init-guard --workspace DIR`
（或同一显式 `--state-file`）。宿主流量闸必须在每个推理请求前运行 `--guard --workspace DIR`：只有已初始化、无 pending 且
文件可读才退出 0；**未初始化、pending、状态丢失、损坏或不可读都退出 2**，不能把它当观测日志继续发请求。待处理状态存在时
`--init-guard` 拒绝覆盖。未完成事务用 `--resume --workspace DIR` 恢复，它从最后确认阶段继续，并从 loaded 状态识别响应丢失但
操作已成功的 unload／reload；`--status` 只读查看。

单独 clear 不清活动 slot 与实时 checkpoints，实测仍会复用旧前缀，所以不要把 HTTP 200 的 clear 当作引擎已擦除。卸载／重载是
控制面操作，不是跨资源事务；中途失败要继续持闸、按报告重试。该脚本只保护接入 guard 的流量，不知道绕过闸门的客户端；默认状态
文件如果被删除，guard 会因缺少初始化证据失败关闭，不再视为从未有待处理操作；必须保护它的存储与备份，且显式重新初始化前
先确认不再有 pending 或引擎残留。Node 故障注入测试覆盖 clear 失败、unload／reload
响应丢失、reload 失败、Core 失败与状态损坏；它不声称已实测断电、目录元数据丢失或硬件清零。

Core 自己的擦除前置探测与末尾残留扫描同样不再整文件转码：每个普通文件流式读块，同时跟踪原文和 JSON 转义 ID 的跨块匹配。
因此单个大文件不会直接变成同等大小的堆分配；它仍被完整读取（除非提前命中），且擦除各阶段可能重复扫描同一文件，I/O 时间并未
被消除。读取／打开错误仍使擦除报告失败，不把不可读文件当作干净；字面字节匹配也不能发现被外部压缩、加密或重编码的副本。
未知常规文件或目录的**名称**命中目标 ID 同样列入 `residual_files`；命中目录会列入，其内部仍继续扫描。擦除不会擅自删除这些
未知导出；`verified_clean` 因名称残留而为 false。快照内嵌 `snapshot_id` 与文件名不一致时拒绝恢复／按内嵌 ID 删除并由 doctor
报告，避免把扫描命中的损坏快照误操作为另一个有效快照。

## 7. 测试与发布门禁

本仓库以 Windows `x86_64-pc-windows-msvc` 为主要开发 / 验证平台，MSRV 是 **Rust 1.85.1**；CI 同时验证 MSRV 与当前 stable。
本地较新 stable 的 clippy 通过不能代替 MSRV 门禁，发布前必须等发布提交的两条 CI 都成功。

```bash
cargo +1.85.1 fmt --all -- --check
cargo +1.85.1 clippy --workspace --all-targets --locked -- -D warnings
cargo +1.85.1 test --workspace --locked
cargo +1.85.1 run --example demo --locked
cargo +1.85.1 run --example memory_quality --locked -- --json
```

0.11.3 发布的验证结果为：当前 stable 与 Rust 1.85.1 MSRV 的 debug 均为 **49 个测试目标、335 项通过**，
当前 stable 的 release 同为 **49 个目标、335 项通过**；core 与两个可选子 crate 的单元 / 集成测试，以及嵌入真实
Markdown 的文档编译测试均包含在内。0.11.2 当版记录的 **49 个目标、330 项通过**、0.11.1 的 **48 个目标、311 项通过**与更早的
**297 项通过**保留在历史记录中。
文档代码块是编译契约，修改公开 API 时要同步文档。质量基准的指标含义见[0.11.0 发布说明](release-notes-agfm-core-v0.11.0.md#3-可重复的记忆质量基准)，
它和内存检索基准不属同一类：

```bash
cargo run --release --example retrieval_bench --locked -- [docs=2000] [queries=100] [top_k=10] [conflict_threshold=0.0]
```

`retrieval_bench` 用临时目录生成确定性合成语料，分别报告 BM25 / 向量 / hybrid 的查询延迟与写入耗时；它不是 CI 性能断言、生产 SLA
或真实语料 / 外部 embedding 的代表结果。旧版本开发记录中的绝对耗时不应直接拿来比较。C ABI 预览构建与使用见[FFI 说明](../protocol/ffi/README.md)。

**发布必须先得到用户明确指示（“发”）**；在此之前版本号、schema 与协议可以继续开发，但不得推送发布 tag、发布 crates.io 或创建 GitHub Release。
发布前至少核对版本号 / lockfile、全量测试与文档、迁移说明、协议与 FFI 版本声明，以及发布后远端 refs。

## 8. 安全与已知边界

- 保护域覆盖知识、Episode、概念图；staging、上下文、快照、决策、行为是宿主私有层。令牌是宿主签发的能力句柄，不是用户身份；
  全权 `MemoryHub` 不受令牌约束。没有静态加密、密钥轮换、速率限制或租户计费；目录中可能是完整对话与知识正文。
- 缺少服务端协调：单机、单写者、串行调用。不要跨进程共享目录，不要把 `doctor` 的 `busy` 当损坏。
- 检索是词面 + 哈希词袋向量或宿主提供的外部向量；没有 ANN，大语料性能需自测，外部嵌入模型的语义质量由宿主负责。
- 全量检查点成本与当前业务数据同量级；`write_batch` 会复制三个业务目录。十万级文档与高并发吞吐不是当前基准。
- 擦除不控制 workspace 之外的备份 / 导出 / 系统日志，Core 自身也不清除任意模型引擎内存；Basalt 可用独立的宿主协作脚本，
  其 durable intent／guard／resume、前提、失败语义与验证边界见第 6 节，不能推广为所有引擎保证。详见[发布说明的擦除限制](release-notes-agfm-core-v0.11.0.md#4-定向硬擦除与残留报告)。

发现不可解释的损坏时保留整个目录与日志，再运行 `doctor --json`；不要先让旧版本写回或手工改 schema。
