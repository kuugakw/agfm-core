# 更新记录

> 按时间倒序记录全部变化。最新已发布版本是 **0.11.3**（2027-01-02，crates.io / GitHub Release `agfm-core-v0.11.3`）。
> 发布状态与入口见 [文档索引](docs/README.md)；逐版用户说明见 `docs/release-notes-*.md`。

<a id="release-0113"></a>
## agfm-core 0.11.3 — 2027-01-02 · 安全与耐久性审计修复

> 已发布核心与随源码协议 crate 0.11.3；磁盘 schema 7、线协议 v10 与命令集不变，FFI 预览仍为独立版本 0.1.0。
> 这是 0.11.2 的安全、隐私、耐久性与发布文档修复，安装／升级／guard 初始化步骤见[0.11.3 发布说明](docs/release-notes-agfm-core-v0.11.3.md)。

- `MemorySession::render_evidence_for_model` 现在只解析令牌可读命名空间内的概念和关系。即使传入手工构造／反序列化的
  `EvidencePack`，隐藏命名空间的名称、关系类型、权重和备注也不会由渲染器读出；新增越权回归并保留合法命名空间渲染。
- `verified_clean` 的残留扫描同时检查未知文件名与目录名：名称命中目标 ID 即列入 `residual_files` 并使报告不干净，
  目录命中后仍继续扫描内部文件；不会删除未知导出。`context_entries_cleared` 改回真实上下文条目数，不再误填 token 数。
- 快照读取校验内嵌 `snapshot_id` 必须等于文件名派生 ID；不一致的快照拒绝恢复或按内嵌 ID 删除，`doctor` 明确报告。
  擦除不再可能因损坏／手工改名快照而删除另一个有效快照。
- `capability audit --limit` 改为流式保留最后 N 条有效事件，新增 `MemoryHub::access_audit_tail`；擦除统计审计事件数也逐行扫描，
  不再为输出有限条数或计数而把整个追加日志和全部事件载入内存。`access_audit()` 全量 API 保留。
- 受限会话新增可失败的 `try_list / try_list_episodes / try_list_concepts / try_list_relations`；CLI 与协议改用它们，
  过期／撤销后返回权限错误而非成功空表。旧的无 `try_` 列表保留兼容签名但文档明确失效时返回空表。
- doctor 遍历事务目录时传播目录项元数据／类型读取错误，不再用吞错的 `is_dir()` 把未检查事务跳过。
- Basalt 宿主 guard 改为显式初始化、失败关闭：新增 `--init-guard`，完成后把 pending 意图替换为不含目标 ID、模型名或
  引擎／CLI 路径细节的 `completed` 标记（只保留 workspace 初始化元数据）；缺失、未初始化、pending、损坏或不可读都阻止流量。
  `--init-guard` 不覆盖 pending，文档示例补齐必需的
  `--workspace`／`--state-file` 与脚本前提。此运维语义比 0.11.2 更严格，升级步骤见当前 OPERATIONS／USAGE。
- 清理已发布 CLI 功能仍标“未发布”的文案，补全受限协议 `recall_evidence` 文档；0.11.2 标签的 CI/门禁勘误保留在当版发布说明。
- 0.11.3 验证：Windows 本地 stable 与 Rust 1.85.1 MSRV 的严格 clippy、debug 全量均为 **49 个目标、335 项通过**，
  stable release 同样 335 项；宿主擦除 Node 测试现为 **9 项全部通过**，CI 改为 MSRV／stable 双矩阵。

## agfm-core 0.11.2 — 2026-12-31 · token 预算校准、宿主协作与有界扫描

> 已发布核心与随源码协议 crate 0.11.2；磁盘 schema 7、线协议 v10 与命令集不变，FFI 预览仍为独立版本 0.1.0。
> 用法、升级与边界见 [0.11.2 发布说明](docs/release-notes-agfm-core-v0.11.2.md)。

- 通过运行中的 Basalt-Ada Qwen4 与其真实 `/tokenize` 发现：旧 `estimate_tokens` 在 41 条真实模型 QA 语料上低估 26 条，
  合计估 631、实际 708；一条 69 字符的配置行估 17、实际 34，`--token-budget 22` 仍把它整条装入。旧公式把数字、JSON 标点、
  路径和符号统一按每 4 个 ASCII 字符一个 token 计算，技术文本会突破宿主预算。
- `util::estimate_tokens` 改为偏保守的分类估算，并按 Basalt 实测校准；同一语料估 1004、实际 708，不再低估，代价是默认预算更保守。
  已发布版本的估算数字与旧发布说明保留历史口径。新增 `MemoryHub::recall_evidence_with_token_counter` 与 `MemorySession`
  同名方法，允许 Rust 宿主逐条传入真实 tokenizer 计数并把错误原样传播。仅 Rust API 新增方法，不改变线协议、磁盘 schema 或 CLI。
- 新增 `scripts/basalt-local-gaps.mjs` 与两份原始报告，覆盖估算器、真实预算超支与同义改写反例。修复后 token 探针由
  “预算 22 接受需 34 token 的一条证据”变为“预算 22 不接收，需估 44”；同义改写仍是零候选、模型答“不知道”，
  而关键词对照与直接提供证据均答对；这是已披露的检索能力边界，不把估算修复写成语义检索修复。
- 同义缺口补了宿主侧的可选修复路径：`basalt-local-gaps.mjs` 让同一本地模型只根据问题生成正式同义词检索词，
  再把生成的词交给 Core。最后一次真实运行中，原先零候选的改写问题经扩展召回了正确事实（候选 2、入选 1），
  `hostExpansionRecoversParaphrase=true`。Core 不调用该模型，生成词只作为检索输入；qwen4 面对原始歧义改写仍可能拒答，
  这属于宿主选择扩展器和阅读模型的质量边界。报告同时记录了生成查询、是否看到事实、命中条目与最终回答，未声称向量检索。
- 图关联证据原先只带内部概念 ID，qwen4 拒答。新增 `MemoryHub::render_evidence_for_model`、`MemorySession` 同名方法和
  CLI `evidence --prompt`：只读地把路径显示为概念名称、真实存储方向、关系类型、权重与备注，并对标签转义；原 `EvidencePack`、
  JSON 和线协议 v10 的稳定 ID 不变。首次真实回读只有名称与权重时模型仍拒答，补入关系备注后才答对“HERMES-9 备用方案”；
  该失败回读推动备注进入正式渲染。展示文本不计入 `used_tokens`，不是完整安全提示，宿主仍须声明证据为数据并另留 token。
- 查询扩展从脚本手工选一路升级为 Core 的确定性融合：新增 `recall_evidence_with_query_variants`、`MemorySession` 同名方法
  和 CLI 可重复 `--query-variant QUERY`。保留原查询；每个不同变体独立按原 `top_k` 收集后按文档 / Episode 去重、取最高分，
  只执行一次原始预算的贪心装入；空变体报错、重复变体不增权。融合统计把各查询入选项总出现次数作为 `candidates_considered`，
  跨查询重复计入 `omitted_duplicates`，并保持省略计数与入选条数之和一致。仅 Rust / CLI，线协议 v10 不变；不调用模型。
- 新增宿主只读的原始历史回找 `MemoryHub::search_raw_history(query, limit)`、自由函数 `search_raw_history(workspace, query, limit)`
  与 CLI `history-search QUERY [--limit N]`：
  对 staging / archival 成功解析正文计算 BM25，返回文件／行号／原始去重 ID 引用、命中词项和损坏行报告；同 ID 优先引用归档，
  空 ID 不合并。搜索不写盘、不修复日志、不提炼知识、不自动重注；CLI 在打开 hub 前直接只读扫描，连打开时的尾部恢复也不触发。
  `MemorySession` 与能力令牌都不能使用，线协议 v10 不变。
- 原始历史扫描加默认硬预算：最多读取 32 MiB、检查 50,000 条非空历史行（有效、重复、损坏与 marker 都计入，损坏列表也随之
  有界）。新增 `RawHistorySearchOptions`、`search_raw_history_with_options` 及 `MemoryHub` 同名入口；CLI 增加
  `--max-scan-bytes` / `--max-records`。报告新增 `bytes_read / examined_lines / scan_complete / incomplete_reason`；预算截断时
  CLI 退出 2，命中仅是已扫描前缀，截开的半行不误报损坏。`limit` 仍只限制输出；不是持久索引，线协议不变。
- 多查询融合补上真实 tokenizer 计数：新增 `recall_evidence_with_query_variants_and_token_counter` 及 `MemorySession` 同名方法。
  每个不同查询仍独立取原 `top_k`，入选候选的 `token_estimate`、去重后的 `used_tokens` 与预算判定由宿主回调给出；同一正文
  跨最终候选组只计数一次，非空零值按 1 处理，被计数项回调错误终止整次回忆而不退回估算。CLI 与线协议 v10 不新增回调。
- 精确计数改为按需调用：单查询先评分、去重并检查 `top_k`，只为仍可能装入预算的候选调用宿主 tokenizer；融合的各变体收集
  改用本地占位计数，最终合并、排序、去掉 `top_k` 之外的候选后才调用。被最终 `top_k` 或同组重复排除的正文不再计数；超预算
  候选和同一正文的多个最终组仍按原契约计数／缓存一次，选择、省略统计与错误传播规则不变。新增两项调用次数回归测试。
- Core 擦除的标识探测改为 64 KiB 流式读取与跨块 KMP 匹配，同时覆盖原始 UTF-8 与 JSON 转义 ID；不再对每个普通文件 `fs::read`
  整份内容并再建一份有损解码字符串。单次打开内存不随文件大小线性增长，命中可提前停止；未命中仍完整读取，I/O 总量与多阶段
  重复扫描没有消失。新增两项单元测试覆盖逐字节分块、64 KiB 缓冲边界、转义形式和无关大文件。线协议与报告字段不变。
- `doctor` 的 staging／archival／访问审计 JSONL 校验改为流式逐行解析，单行（不含换行）超过 8 MiB 时不再保留该行，消费到
  行尾后明确报告“未校验，不表示合法”，令体检不健康；超长纯空白仍忽略。正常行支持任意读取块边界，坏行行号与归档类型检查
  保持不变。其它普通 JSON 与图／检查点诊断不等于已获同样的逐行内存边界；新增四项单元测试。
- 新增独立的 Basalt 宿主协作脚本 `scripts/erase-with-basalt.mjs` 与真实探针 `scripts/basalt-host-erase-probe.mjs`。只有显式
  `--i-own-engine`、暂停流量且唯一 loaded 模型才执行 Core erase → clear → unload → 可选 reload，并核对控制面 loaded 状态。
  破坏性动作前在 workspace 外持久写入意图，按已确认阶段推进；`--guard` 对 pending／损坏状态失败关闭，`--resume` 幂等恢复并
  识别响应丢失，完成后才删除意图。新增 `node --test tests/js/host-erase-intent.test.mjs` 的八项 mock 故障注入测试。
  实测单独 clear 仍复用活动前缀并答出合成秘密；确认 unload 后重载则 reused=0、答“不知道”，Core 文件无残留。`verified_clean`
  不因此扩展为引擎保证，双方不是一个事务；不是新协议或通用引擎能力。
- 估算变保守后复跑原有真实模型续聊验收：14 项全部通过，淘汰提前到第 9 轮（活动窗口从 340/360 降为 190/360），
  仍能从完整流水重注、清空并精确恢复；14 次模型调用、109 次独立 Core CLI 调用。更早淘汰说明默认预算会更少利用真实窗口，
  也再次说明宿主应按目标模型 tokenizer 计数。

## agfm-core 0.11.1 — 2026-12-30 · 证据信任下限、JSONL 逐条持久化与故障语义

> 已发布核心与随源码协议 crate 0.11.1；磁盘 schema 7、线协议 v10 与命令集不变，FFI 预览仍为独立版本 0.1.0。
> 用法、升级与边界见 [0.11.1 发布说明](docs/release-notes-agfm-core-v0.11.1.md)。

- 通过 Basalt-Ada 上的 Qwen4 2.000 bpw 做真实多轮证据答题时，默认 `recall_evidence` 会把低信任说法和高信任事实一起交给模型。
  模型通常能识别 trust 差异，但仍可能复述被否定的错误说法，甚至把未确认内容当成答案。
- `EvidenceOptions::min_trust(f64)` / CLI `evidence --min-trust N` 新增 `[0.0, 1.0]` 的候选信任下限，缺省 `0.0` 保持原行为。
  过滤先于评分、top-k、去重和预算，`1.0` 只保留已确认知识及其 passage / 图关联（并排除中性 Episode）；不改变派生关系或写入治理。
- CLI 新增可复现真实模型工具 `scripts/real-model-loop.mjs` 及自包含语料 `benchmarks/real-model-qa.json`；`--suite=dialogue` 还验证了
  写入事实 → 当前召回 → 显式取代 → 当前 / 历史时间点分别召回的三轮真实调用，每次不携带聊天历史。它不是 `cargo` 门禁或生产 SLA。
  线协议仍为 v10，没有增加该字段；此能力只在 Rust API / CLI 暴露，协议 crate 仍随核心源码提供。
- CLI 新增全局窗口覆盖 `--context-max-tokens` / `--context-eviction-ratio`（及 `AGFM_CONTEXT_MAX_TOKENS` /
  `AGFM_CONTEXT_EVICTION_RATIO`），仅对本次打开生效，默认值不变。新增 `scripts/real-model-continuation.mjs`：真实 qwen4 在 360 估算
  token 的窗口跑 24 次模型调用，覆盖自动淘汰、完整流水与归档留存、从流水取回旧发言、默认清空快照、精确恢复和重新打开后的续聊。
  实测全部 14 项检查通过；模型最大真实 prompt 719 tokens，加 96 输出仍远低于服务 32768 上限。此脚本是可复现观测，不是进程重启 /
  断电持久性或任意长期语义检索的保证。
- 新增 `scripts/real-model-features.mjs`，真实 qwen4 对另外五项宿主能力做了 **26 项检查（全部通过）**：冲突写入被 `needs_confirmation`
  拦截且确认后保留 `previous_text`；检查点回退到 `rollback` 分支后可答旧值，原 `main` 的较新值保留并可恢复；定向擦除后知识 / staging /
  context / Episode 副本和模型答案不再含暗号，外部未知副本被报告为非干净；图关联证据可召回非词面文档，但宿主须先把 Core 的节点 ID
  和关系解码成人名再交给模型，否则 qwen4 会因只看到内部 ID 而拒绝作答；活动 Episode 可被模型使用，撤回后默认证据不再召回而历史仍可查。
- 新增 `scripts/real-model-knowledge-maintenance.mjs`，真实 qwen4 再跑 **21 项检查（全部通过，14 次模型调用）**：1355 字文档全篇估算
  855 tokens 放不进 200 预算时，Core 只装入 100-token 的精确 passage，模型据它答出“十七天”；namespace 只授权 alpha 时证据和回答都
  不含 beta 秘密，无令牌对照能看到两者，越权与撤销后调用都被拒绝并留审计；TTL 预览不改状态，实际软归档后默认证据与模型都忘掉，
  `--include-archived` 仍可核对，reinforce 后恢复；完整维护一次完成失效派生隔离、活跃 Episode 巩固、过期知识软归档，重复运行
  created / quarantined / lifecycle archived 均为 0 且 revision 不变。也实测到撤回来源后、显式维护前派生知识仍会被默认证据使用，
  这是核心文档声明的显式治理边界，不是自动传播。
- 新增无模型 `scripts/host-capabilities-smoke.mjs`：真实 CLI 与磁盘验证 **17 项（全部通过）**，覆盖决策五条结构闸门与审计落盘、
  行为三态及转换日志、`AGFM_WORKSPACE_ADMISSION_BYTES` 写入门槛、doctor 健康与坏 JSONL 检测（退出码 2）、stats / usage 一致、
健康 workspace 的 recover。配额策略、批量原子性、线协议 / FFI 和失败注入仍由 `cargo test --workspace --locked` 的自动测试覆盖，
  本次没有把它们全部重写成真实模型脚本。
- 新增 `examples/crash_writer.rs` 与 `scripts/process-kill-recovery.mjs`，对运行中的持续批写入进程做 **24 次真实强制终止**
  （Windows `TerminateProcess` / Node SIGKILL），再以全新 CLI 进程 doctor → recover → doctor 并逐条核对：23 次留下批事务目录，
  其中 12 次恢复前 live knowledge 是不完整的 32 条批次之外的部分状态；恢复后 216/216 项检查通过，最终文档数全在 32 条批次边界，
  ID / 正文 / 元数据完整，23 个事务目录与 19 个强杀留下的临时文件全部清理，stats 与列表一致。**这不是实际断电**：OS 页缓存仍在；
  `write_atomic` 有文件 `sync_all` + rename，但 Windows 无父目录 fsync。采集该报告时 JSONL 追加默认不逐条 fsync；报告记录的是
  当时版本的进程崩溃恢复，不能追写成物理掉电持久性证明。
- 流水按小时轮转不等于整小时只在内存。针对性修改：`Config::sync_jsonl_writes` 新增并**默认 `true`**；staging 每追加一条在
  `write_all` + `flush` 后调用 `sync_data`，同步成功才返回并推进序号。归档（单条 / 批量）、行为迁移也用同步追加并传播错误；
  访问审计仍按原契约尽力写，尝试同步但失败不改变授权。新增 `util::append_json_lines_durable` 保留原 `append_json_lines` 的
  flush-only 低层语义；库可用 `.with_sync_jsonl_writes(false)`、CLI 可用 `--no-sync-jsonl-writes` /
  `AGFM_NO_SYNC_JSONL_WRITES=true` 显式退出逐条同步。小时文件格式、轮转和 `dedup_id` 不变，仍非跨文件事务或所有 Store 的 WAL。
  `sync_data` 防的是已确认记录的 OS / 设备缓存丢写，不防硬件 / 文件系统失信；Windows 新建小时文件的目录项没有额外目录 fsync，
  本次也没有真实断电仪可验证；这些边界写入 `DESIGN.md` / `OPERATIONS.md`，不把默认加强说成绝对硬件保证。
- 测试缺口审计（[`benchmarks/TEST_AUDIT.md`](benchmarks/TEST_AUDIT.md)）：补 FFI NULL / 非法 UTF-8 / 可选输出边界、
真实 CLI `cleanup` 归档幂等、父进程持有 `MemoryHub` 时另一 OS 进程被拒且释放后可写的测试。全套 **311 项**通过；同时明确
仍未验证真实断电和存储栈、真实磁盘满 / 内核级 I/O 故障 / 写入中途权限变化、Linux / macOS、C 内存安全工具、所有旧版本升级矩阵、
  百万级规模及跨磁盘 / 长期性能。未取得 LLVM 行 / 分支覆盖率工具，不报告百分比，也不以名称引用盘点替代执行覆盖。
- 继续补迁移 / 性能证据：新增 `tests/legacy_upgrade_matrix.rs`，分别移除 schema 3 / 4 / 6 当时不存在的层与字段，
  验证到 schema 7 后旧知识 / Episode 保留、缺省 `concepts` 和四个主张字段为空、可继续写并可重开、doctor 健康；结合已有
schema 1 / 2 / 5 夹具覆盖 1–6 的旧形状（没有跨历史二进制的完整升级矩阵）。release 模式同样 **48 个测试目标、311 项**
  通过。新增非门禁 `examples/jsonl_sync_bench.rs` 与 `benchmarks/results/jsonl-sync-cost.json`：Windows / Intel 临时目录
  release 5 轮交替，直接追加从 flush-only 5.345 ms / 187.1 次每秒变为 7.705 ms / 129.8 次每秒（延迟 1.44 倍），
  `stage_action` 为 5.785 → 7.513 ms（1.30 倍，包含两种模式共有的上下文原子同步）；复跑约 1.37 / 1.32 倍。仅本机观测，
  有抖动、非跨磁盘 SLA，也不是长期或百万级性能验证。
- **修复 Windows 追加最终同步失败后的回滚缺陷，并补失败语义测试**：底层 `append_json_lines*` 写完后最终同步报错时，
  旧实现试图在同一 append 句柄上 `set_len(start_len)`；Windows 上该句柄没有截断所需写权限，测试观察到未确认的整行
  仍在文件中且只返回“回滚失败”组合错误，注释所承诺的清理没有做到。现在先关闭 append 句柄，再用普通写句柄截断并
  `sync_all`，失败仍返回组合错误、成功才保留原完整行。新增私有 finalizer 注入单测（不改公开 API / 磁盘格式）验证旧行
  保留、失败行被移除、之后可继续同步追加；新增 staging 同步失败测试验证它**不**截断可能已完整的行、丢弃句柄、下次
  追加从实际两行后 index=2 继续且重开无坏行（调用方不能用错误假设未写，需按 `dedup_id` 对账）；另加 Windows 真实只读
  文件拒绝写入且内容不变、恢复权限后可写，以及 `AGFM_NO_SYNC_JSONL_WRITES=true` 的自动回归。debug / release 均
  **48 个目标、311 项**通过。真实 ENOSPC、内核 / 硬件同步错误与写入中途权限变化仍未验证。

## agfm-core 0.11.0 — 2026-12-29 · 主张时间、确定性维护、质量基准与定向擦除

> 已发布核心与随源码协议 crate 0.11.0，磁盘 schema 7，线协议 v10；FFI 预览仍为独立版本 0.1.0。
> 用法、边界与升级见 [0.11.0 发布说明](docs/release-notes-agfm-core-v0.11.0.md)。

### 本版重点

- **主张级时间语义**：`RememberRequest` / `KnowledgeDoc` 新增可选 `claim_key / valid_from / valid_until / supersedes`；
  `[valid_from, valid_until)` 左闭右开，取代链同命名空间、同规范化槽位、单链尾、仅前进，显式 supersedes 不修改旧文档；
  取代自新主张下界生效并永久遮蔽旧值，过期不复活。默认当前检索隐藏已被取代旧主张。
  `SearchOptions::as_of`、`EvidenceOptions::as_of`、CLI `--as-of` 与协议 v10 `as_of` 接入知识 / passage / 证据包；CLI / 协议 remember 可写时间元数据。
- **schema 7**：仅增加可省略字段；schema 6 自动升级，旧二进制拒绝更高版本以免丢字段。
- **确定性维护**：`MaintenancePolicy` / `MaintenanceReport`、`MemoryHub::run_maintenance` 由宿主显式周期调用，
  固定顺序隔离失效派生知识 → 显式 Episode 巩固 → 生命周期软归档。无后台线程 / 模型 / 硬删除 / 全局事务。
- 新增 `tests/temporal_claims.rs`、`tests/maintenance.rs` 与协议 v10 时间字段测试，覆盖有效区间、取代链、失败原子性、时间点证据包和维护幂等。
- **记忆质量基准**：`run_memory_quality_suite`、`MemoryQualityReport` 与 `examples/memory_quality.rs`；固定语料报告正确注入、
  故意遗漏、过时复用、更正后复发、噪声率与投毒排序越序。当前健康基线 4 正确 / 1 故意遗漏，过时 / 复发 / 越序均为 0，噪声 8/12 项。
- **定向知识硬擦除与残留报告**：`MemoryHub::erase_knowledge` / `ErasureReport` 删除活知识、脱去其它知识的证据引用，
  删除含目标 ID 的快照 / 全量检查点副本；含目标 ID 的 staging / archival / 访问审计 / 上下文 / Episode / 图 / workflow 日志
  保护性整类清除并逐项报告。末尾扫描 workspace 常规文件，`residual_files` 列出未知残留且 `verified_clean` 只有为空才成立。
  不控制 workspace 外备份 / 导出 / 系统日志，不伪称已清除残留。重启、原始文件扫描、未知残留与保护性 Episode 清除均有测试。
- **协议 v10 / CLI 收口**：新增宿主命令 `run_maintenance`、`erase_knowledge`、`claim_timeline`（共 28 个命令）；
  新增 `MemoryHub::claim_timeline` / `ClaimTimelineEntry`、`KnowledgeUpdate::clear_supersedes()`；擦除后续版本的 `supersedes`
  反向引用并报告数量。CLI 新增 `timeline` / `maintain --policy FILE` / `erase DOC_ID`；擦除不干净仍输出报告且退出码 3。
  同步更新协议、CLI、使用手册与发布说明。
- 发布候选 workspace 共 **297** 项测试通过；fmt / 严格 clippy 通过。
- **全量文档重构**：重写 README、使用手册、CLI 参考、运行与数据、设计说明与 0.11.0 发布说明，按当前任务和架构组织，不再按版本堆叠；
  删除 OS 路线图、共同底座对账和 0.8.0 开发过程稿（原文在 Git 历史）；新增贡献指南与示例说明；补齐各层导览、schema 7、维护 / 擦除 /
  质量边界与升级步骤。历史发布说明和 CHANGELOG 保留当时结果，仅修正失效链接。

### 边界

- 核心与协议 / CLI 的本轮能力已实现并测试；质量示例由 `--all-targets` 编译门禁覆盖，测试验证同一固定基准。
- 擦除无法支配 workspace 外副本；维护不是后台调度器、质量基准不是语义裁判。具体边界见 [0.11.0 发布说明](docs/release-notes-agfm-core-v0.11.0.md)。

## agfm-core 0.10.0 — 2026-12-29 · 派生记忆证据审计与显式隔离

0.9.0 之后的新能力版本；核心与随源码协议 crate 为 0.10.0，FFI 预览仍 0.1.0，磁盘 schema 仍 6（无新字段 / 无迁移）。
面向升级用户的说明见 [0.10.0 发布说明](docs/release-notes-agfm-core-v0.10.0.md)。

### 新增

- **只读派生证据审计**：`MemoryHub::audit_derived_memory() -> DerivedMemoryAudit`。扫描全部知识（含归档）的
  `Evidence{kind:"episode"}`，区分仍 Active、Retracted、Superseded（带 `superseded_by`）与 Missing；
  返回检查引用数、有效数及受影响的 `DerivedMemoryImpact`（文档 ID / 命名空间 / 分类 / 状态 / 去重排序的问题证据）。
  无 Episode 证据的知识不受影响；重复引用不重复报问题；审计不写盘、不改知识、不修改 Episode。
- **显式可重试隔离**：`MemoryHub::quarantine_invalid_derived_memory() -> Result<DerivedQuarantineReport>` 重新审计后，只把
  Active 且仍有失效 Episode 引用的知识软归档为 Archived；保留正文、完整证据、来源、verified、confidence、重要性等字段，
  只递增 revision 并追加 `derived_evidence_invalidated` 变更。`DerivedQuarantineReport { audit, quarantined, already_archived }`
  的 audit 为动作前快照；再次调用不重复写、不重复递增 revision。默认检索 / passage / 证据回忆排除隔离项，显式归档查询仍可见；
  `KnowledgeUpdate::activate()` 可恢复，但恢复不会修补失效证据，审计会继续命中。
- **公开类型**：`DerivedEvidenceState`、`DerivedEvidenceIssue`、`DerivedMemoryImpact`、`DerivedMemoryAudit`、
  `DerivedQuarantineReport`。不新增 Store、持久字段或后台自动传播；源头撤回 / 更正后由宿主显式审计与决定。
- **CLI 宿主命令**：`agfm derived audit` 只读预览、`agfm derived quarantine` 显式隔离；`--json` 输出对应报告，
  人类模式列出文档 / 失效状态 / 替代事件。二者带能力令牌会被拒绝。
- **协议 v9**：新增无参数 `audit_derived_memory`、`quarantine_invalid_derived_memory`，结果
  `derived_memory_audited { audit }` / `derived_memory_quarantined { report }`，共 25 个命令；v1–v8 请求拒绝。
  只对全权 `EngineMemory` 开放，`ScopedEngineMemory` 保持 `permission_denied`。C ABI 头文件 / Rust / ctypes 烟测同步 v9。

### 边界与验证

- 审计只验证证据引用状态，不证明正文真假；混合证据只要有任一失效引用即受影响，但完整证据链保留。缺失引用列为 Missing。
  `retract_episode` / `correct_episode` 不会隐式修改知识，也不级联删除。隔离逐文档原子写，无跨文档事务；中途失败可重试补齐。
- 新增 `tests/derived_memory.rs` 3 项、`tests/cli_derived.rs` 2 项与协议第 12 个集成测试，总计 **285** 项通过：
  62 单元、197 core 集成、10 core 文档、12 协议集成、2 协议文档、2 FFI 集成。fmt / clippy / workspace test 通过；
  FFI 真实 DLL ctypes 烟测报告 protocol_version=9。
- 使用手册新增第 16 节；协议 / CLI / 运行数据 / 设计 §3.20 与不变量 / OS 路线图 / 文档索引同步。
  主张级时间语义、自动巩固 / 遗忘与完整擦除语义仍是后续开放问题。

## agfm-core 0.9.0 — 2026-12-29 · 预算受限的跨层证据回忆与协议 v8

0.8.2 之后的新能力版本；核心与随源码协议 crate 为 0.9.0，FFI 预览仍 0.1.0，磁盘 schema 仍 6。
面向升级用户的说明见 [0.9.0 发布说明](docs/release-notes-agfm-core-v0.9.0.md)。

### 新增

- **只读 `recall_evidence`**：`MemoryHub` / `MemorySession` 原生 API 与协议 v8 命令；CLI 为 `agfm evidence`。
  `EvidenceOptions::new(token_budget)` 必填预算；返回 `EvidencePack`，每条 `EvidenceItem` 带 `EvidenceCitation / EvidenceScore /
  reasons / token_estimate`。图关联另有 `matched_concepts / graph_path`。所有类型从 `agfm_core` 根导出。
- **四路跨层候选**：知识整条按指定检索模式取候选；passage 独立走 BM25 固定窗口并保留原文 UTF-8 字节半开区间；
  Episode 只取 Active 完整摘要；图关联返回知识正文、命中概念与最佳路径。`include_passages / include_episodes / include_graph`
  可分别关闭，`candidate_limit` 控制每来源候选上限，`required_tags` 跨层 AND，`include_archived` 不影响 Active Episode 约束。
- **可解释归一化评分**：每来源除以本次最高原始分，五信号 `relevance / importance / trust / confidence / recency` 默认权重
  `0.65 / 0.15 / 0.10 / 0.05 / 0.05`，可替换并校验非负有限 / 和大于零；返回原始相关度、所有归一化信号与加权总分。
  信任 / 置信度缺省与 Episode 为中性 0.5；recency 仅在 now、半衰期、锚点同时存在时按逻辑时间计算。理由带来源与阈值标签。
- **确定性硬预算**：按总分、来源优先级、稳定 ID / 偏移 / 正文破平后贪心，代价为 `util::estimate_tokens(text)`，元数据不计。
  `used_tokens = Σ token_estimate <= token_budget`；同文档只取一个最佳粒度、同 Episode 只取一次；超大项跳过后可让小而可装的 passage
  或后续项入选。预算 / 条数 / 重复三类 omitted 计数互斥穷尽。不承诺背包最优，不悄悄截短正文，不改写知识或评分。
- **受限会话与协议**：`MemorySession::recall_evidence` 先复核会话有效与显式命名空间 read，未指定时四路都用可读集合且不报告 hidden；
  `ScopedEngineMemory` 开放同一只读命令。协议新增 `RecallEvidenceParams`、`op: "recall_evidence"`、
  `EngineReply::EvidenceRecalled { pack }`，**协议提升为 v8，共 23 个命令**；v1–v7 请求拒绝。C ABI 头文件 / Rust / ctypes 烟测同步 v8。
- **CLI**：`agfm evidence <query> --token-budget N`，带 --top-k / --candidate-limit / --namespace / --mode / --include-archived /
  --tag / --no-passages / --no-episodes / --no-graph / --graph-max-hops / --passage-chars / --passage-overlap / --now /
  --recency-half-life；`--json` 输出完整 EvidencePack，人类模式显示摘要、分数分解、引用、理由、路径与正文。此命令在令牌白名单内。

### 验证与文档

- 新增 `tests/evidence_recall.rs` 6 项、`tests/cli_evidence.rs` 2 项与协议第 11 个集成测试；总计 **279** 项通过：
  62 单元、192 core 集成、10 core 文档、11 协议集成、2 协议文档、2 FFI 集成。`cargo fmt --all --check`、clippy
  `--workspace --all-targets --locked -- -D warnings` 与 `cargo test --workspace --locked` 通过；Python ctypes 真实 DLL 烟测
  报告 protocol_version=8。
- 使用手册新增第 15 节（公式、默认值、引用、贪心与不保证）；协议 / CLI / 运行数据 / 设计 §3.19 与不变量 40 / OS 路线图 /
  文档索引同步。明确仍没有自动巩固、主张级时间语义、语义 chunk、模型重排或长期记忆质量基准。

## agfm-core 0.8.2 — 2026-12-28 · 协议 v7 与受限作用域错误边界

0.8.1 之后的兼容性与边界补丁；核心与随源码协议 crate 为 0.8.2，FFI 预览仍 0.1.0，磁盘 schema 仍 6。
面向升级用户的说明见 [0.8.2 发布说明](docs/release-notes-agfm-core-v0.8.2.md)。

### 修复

- **协议版本提升到 v7**：0.8.1 已让只持 `write` 的受限会话提交 `verified=true` / `provenance=user` /
  `source=user-confirmed` 从成功变为 `permission_denied`，却保留 `PROTOCOL_VERSION=6`，违反“命令语义变化必升协议版本”的契约。
  0.8.2 将当前协议设为 **v7**，不新增字段或命令；`agfm_protocol_version()` / 响应信封报告 7，v1–v6 请求明确拒绝。
  FFI 头文件 / smoke、协议测试和所有当前文档示例同步；核心 Rust 公开签名与磁盘格式不变。
- **隐藏命名空间名称 / 归属脱敏**：`MemorySession` 对范围外命名空间的 `PermissionDenied` 正文不再包含真实 namespace（审计仍保留）；
  全局唯一的文档 / Episode ID、`caused_by`、概念 ID / 关系端点若由隐藏命名空间占用，返回正文脱敏的 `permission_denied`
  而不是核心泄露归属的 `invalid_input`。覆盖单条写、强化 / 确认读取、Episode 记录 / 更正、图操作与 `write_batch` 的逐项预检，
  批次拒绝不留任何写入；令牌本就有权看到的另一命名空间仍保留正常 `InvalidInput` 诊断。
- **向量维度错误去标识化**：全局维度的 `InvalidInput` 只保留“请求维度”与通用冲突说明，不再拼接已有 `doc_id` 或现有维度，
  防止受限检索 / 写入 / 更新借错误文本探测隐藏文档。全局单向量空间限制不变。
- **poisoned 早退路径 fail-stop**：`MemorySession` 所有变更方法在查目标前先 `ensure_usable`；poisoned 后目标不存在的
  confirm / 更新 / 强化 / 删除 / Episode / 图变更也返回 poisoned `Io`，不再返回 `NotFound` 或成功的 `removed:false`。
- **批事务不再被自身备份触发的二次准入拒绝**：`write_batch` 只在复制备份之前检查一次 workspace 高水位，事务内的嵌套写到 Store
  不再重测同一入口门槛，因此入口已通过的单次批可跨线；`QuotaPolicy`、回滚 / 重载、批后下一次独立增长写的拒绝与纯删除批不变。
- **staging 补偿失败 poisoned**：`stage` 在上下文写失败后的 staging 回滚本身失败时进入 poisoned，返回包含两项失败原因的 `Io`，
  阻止继续变更；未进入上下文的流水行如实保留供检查 / 显式清理，重开不会自动猜测删除。普通回滚成功仍返回原上下文错误且不 poisoned。
- **文档复核修正**：清除 DESIGN 中“原生会话不逐条查过期”“严格信封互斥解析”等 0.8.0 残留，并写明 poisoned 早退、
  批备份准入与 staging 补偿的上述边界。

### 验证

- Windows + Rust 1.100.1：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` **270** 项通过：62 单元、184 项 core 集成、10 项协议集成、2 项 FFI 集成、12 项文档测试。
  另做 demo、FFI DLL 的 Python ctypes smoke、cargo package 与文档链接检查；CI 为 `windows-latest` + Rust 1.85.1。
- 新增 staging 补偿失败单元测试 1 项与批事务备份跨线、隐藏命名空间 / 向量错误脱敏的集成测试 2 项；扩展现有 poisoned 与协议
  作用域测试。0.8.0 / 0.8.1 的发布说明继续保留当时事实，其中 0.8.0 的历史缺口与 0.8.1 的 v6 选择由本版接替。

## agfm-core 0.8.1 — 2026-12-27 · 确认权、会话门禁与配额原子性修正

安全与一致性补丁；磁盘 schema 与线协议不变，协议 crate 随源码为 0.8.1（`publish = false`），FFI 预览仍 0.1.0。
面向升级用户的说明与影响见 [0.8.1 发布说明](docs/release-notes-agfm-core-v0.8.1.md)。

### 修复

- **确认权字段边界**：`MemorySession::remember` / `update_metadata` / `write_batch` 的 Remember 预检现在要求，
  写入 `verified=true`、`provenance=user` 或 `source=user-confirmed` 时除 `write` 外还须持目标命名空间的 `confirm`。
  仅 Write 不再能借请求字段绕过专用确认；普通未确认写入、元数据更新与 `write + confirm` 的明确声明仍可用；
  `ScopedEngineMemory` 复用同一会话检查，批次缺权在写盘前整批拒绝。
- **过期 / 撤销实时生效**：原生 `MemorySession` 每个读取与写入操作重新检查当前能力记录，不再只在创建时检查；
  过期或撤销后返回 `PermissionDenied` 并记拒绝审计，列表返回空。`ScopedEngineMemory` 的逐条检查保持一致。
- **会话与后台增长的门禁**：`MemorySession` 单条增长写、确认、更新、强化、Episode 撤回 / 更正与图写入先检查 poisoned 与
  workspace 高水位；删除仍可用，`write_batch` 继续经 `MemoryHub` 门禁。`clear_context` 默认自动快照在创建前受检，
  超限时不清上下文也不写快照；`clear_context(Some(false))` 仍可执行。`process_archival` / `archive_to_category` / 经归档的
  `full_cleanup` 受同一门槛，超限不会增长 archival。poisoned 前建立的旧会话也不能再绕过变更拒绝。
- **Episode 更正的配额原子性**：`correct_episode` 在首次写盘前按两份最终记录（替代事件 + 更新后的旧事件）预检单条与合计字节上限。
  配额拒绝不再留下只写入替代事件的半更正状态；预算恰好等于最终两份记录时仍成功，历史中断重试路径保留。
  磁盘 I/O 中断仍按幂等重试 / 恢复契约处理，不宣称跨文件的数据库事务。

### 文档

- 纳入 [0.8.0 之后的文档审计修正](docs/release-notes-agfm-core-v0.8.0.md)：schema 6 不兼容范围为 0.2.x–0.5.x，
  0.2.0 未单独发布、0.2.1 与 0.3.0–0.8.0 的实际发布关系、v6 的 `required_tags` / passage 字段、
  `ScopedEngineMemory` 的命令范围、协议解析容差、FFI NULL 语义、CLI 默认值与开发记录归档。
- 按本版实现更新 DESIGN 不变量、USAGE 的确认权 / 过期 / 高水位 / poisoned / 配额说明与测试计数；
  0.8.0 的历史缺口保留在其发布说明中，不再作为当前行为。

### 验证

- Windows + Rust 1.100.1：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` **267** 项通过：61 单元、182 项 core 集成、10 项协议集成、2 项 FFI 集成、12 项文档测试。
  新增 5 项公共 API 回归测试与 1 项 poisoned 会话单元测试；demo、FFI DLL 的 Python ctypes smoke、文档链接 / 锚点检查通过。
- CI：`windows-latest` + Rust 1.85.1。与 0.8.0 相比没有公开函数签名 / JSON 字段 / 存储格式变化；确认权与门禁行为按安全边界收紧。

## agfm-core 0.8.0 — 2026-12-27 · 资源有界、事务一致与检索增强

来源：路线图 0.8（游戏线有界状态 / 恢复隔离经验）以及 0.8 开发期间的检索、协议和 C ABI 增强。本版把原 `main`
预览的全部内容收口为正式发布；核心包版本 `0.7.0 → 0.8.0`，磁盘 schema 仍为 **6**。面向升级用户的总览见
[0.8.0 发布说明](docs/release-notes-agfm-core-v0.8.0.md)。
正式条目只保留最终状态；发布前 48 组逐项工程快照已从当前文档移除，原始记录保留在 Git 历史，不是当前版本说明。

### 本版重点

- **写侧资源边界**：知识 / Episode 的每命名空间计数、单条持久化字节、合计状态字节与批量长度上限；运行时调整 /
  查询、可选策略持久化；整个 workspace 的只读实际占用快照与高水位准入。它们是有限写侧治理，不是全局硬磁盘配额。
- **事务与恢复**：知识、Episode、概念关系图的 `write_batch` 原子写 / 删，`.agfm-batch-tx` 中断恢复，
  `MemorySession` 令牌作用域批处理，回滚 / 重建失败后的 poisoned 隔离补齐到 `close` 等变更入口。
- **检索与缓存**：知识 / Episode / passage / 图关联有界 LRU，`required_tags`，缓存 df / total_len 与 token / 向量
  postings，最稀有前缀冲突候选与内存索引；固定字符窗口 passage BM25（Rust API / `agfm passage` / `recall --passages`
  / 协议可选响应）、可显式激活并随知识写删自动维护的持久窗口词频索引，以及避免全量逐篇 cosine 的外部向量精确倒排。
- **诊断与运维**：数值 / URL / 开关 / 命名属性（`attribute`）结构化冲突诊断，`agfm recover`，doctor 的中断事务年龄与
  stale 阈值，`agfm usage`；可重复检索基准与万级默认阈值冒烟观测。
- **宿主边界**：协议从 v1 的 18 个命令扩到 v6 的 22 个命令，含 `ScopedEngineMemory`、概念图批处理、检索标签过滤与可选 passage 字段；`agfm-core-protocol` 0.8.0
  （`publish = false`）与 C ABI 预览 `agfm-core-ffi` 0.1.0 随核心 0.8.0 源码提供，不单独发布到 crates.io。
  C ABI 仍是预览，不是生产稳定 ABI 或安全沙箱。

### 兼容性与迁移

- **磁盘 schema 仍为 6**：0.7.0 的 schema 6 workspace 无需迁移，可直接由 0.8.0 打开；升级前仍建议备份。
  0.2.x–0.5.x 二进制不能读写 schema 6；0.6.0 起已声明 schema 6。
- 核心 Cargo 版本为 **0.8.0**。`0.2.1` 本身是已发布的历史版本；0.7.0 之后 `main` 曾继续使用这个号作为未发布的开发占位，
  那些后续提交不属于 0.2.1 发布包，本次以 0.8.0 正式收口。核心 crate 仍 `exclude = ["protocol"]`，
  发布到 crates.io 的只有 `agfm-core`；协议 / FFI crate 的 `publish = false` 与独立版本不变。
- **协议 v1–v5 请求被拒绝**：客户端必须发送 `protocol_version = 6`；相对 0.7.0 发布的 v1，新增批量写 / 删（含图）、
  `quota_exceeded`、配额读写与 workspace 占用观测；v6 同时为检索增加 `required_tags` 与可选 passage 字段 / 响应。
  Quota / workspace 观测不改变磁盘格式。
- 0.8.0 是 1.0 前的正式 minor：公开枚举（如 `StructuredConflictKind`）与结果 / 配置结构有增量字段或变体，依赖穷尽
  `match` 或结构体字面量的下游可能需要补分支 / 字段；builder 用法保持。保留的明确边界是：仍无硬配额预留 / 速率限制、
  语义分块 / 向量 chunk index、后台定时清理或投递告警、操作系统级安全沙箱与生产级 C ABI 承诺。

### 验证

- Windows + Rust 1.100.1：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo test --workspace --locked` **261** 项通过（已含 **12** 项文档测试，不另相加）；
  `cargo run --example demo --locked`、真实 DLL 的 Python ctypes smoke 与文档链接 / 锚点检查通过。
- CI 固定 `windows-latest` + Rust 1.85.1；macOS / Linux 未在本次发布验证。`cargo package -p agfm-core --locked`
  与发布包清单核对通过；协议与 FFI 仍在源码 workspace 中随 tag 提供。

---

## agfm-core 0.7.0 — 2026-12-27 · 版本化宿主协议

来源：游戏线 `bridge` 的 `EngineEnvelope` / 命令适配器经验在 core 的通用化（路线图 0.7）。
设计见 [`docs/DESIGN.md`](docs/DESIGN.md)，协议契约见 [`docs/PROTOCOL.md`](docs/PROTOCOL.md)。

### 新增

- 根 manifest 变为 workspace：新增独立成员 `protocol/`（包 `agfm-core-protocol` 0.1.0，`publish = false`），
  `default-members = [".", "protocol"]`；根包 `exclude = ["protocol"]` 隔离核心发布物。依赖方向只有
  `agfm-core-protocol → agfm-core`，核心不依赖、不导出协议包；没有第二套存储 / 业务校验。
- `agfm_core_protocol::PROTOCOL_VERSION = 1`；类型化 `EngineCommand`（18 个 `op`）、`EngineReply`、各 `*Params`，
  JSON `EngineEnvelope { protocol_version, ok, result?, error? }`、`EngineError { code: ErrorCode, message }`。
  `ErrorCode` 是稳定 snake_case：`io / json / config / invalid_input / locked / not_found / permission_denied /
  corrupt / unsupported_format` 映射自 `MemoryError`，协议另加 `invalid_command / unsupported_protocol_version /
  serialization / invalid_response`；`message` 不稳定。
- `EngineMemory` 安全 Rust 句柄：`open` / `open_with_config` 打开并独占 `MemoryHub`；`hub()` 只读访问；
  `execute(EngineCommand)` 类型化执行；`execute_json(&str) -> String` 线入口；`encode_command` 规范编码（加入顶层
  `protocol_version`）；`parse_envelope` 严格解包。方法需要 `&mut self`，没有内部线程安全 / 异步 / C ABI 承诺。
- v1 的 18 个命令覆盖宿主闭环：`status`、`stage`、`archive`、`remember`、`recall`、`get_knowledge`、`list_knowledge`、
  `confirm_knowledge`、`create_namespace`、`record_episode`、`search_episodes`、`context_add`、`context_clear`、
  `checkpoint_create`、`checkpoint_list`、`checkpoint_restore`、`checkpoint_branches`、`checkpoint_delete`。
  所有冲突闸门 / 命名空间 / 生命周期 / 检查点语义仍由核心执行，协议不偷偷确认、不复制规则；检查点仍不包含 `access/`。
- JSON 请求必须显式带整数 `protocol_version` + snake_case `op` + 按需的 `params`；缺失 / 非整数版本、坏 JSON、未知 op、
  缺少 / 错误类型参数 → `invalid_command`；版本不等 → `unsupported_protocol_version`（都在反序列化业务命令 / 执行前检查）。
  响应（包括错误响应）总回报当前版本且成功 / 失败字段互斥；`parse_envelope` 拒绝伪造 `ok:true`、版本不匹配、错误码无法解析等。
  `RememberResult.status = "needs_confirmation"` 与 `checkpoint_delete.deleted = false` 是成功业务结果，不是协议错误。

### 兼容性 / 迁移

- 不改变磁盘格式：`SCHEMA_VERSION` 仍为 **6**；核心包 Cargo 版本为 **0.7.0**；协议包 0.1.0 是独立包版本，
  且 `publish = false`（协议 crate 0.1.0 不单独发布到 crates.io；核心 0.7.0 发布物不包含 `protocol/`）。
- 根目录 `Cargo.toml` 新增 `[workspace]` / `members` / `default-members` / `resolver = "2"`；根 `cargo test` / clippy
  现在同时验证两个 workspace 成员。`Cargo.lock` 加入 `agfm-core-protocol`。
- 协议 v1 只镜像闭环所需子集；概念图 / 生命周期 / 决策 / 行为 / 普通快照 / Episode 更正撤回巩固 / 能力令牌 / doctor
  继续使用原生 Rust API 或 CLI。`EngineMemory` 是宿主全权入口，不含能力令牌作用域，**不是安全沙箱**。

### 验证

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、
  `cargo run --example demo --locked` 通过（Windows + Rust 1.100.1）。
- `cargo test --workspace --locked`：**206** 项（core 202 项 + 协议 crate 4 项集成测试；core 含 1 个文档测试）。
  协议测试 `protocol/tests/protocol.rs` 覆盖类型化与 JSON 入口、全链路写入 / 检索 / 上下文 / 检查点分支恢复 / 重开、
  坏请求与稳定错误码不产生部分写入、严格信封解析、规范编码与 workspace 锁归属。

## agfm-core 0.6.0 — 2026-12-27 · 全量记忆检查点与时间线分支

来源：游戏线 `checkpoint.rs` 的通用化（路线图 0.6）。设计见 [`docs/DESIGN.md`](docs/DESIGN.md)，
使用说明见 [`docs/USAGE.md`](docs/USAGE.md) 第 13 节，命令见 [`docs/CLI.md`](docs/CLI.md)。

### 新增

- `src/checkpoint.rs`（公开模块）：`MemoryCheckpoint`、`MemoryBranch`、`MemoryRestoreOptions`、`MemoryRestoreReport`、
  `MemoryCheckpointStore`；`lib.rs` 重新导出这些类型。
- 全量检查点包含 staging、archival、普通 snapshots、knowledge、episodes、graph、workflow/behaviors、
  workflow/reviews、workflow/transitions.log 与 `context_state.json`；**不包含** `checkpoints/` 自己、
  `access/` 保护域、`meta.json`、锁和 clear / restore 事务目录。每个检查点保存完整副本，不做增量去重或压缩。
- `checkpoints/<id>/manifest.json` 记录格式 / 版本 / `MemoryCheckpoint` 元数据与每个文件的相对路径、大小、
  SHA-256；非 UTF-8 路径保留原生编码。复制只允许固定业务路径的普通相对路径并拒绝符号链接逃逸。
- 分支注册表 `checkpoints/registry.json`：`active_branch`（默认 `main`）、`next_sequence`、各分支头与分叉起点。
  检查点记录所属分支、父检查点与全局序列；`MemoryRestoreOptions::branch(new)` 从目标状态创建并切换到尚不存在的新分支；
  `branch=None` 恢复目标所属分支并把该分支头设回目标；其它分支检查点保持不动。删除拒绝仍是分支头或父节点的 ID。
- `MemoryHub` API：`create_memory_checkpoint`、`list_memory_checkpoints`、`get_memory_checkpoint`、
  `list_memory_branches`、`current_memory_branch`、`delete_memory_checkpoint`、`restore_memory_checkpoint`。
  默认 `save_current=true` 先自动保存当前状态为 `before-restore-<目标名>`；`.save_current(false)` 关闭。
- 恢复事务（`.agfm-restore-tx`）：先校验 manifest 中每个文件的大小 / SHA-256，再备份旧 live、安装 incoming、
  在局部变量构建全部新 Store、写计划注册表与 `committed`，最后替换内存并清备份。普通失败回滚旧文件、旧注册表和原内存；
  回滚也失败时 `MemoryHub` 进入 poisoned（`poisoned_reason()`），所有变更 API 拒绝直到 drop 后重新 open。
  下次 open 会自动恢复 `preparing` 或清理 `committed` 事务；旧的 clear 事务恢复仍独立生效。
- `SCHEMA_VERSION` 5 → **6**；`meta.json` 打开旧 schema 自动升级到 6，0.6 之前的二进制拒绝打开 v6。
  `clear_all` 把 `checkpoints/` 纳入 rename 事务并在提交后重置为仅 `main` / 空头；
  `doctor` 新增 `memory_checkpoints` 层并检查 `.agfm-restore-tx` / `.agfm-clear-tx`；
  `HubStats` 新增 `memory_checkpoints / memory_branches / memory_branch`，`CleanupReport` 新增 `memory_checkpoints`。
- CLI 新增 `checkpoint create|list|restore|branches|delete`（`restore` 支持 `--branch` / `--no-save`）；
  作为宿主命令拒绝 `--token` / `AGFM_TOKEN`。CLI `stats` / `cleanup` 人类输出同步新增检查点摘要。
- `access/` 保护域不进入检查点：恢复不会回滚命名空间、能力令牌或审计；检查点不是安全配置的备份。

### 兼容性 / 迁移

- **磁盘 schema 5 → 6**：workspace 新增 `checkpoints/` 目录；旧业务文件形状不变，`open` 自动升级 meta。
  升级前备份整个 workspace，升级和回退都先关闭所有 `MemoryHub` 实例；0.6 之前的二进制不能打开 v6。
- 新增公开字段（`HubStats`、`CleanupReport`）会破坏下游的 struct literal 构造；builder 用法与已有方法不变。

### 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1）。
- `cargo test --locked`：**202** 项（51 单元 + 150 集成 + 1 文档）；本轮新增 13 项：
  `tests/memory_checkpoints.rs` 7 + `tests/cli_checkpoint.rs` 2 + `checkpoint` 单元 3 + `hub::poison_tests` 1。
- 覆盖全层恢复与索引重建、默认自动保护、分支切换 / 独立 / 删除保护、损坏副本与损坏 manifest、
  schema 5→6、prepare / committed 中断事务恢复、非 UTF-8 manifest 路径、poisoned hub 与 CLI 端到端。

## agfm-core 0.5.0 — 2026-12-27 · 概念关系图

来源：游戏线 `graph.rs` 与插件关系图经验的通用化（路线图 0.5）。设计见 [`docs/DESIGN.md`](docs/DESIGN.md)。
早期内部路线图已从当前文档移除，来源记录保留在 Git 历史。

### 新增

- `src/graph.rs`：概念节点 + 有类型 / 权重的有向关系 + 有界多跳联想。
  - `Concept { concept_id, namespace, name, aliases, description, created_at, updated_at }`；
    `ConceptRequest::new(concept_id, name)` + `.namespace / alias(es) / description`；
    `GraphStore::upsert_concept` 保留 `created_at`、完整替换 name / aliases / description；别名按规范化文本去重（丢弃空别名），描述 trim 后空 → `None`；
    同一 `concept_id` 全 workspace 唯一，已属于其它命名空间时 `InvalidInput`（不能跨命名空间复用 / 移动）；
  - `Relation { relation_id, namespace, from, to, kind, weight, note, created_at, updated_at }`；
    `RelationRequest::new(from, to, kind)` + `.weight / note`（默认权重 1.0）；
    `relate` 要求两端概念已存在且在同一命名空间、非自环、kind 非空、weight 有限且在 `(0, 1]`；
    同一 `(from, kind, to)` 再次提交是更新 weight / note（保留 `relation_id` 与 `created_at`）；
    `relation_id = rel_<sha256(namespace, from, kind, to)[..24]>`；方向不同 / kind 不同是另一条边；
  - `remove_concept(concept_id)` 级联删除所有引用它的关系，删除不存在的概念返回 `false`；知识文档上的字符串引用保持不变（变为不可达）；
    `unrelate(relation_id)` 只删关系、返回是否存在；
  - 持久化 `graph/graph.json`：`{ format: "agfm-concept-graph", version: 1, concepts: {...}, relations: {...} }`，单文件原子写；
    写入 / 删除先克隆状态、写盘成功后才替换内存；结构损坏、格式 / 版本不匹配、键与内嵌 ID / 派生 relation_id 不一致、
    关系端点不存在 / 命名空间不一致时 `open` 返回 `Corrupt`（fail-closed）；`doctor` 的 `graph` 层只读报告同一套校验；
  - `GraphStore::{get_concept, list_concepts(namespace), relate, unrelate, get_relation, list_relations(namespace),
    concept_count, relation_count, namespace_stats}`。
- `AssociationOptions`（`Default` + 链式 builder）：`max_hops`（默认 2，1..=8）、`top_k`（默认 10，>0）、
  `hop_decay`（默认 0.5，`(0,1]`）、`min_score`（默认 0.05，`[0,1]`）、`relation_kinds`（只允许这些 kind 参与遍历，空 = 全部）、
  `seeds`（显式种子概念 ID）、`namespace`（只在单个命名空间内联想，概念与最终知识都受限）、`include_archived`（最终知识是否含 Archived，默认 false）。
  `validate()` 校验全部参数，失败 `InvalidInput` 且不遍历。
- 有界多跳联想（`GraphStore::associate` / `associate_scoped`，`MemoryHub::associate`）：
  - 文本种子：概念名 / 概念 ID / 别名 / 描述与查询规范化后完全相等 = 1.0；查询包含长度 ≥2 的词（term） = 0.9；
    查询 token 全在词 token 内 = 0.75；显式种子固定 1.0，可与文本种子同时使用；不存在的种子 → `NotFound`；
  - 遍历：边按**双向**走（方向保留在 `Relation.from/to` 中供解释）；每条边 `score ×= weight × hop_decay`；低于 `min_score` 的路径剪枝；
    同一节点保留最高分路径；最多 `max_hops` 跳；`relation_kinds` 过滤遍历但不遮蔽种子本身；
  - `ConceptHit { concept, score, hops, path: Vec<String> }`（种子 hops=0、path=[seed]；分数四舍五入到 4 位，按分数降序、概念 ID 升序）；
    `GraphAssociation { query, seed_concepts, concepts }`；
  - `associate_scoped(..., readable: Option<&BTreeSet<String>>)`：只有可读命名空间里的概念 / 关系能成为种子 / 路径节点；
    范围外显式种子与不存在同样返回 `NotFound`，不泄露存在性。
- 知识引用概念：`KnowledgeDoc.concepts: Vec<String>`（`#[serde(default, skip_serializing_if = "Vec::is_empty")]`）；
  `RememberRequest.concept / concepts`、`KnowledgeUpdate.concepts / clear_concepts`（完整替换，空集合清空）。
  `remember` 新写入按 `clean_tags` 规范化；确认覆盖按完整写入语义重置 concepts（与 tags 相同）；`unchanged` 的元数据补丁走 `KnowledgeUpdate`。
  未知概念 / 其它命名空间概念的引用可以保存在文档里，但不参与联想（关联时只匹配与文档**同命名空间**且已到达的概念）。
- `MemoryHub::associate(query, &options) -> AssociationResult`：
  - 最终知识过滤：`options.namespace`（如设置）/ 生命周期 `include_archived`（默认只要 Active）/ （会话层）令牌可读命名空间；
  - 每条知识的分数 = 它引用且已到达的同命名空间概念的最高路径分；`matched_concepts` 按分数降序、ID 升序；
    知识按分数降序、doc_id 升序，最后截断到 `top_k`；
  - `AssociatedKnowledge { doc, score, matched_concepts }`；
    `AssociationResult { query, seed_concepts, concepts, knowledge }`。
- `MemoryHub` 包装：`upsert_concept / get_concept / list_concepts / remove_concept / relate / unrelate / get_relation /
  list_relations / concept_count / relation_count / concept_stats / associate`；`HubStats` 新增 `concepts`、`relations`、`concepts_by_namespace`；
  `clear_all` 的 `CLEAR_TARGETS` 加入 `graph` 并在提交后清空 / 重建目录；schema 升到 **5**。
- 访问控制扩展到概念图：`MemorySession::{upsert_concept, get_concept, list_concepts, remove_concept, relate, unrelate,
  get_relation, list_relations, associate}`；按概念 / 关系自身的 `namespace` 检查 `read` / `write`（`relate` 需起点的写权并拒绝跨命名空间端点）；
  `list_*` 静默过滤到可读命名空间；`get_*` 越权 `PermissionDenied`；受限 `associate` 只在可读命名空间内播种 / 遍历并只返回可读命名空间的最终知识，
  不提供隐藏命中计数（与 `search` / `search_episodes` 的 `hidden` 不同，关联结果不包含未授权内容也不列其数量）。
- CLI：`agfm graph concept upsert <id> <name> [--namespace NS] [--alias A]... [--description D]`、
  `graph concept get <id>` / `list [--namespace NS]` / `remove <id>`；
  `graph relation add <from> <to> --kind K [--weight W] [--note N]`、`graph relation get <relation_id>` / `list [--namespace NS]` / `remove <relation_id>`；
  `graph associate <query> [--top-k N] [--max-hops N] [--hop-decay F] [--min-score F] [--seed ID]...
  [--relation-kind K]... [--namespace NS] [--include-archived]`；
  `remember ... --concept ID`、`knowledge update <doc_id> --concept ID... / --clear-concepts`。
  全局 `--token` 现在也适用于 `graph` 命令（走 `MemorySession`）；`stats` 人类输出列出概念 / 关系数量。
- doctor：新增 `graph` 层（概念键 / namespaced 名称、规范 relation_id、权重、端点存在与同命名空间检查）；只读。

### 兼容性 / 迁移

- **磁盘 schema 4 → 5**：`SCHEMA_VERSION = 5`，新增 `graph/` 目录与知识文档的 `concepts` 字段。旧 workspace 打开自动升级 meta；
  0.4 之前的二进制会拒绝 v5，避免忽略图或丢失知识的概念引用。`clear_all` 现在也清空 `graph/`。
- `KnowledgeDoc` 新增默认空字段，旧知识 JSON 无需迁移；`RememberRequest` / `KnowledgeUpdate` 新增字段（builder 用法，旧 struct literal 需补 `concepts`）。

### 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过。
- `cargo test`：**189** 项（47 单元 + 141 集成 + 1 文档）；本轮新增 9 项：`tests/graph.rs` 7 + `tests/cli_graph.rs` 2。

---

## agfm-core 0.4.0 — 2026-12-27 · 通用事件记忆

来源：游戏线 `episode.rs` / `caused_by` / `participant_roles` / `consolidation.rs` 的通用化（路线图 0.4）。
设计见 [`docs/DESIGN.md`](docs/DESIGN.md)；早期内部路线图已从当前文档移除，来源记录保留在 Git 历史。

### 新增

- `src/episode.rs`：通用 `Episode { episode_id, namespace, occurred_at, summary, kind, participants,
  participant_roles, caused_by, location, importance, tags, source, details, status, status_reason,
  status_changed_at, superseded_by, supersedes, revision, recorded_at }`。
  - `occurred_at: i64` 是宿主定义的逻辑时钟刻度（不是 `game_time`）；`recorded_at` 仍是实际保存的 RFC 3339 时间；
  - `namespace` 就是 core 的命名空间（与知识共用保护域与过滤），不再是普通的 `scope` 标签；
  - `EpisodeRole { Actor, Patient, Target, Beneficiary, Witness }`（含 `FromStr` / `Display`）与
    `EpisodeParticipantRole { participant, role }`；角色指派者自动并入 `participants`；
  - `EpisodeRequest::new(occurred_at, summary)` + `.episode_id / namespace / kind / participant(s) / role /
    caused_by / location / importance / tag(s) / source / details`；
  - 规范化：摘要 / kind 非空、`importance` 1..=5、参与者 / 角色 / 标签 / 因果引用不得为空；
    参与者与标签按规范化文本去重，角色指派按 (participant, role) 去重；`caused_by` 只能引用**同命名空间里已存在**的事件，不能引用自己；
  - 只追加：`episode_id` 已存在返回 `InvalidInput`，绝不覆盖；自动 ID 为 `ep_<16hex>`；
    `episodes/<hashed_stem(episode_id, "episode")>.json`，逐条原子写盘、内存索引增量维护。
- `EpisodeStore`：`record / get / list / search / search_scoped / retract / correct / remove /
  namespace_stats / reset_after_clear`；加载时 JSON 损坏、ID 与文件名不匹配、重复 ID 的路径进入
  `protected_paths`，永不覆盖（`remove` 也拒绝只删受保护路径）。
- `EpisodeStatus { Active, Retracted, Superseded }`：
  - `retract_episode(id, reason, at) -> EpisodeCorrection`：原文 / 参与方式全部保留，只追加
    `status=retracted, status_reason, status_changed_at, revision+=1`；重复撤回相同原因幂等（不改写第一次的审计时间），
    不能把已撤回改成别的原因、不能撤回已更正的旧事件；
  - `correct_episode(id, replacement: EpisodeRequest, reason, at) -> EpisodeCorrection`：记录新事件
    （`supersedes = Some(旧 ID)`），旧事件 `status=superseded`、`superseded_by = Some(新 ID)`、`status_reason / status_changed_at / revision+1`，旧原文不覆盖；
    替代事件强制落在旧事件的命名空间；旧事件必须是 Active；可以继续更正替代事件形成链式历史；
    相同参数重试幂等（含上次只写了一半的窗口：先找内容相同、`supersedes` 指向旧事件的替代事件再完成旧事件标记）；
  - `EpisodeCorrection { episode_id, superseded_by: Option<String>, reason, at }` 是撤回 / 更正的审计结果。
- `EpisodeSearchOptions`（全部条件 AND）：`top_k`（默认 10）、`namespace`、`participants`（全部出席）、
  `participant_roles`（全部匹配）、`location`、`kind`、`from_occurred_at / to_occurred_at`（闭区间）、
  `min_importance`、`include_withdrawn`。`EpisodeHit { episode, score, snippet }`。
  - 空查询是浏览：按 `occurred_at` 倒序，其次 importance / recorded_at / ID；非空查询做词面 BM25
    （摘要、kind、参与者、地点、标签），只在同一查询内可比；
  - 默认只返回 Active；`include_withdrawn(true)` 才纳入已撤回 / 已更正的旧事件；`get / list` 始终包含旧事件；
  - `search_scoped(query, options, readable)` 返回 `EpisodeSearchOutcome { hits, hidden }`：
    `hidden` 是未授权命名空间里本应命中的数量（截断前统计，只给数量不泄露正文）。
- `MemoryHub` 包装：`record_episode / get_episode / list_episodes / search_episodes / retract_episode /
  correct_episode / remove_episode / episode_count / episode_stats`；`HubStats` 新增 `episodes` 与
  `episodes_by_namespace`；`clear_all` 的 `CLEAR_TARGETS` 加入 `episodes` 并在提交后重置（空目录保留）；
  schema 升到 **4**，旧 workspace 打开自动升级 meta。
- 访问控制扩展到 Episode：`MemorySession::record_episode / get_episode / list_episodes / search_episodes /
  retract_episode / correct_episode / remove_episode`，按事件自身的 `namespace` 检查 `read` / `write`；
  只读令牌不能写 / 撤回 / 更正 / 删除；`search_episodes` 返回带 `hidden` 的 `EpisodeSearchOutcome`。
- `src/consolidation.rs`：`ConsolidationPolicy { min_importance（默认 4）, category, namespace: Option<String>,
  episode_kinds, from_occurred_at, to_occurred_at, max_items（默认 20） }` + `new(category)` + 链式 builder + `validate()`；
  `ConsolidationOutcome { Created, LinkedExisting, Updated, NeedsConfirmation }`、
  `ConsolidationItem { episode_id, outcome, doc_id, similarity, conflict_reason }`、
  `ConsolidationReport { scanned_episodes, skipped_withdrawn, skipped_by_policy, already_linked, deferred_by_limit,
  created, linked_existing, updated, needs_confirmation, items }`。
- `MemoryHub::remember_from_episode(episode_id, RememberRequest)`：要求请求与事件同命名空间、事件仍 Active；
  把 `Evidence { kind: "episode", reference: episode_id, at: Some(recorded_at) }` 放入请求证据；
  走既有 `remember` 冲突 / 确认规则；`Unchanged` 且缺证据时通过 `KnowledgeUpdate::evidence` 补齐；
  按 `kind + reference` 幂等（不重复追加同一条证据）。
- `MemoryHub::consolidate_episodes(&policy)`：显式把重要 Active Episode 摘要**原样**巩固为知识（不调用 LLM、不自动生成新事实）：
  - 只处理 Active；已撤回 / 已更正的一律跳过并计入 `skipped_withdrawn`；
  - 按 `min_importance / namespace / kind / 发生时间` 过滤；`max_items` 只限制本次未关联的尝试条数；
  - 知识 namespace 永远等于来源事件的 namespace，`source = "episode:<id>"`，`importance = episode.importance`，
    tags 沿用，`last_reinforced_at` 保持 `None`（不伪造知识生命周期锚点）；
  - 已有关联（任意知识以 `kind=episode` 引用它）计入 `already_linked` 不再尝试；
    相同正文复用既有知识并补证据（`linked_existing`）；相似 / 冲突只报告 `needs_confirmation`，不自动确认、不改已有知识、
    不写证据；证据链就是幂等账本，重复调用 / 重启后不重复创建。
- CLI：`agfm episode record|get|list|search|retract|correct|remove|consolidate`。
  - `record <summary> --occurred-at N [--episode-id ID] [--namespace NS] [--kind K] [--participant P]...
    [--role P:ROLE]... [--caused-by ID]... [--location L] [--importance 1..5] [--tag T]... [--source S] [--details JSON]`；
  - `search <query> [--top-k N] [--namespace NS] [--kind K] [--participant P]... [--role P:ROLE]... [--location L]
    [--from N] [--to N] [--min-importance N] [--include-withdrawn]`（空 query 为浏览；带令牌的 `--json` 输出 `{hits, hidden}`）；
  - `retract <id> --reason R --at N`、`correct <id> [--new-id ID] --reason R --at N <summary> --occurred-at N ...`
    （更正用与 record 相同的事件字段）、`get <id>`、`list [--namespace NS]`、`remove <id>`；
  - `consolidate --category C [--min-importance N] [--namespace NS] [--kind K]... [--from N] [--to N] [--max-items N]`；
  - 全局 `--token` 现在也适用于 episode 的读写（走 `MemorySession`，按事件命名空间授权）；
    `episode consolidate` 是宿主批量命令，带令牌直接拒绝；`lifecycle` 仍是宿主命令。
- doctor：新增 `episodes` 层，检查 `episode_id` 非空 / 与文件名一致 / 不重复，并报告越界 `importance` 与非法 `namespace`（只读）。

### 兼容性 / 迁移

- **磁盘 schema 3 → 4**：`SCHEMA_VERSION = 4`，新增 `episodes/` 目录。旧 schema 打开时自动升级 meta；
  0.2.x / 0.3.x 二进制会因 `schema_version > 自身` 拒绝打开，避免旧版本忽略新目录或新字段。
  `clear_all` 现在也清空 `episodes/`（命名空间 / 能力令牌仍保留）。
- `HubStats` 与 `ConsolidationReport` 等新增公开结构字段；`SearchOutcome` / 知识 API 不变。

### 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1）。
- `cargo test`：**180** 项（47 单元 + 132 集成 + 1 文档）；本轮新增 13 项：`tests/episode.rs` 11 + `tests/cli_episode.rs` 2。

---

## agfm-core 0.3.0 — 2026-12-27 · 生命周期与回收

来源：游戏线 `lifecycle` + 插件的重要度 / TTL（路线图 0.3）。设计见 [`docs/DESIGN.md`](docs/DESIGN.md)；
早期内部路线图已从当前文档移除，来源记录保留在 Git 历史。

### 新增

- `src/lifecycle.rs`：`LifecycleStatus { Active, Archived }`、`LifecyclePolicy { stale_after, archive_at_or_below, archive_expired }`
  （`new(stale_after)` 默认 `archive_at_or_below = 1`、`archive_expired = true`，`validate()`）、
  `LifecycleArchiveReason { TtlExpired, Decayed }`、`LifecycleArchivedItem { doc_id, namespace, reason, effective_importance, decay_steps }`、
  `LifecycleReport { now, applied, archived, skipped_pinned, active, archived_total }`、`validate_importance` / `validate_ttl` 与
  `MIN/DEFAULT/MAX_MEMORY_IMPORTANCE`（1/3/5）。库入口 `agfm_core::lifecycle` 与顶层 re-export。
- `KnowledgeDoc` 新字段（全部有 serde 缺省，旧文档读为默认值）：`importance: u8`（1..=5，默认 3）、`pinned: bool`、
  `status: LifecycleStatus`、`reinforcement_count: u32`、`last_reinforced_at: Option<i64>`（衰减 / TTL 的唯一锚点，无锚点不衰减、TTL 不生效）、
  `ttl: Option<i64>`（逻辑时钟单位、必须 > 0；`anchor + ttl <= now` 到期，每次强化续期）。
  `KnowledgeDoc::is_active / effective_importance_at / ttl_expired_at`。
- `RememberRequest::importance / pinned / ttl / last_reinforced_at`（非法 importance / ttl → `InvalidInput`；`remember` 是完整写入请求：
  确认覆盖按请求写回生命周期字段、重置强化计数、锚点并复活为 Active；同文 `Unchanged` 不复活，请用 reinforce）。
- `KnowledgeUpdate::importance / pinned / archive() / activate() / ttl / clear_ttl`：手动软归档对 pinned 也生效；无变化不涨 revision。
- `KnowledgeStore::reinforce` / `MemoryHub::reinforce_knowledge(doc_id, now)`：重要度 +1（封顶 5）、`reinforcement_count +1`、
  `last_reinforced_at = now`、`status = Active`、`revision +1`、`changes += "reinforced"`；`now` 早于原锚点 → `InvalidInput` 且不改状态。
- `MemorySession::reinforce(doc_id, now)`：按**文档所在命名空间**要求 `write`（read / confirm 不够）；越权 `PermissionDenied` + denied 审计，
  反馈只落文档自身（不跨命名空间记账）。
- `KnowledgeStore::sweep_lifecycle(now, &policy, apply)` / `MemoryHub::sweep_lifecycle`：按显式逻辑时钟 `now` 预览 / 应用回收：
  - `steps = floor((now - last_reinforced_at) / stale_after)`（无锚点 / `now <= anchor` → 0），`effective = max(1, importance - steps)`（不回写原字段）；
    `archive_at_or_below > 0 && steps > 0 && effective <= 阈值` → `Decayed`；`0` 关闭衰减归档；
  - `archive_expired` 且 TTL 到期 → `TtlExpired`；`archive_expired(false)` 不按 TTL 归档；
  - `pinned` 的 Active 跳过自动归档（计入 `skipped_pinned`）；已 Archived 的不重复处理；
  - `apply=false` 只读预览（不改盘 / 内存）；`apply=true` 逐条原子写盘：只改 `status / revision / updated_at / changes`
    （`lifecycle_decayed` / `lifecycle_expired`），不删除文件、不改正文 / 向量 / 原 `importance`；中途失败已归档的保持归档，重试只处理剩余候选（幂等）。
- `SearchOptions::include_archived(bool)`（默认 false）/ `SearchHit` 新增 `importance / pinned / status`：默认检索跳过 Archived，
  `include_archived(true)` 可查；`get / list / knowledge_stats / list_namespaces` 仍包含归档；归档仍参与同命名空间 + 同分类冲突闸门。
- CLI：`agfm lifecycle <now> --stale-after N [--archive-at-or-below 0..5] [--keep-expired] [--apply]`（默认只预览；支持 `--json`）；
  `agfm knowledge reinforce <doc_id> --now N`（带令牌走受限会话）；`recall --include-archived`；
  `remember --importance / --pinned / --ttl / --last-reinforced-at`；`knowledge update --importance / --pinned / --archive / --activate / --ttl / --clear-ttl`；
  `knowledge list` 显示 `imp= / pinned / status=`；`lifecycle` 是宿主命令，不接受 `--token`。
- doctor：知识层新增报告越界 `importance`（不在 1..=5）与非正 `ttl`（不会生效）；只读、不自动改写。

### 兼容性 / 迁移

- **磁盘 schema 2 → 3**：`SCHEMA_VERSION = 3`。新生命周期字段均有缺省，旧 v1 / v2 文档读取后为
  `importance=3 / pinned=false / status=active / reinforcement_count=0 / last_reinforced_at=None / ttl=None`；打开旧 workspace 时 meta 自动升到 3，
  0.2.x 二进制会拒绝 v3（避免旧二进制读后写丢字段）。升级前请备份并关闭所有 `MemoryHub`。
- 取消 `SearchHit` / `KnowledgeDoc` 纯字面量构造的外部兼容（新增公开字段）；`RememberRequest::new` / `KnowledgeUpdate::new` / `SearchOptions::default` 用法不变。

### 验证

- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1）。
- `cargo test`：**167** 项（47 单元 + 119 集成 + 1 文档）；本轮新增 18 项：`tests/lifecycle.rs` 12 + `tests/cli_lifecycle.rs` 2 + `lifecycle` 单元 4。

---

## agfm-core 0.2.1 — 2026-12-27 · 共同底座对齐：从游戏线回灌通用加固

> **发布状态**：已发布至 GitHub（tag / release `agfm-core-v0.2.1`，提交 `d2b3ee0`）与 crates.io（`agfm-core 0.2.1`，2026-12-27）。`main` 上 0.2.1 之后的 0.3–0.8 及协议 v2 / v3 开发内容不包含在本发布内。

`agfm-core` 与游戏线 `ai-game-for-memory` 同源派生、共用十几个引擎模块。本轮逐文件对账游戏线 `df075b2`（0.8.1 之后）
与 core 0.2.0 的共享模块，把**不带游戏语义**的通用修复回灌 core。共享模块清单与回灌约定当时记录在内部对账表，现已从当前文档移除，
原始记录保留在 Git 历史。发布说明见
[`docs/release-notes-agfm-core-v0.2.1.md`](docs/release-notes-agfm-core-v0.2.1.md)。

### 文件与持久化安全

- `util::read_json_file`、snapshot / context / staging / hub 的读取只把 `NotFound` 当不存在（不再用 `Path::exists()` 吞元数据错误）。
- `safe_stem` 有界（≤223 字节）/ `hashed_stem` 有界（≤250 字节，+`.json` ≤255）；Windows 设备名（CON/PRN/AUX/NUL/COM1–9/LPT1–9）
  自动哈希；原子写临时文件名不再拼接目标文件名。
- 新增内部工具 `path_identity`（Windows / macOS 大小写不敏感）、`has_json_extension`、`path_entry_exists`。
- 知识 / 行为写入前检查路径身份碰撞与已占用 / 受保护文件，命中返回 `Corrupt`（不再覆盖）。
- 损坏 / 错绑 / 重复的知识文件进入 `protected_paths`（加载跳过、永不覆盖、`clear_all` 解除）；行为文件遇错绑 / 重复 ID 整组 `blocked_ids` 失败关闭。
- 快照新旧改为 `(绝对秒, 纳秒, 名称冲突序号, id)`，`_2` 不再压过毫秒更晚的快照；损坏候选 ID 本地钟面 DST 回拨取较晚、gap 返回 None。
- staging `close()` 返回 `Result`：`flush` 失败向上报错并丢弃失败句柄；滚动 / `clear_all` 的关闭失败不再静默；`rollback_last` 关闭失败保留 `last_append`。
- `fs4` 0.13 → **1.1.1**（`TryLockError`，仅 `WouldBlock` 映射 `Locked` / 诊断占用）；只读诊断共享锁改为只读打开锁文件（只读锁文件不再阻断 doctor）；
  `sha2` 0.10 → **`=0.11.0`**；新增 SHA-256 已知答案向量测试。

### 知识 / 检索 / 上下文

- 外部向量维度：确认覆盖可用新维度替换条目自己的向量（`validate_vector_dimension_except(..., Some(doc_id))`）；新建才与全库比较；
  `search` 对 `query_vector` 的维度校验在空查询与 `Bm25` 下也生效。
- 检索先校验选项：`top_k == 0` / 非法 `namespace` / 空或非有限 `query_vector` 在空查询早退之前返回 `InvalidInput`。
- 确认覆盖保留旧证据并与请求证据去重合并（清空请显式 `KnowledgeUpdate::evidence(vec![])`）。
- `update_metadata` 改分类不能再绕过相似闸门：目标分类 + 同命名空间内再做 Jaccard 相似检查；同文检查补上同命名空间约束。
- 恢复的超限上下文在下一次 `add` 先按当前上限规范化（淘汰 / 截断），调用后严格 `current_tokens <= max_tokens`；
  新条目被立即淘汰时 `add` 返回 `Ok(false)` 并回滚本次淘汰。

### doctor / 恢复

- doctor 扩展名大小写不敏感；新增 `check_bound_json_files`（知识 `doc_id` / 行为 `behavior_id` 必须非空、与 `hashed_stem` 文件名一致、不重复）；
  新增 `check_transactions`（遗留 `.agfm-clear-tx` 目录以 `transactions` 层报告不健康，只读）。
- `recover_clear_transactions` / `rollback_clear_moves` 用 `file_type()` / `symlink_metadata` 区分 `NotFound` 与其它错误；`manifest.json` 只有 `NotFound`
  才当作尚未移动；已提交事务清理失败不再忽略；`meta.json` 读取用 `NotFound` 分支；`clear_all` 的 staging 关闭失败清理事务壳并返回错误；
  `MemoryHub::close` 向上返回 staging 的 `flush` 错误。

### 未跟进（有意）

- `config.rs` 默认值调参（60_000 / 0.55 / 0.1）——会改变 0.2.0 默认行为，留作单独决定。
- 游戏线 `poisoned` 状态机——归路线图 0.8；`chrono → jiff` 迁移（`util::now_local` 返回类型变更）——0.3.0 破坏性变更候选。
- 游戏语义（scope/holder/perspective/有效期/生命周期字段、Episode、graph、checkpoint、consolidation、GameMemory）不搬。

### 兼容性 / 验证

- 磁盘格式不变（`SCHEMA_VERSION` 仍为 2）；依赖变更见上。
- `cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo run --example demo` 通过（Windows + Rust 1.100.1 stable）。
- `cargo test`：**149** 项（43 单元 + 105 集成 + 1 文档）。新增 16 项：`tests/shared_core_regressions.rs` 12 项 + `util`/`staging` 单元 4 项；既有 133 项全通过。

---

## 0.2.0 开发里程碑（未单独发布；能力随 0.2.1 首次发布） — 2026-12-26 · OS 方向第一版：保护域

从插件线 `dsh-ai-for-memory`（对话隔离 / 单向授权 / hidden 提示 / 模型自述不是事实）与游戏线
`ai-game-for-memory`（宿主声明的 scope 不是权限边界、fail-closed、带版本的持久格式）反哺通用内核。
为什么这样排序与当时的路线图记录已从当前文档移除，原始内容保留在 Git 历史；
发布说明见 [`docs/release-notes-agfm-core-v0.2.0.md`](docs/release-notes-agfm-core-v0.2.0.md)。

### 新增

- **命名空间**：`MemoryHub::create_namespace / list_namespaces`、`NamespaceInfo`、`DEFAULT_NAMESPACE`、
  `validate_namespace_name`、`RememberRequest::namespace`、`KnowledgeDoc.namespace`、
  `SearchOptions::namespace`、`SearchHit.namespace`。`default` 总是存在（旧数据全部归入）；
  名字 1–64 字节、小写字母 / 数字开头、仅含 `a-z0-9_-.`；命名空间只增不删。
- **能力令牌**：`GrantRequest`（`rights` × `namespaces`，可选 `expires_at`）、`AccessRight::{Read, Write, Confirm}`、
  `GrantedCapability`、`CapabilityInfo`、`MemoryHub::grant_capability / revoke_capability / list_capabilities`。
  用 `getrandom` 签发 `cap_<12hex>.<64hex>`；明文只在返回值出现一次，磁盘只保存 secret 的 SHA-256；
  `write` / `confirm` 蕴含 `read`，`confirm` 不随写入权下发；可撤销、可过期。
- **受限会话**：`MemoryHub::session(&token) -> MemorySession<'_>`，提供 `remember / search / get / list /
  confirm / update_metadata / remove`。越权一律返回新增的 `MemoryError::PermissionDenied`，不写盘；
  `SearchOutcome { hits, hidden }` 对未授权且本应命中的文档只报告数量。
- **访问审计**：`access/audit.log` JSONL（`AccessAuditKind::{NamespaceCreated, CapabilityGranted,
  CapabilityRevoked, Denied}`）、`AccessAuditEvent`、`MemoryHub::access_audit()`。旁路记录，不含 secret 与知识正文。
- **CLI**：`agfm namespace create|list`、`agfm capability grant|list|revoke|audit`；
  全局 `--token` / `AGFM_TOKEN`（`hide_env_values`）使 `remember / recall / knowledge ...` 以令牌身份运行，
  其它命令带令牌被拒绝；`--namespace` 过滤；带令牌 `recall --json` 为 `{"hits":[...],"hidden":N}`（不带令牌保持原数组）。
- **统计与体检**：`HubStats` 新增 `namespaces / active_capabilities`；`doctor` 新增 `access` 层检查，
  能力 / 命名空间文件损坏时 `open` fail-closed 返回 `Corrupt`；审计坏行按行报告。

### 行为变化

- **冲突闸门按命名空间隔离**：同文 / 相似文本只在同命名空间 + 同分类内去重或要求确认；
  `doc_id` 仍全 workspace 唯一，跨命名空间复用返回 `InvalidInput` 且不泄露另一侧正文。
- **`clear_all` 不清保护配置**：命名空间与能力令牌保留；清空后旧令牌继续有效但读不到已删文档。
- **schema 1 → 2（破坏性）**：`SCHEMA_VERSION = 2`；旧知识缺 `namespace` 读为 `default`；
  打开 v1 workspace 时自动把 `meta.json` 升为 2 并补建 `access/`。0.1.0 二进制会拒绝 v2。
  默认命名空间的自动 `doc_id` 派生不变。新增依赖 `getrandom = "0.2"`。
- **`HubStats` / `SearchHit` / `KnowledgeDoc` 的 JSON 输出**增加字段（`namespaces`、`active_capabilities`、
  `namespace` 等），旧读取方需容忍未知字段。

### 验证

`cargo fmt --all --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`、
`cargo run --example demo` 在 Windows + Rust 1.100.1（stable）通过（CI 仍固定 1.85.1，本版未用高于 MSRV 的语法 / API）。
测试 **133** 项（39 单元 + 93 集成 + 1 文档）；
新增 `tests/access_control.rs` 13 项（命名空间校验与持久化、跨命名空间冲突隔离、读写确认权利分离、
撤销 / 过期 / 篡改 / 无效令牌、重开与 secret 不落盘、审计、`clear_all` 保留保护状态、doctor fail-closed、
v1 → v2 迁移）与 `tests/cli_access.rs` 1 项端到端。

---

## agfm-core 0.1.0 — 2026-12-18 · 通用内核初版

首个以 `agfm-core` 发布的版本，从 `ai-game-for-memory 0.1.2` 的通用引擎派生。
原仓库与原包继续保留，两条线并行开发，不是替代或下线关系；本包名重新从 `0.1.0` 编号，不代表能力或磁盘格式回退。

### 品牌与定位

- 包名改为 `agfm-core`，Rust 库导入名改为 `agfm_core`；CLI 仍为 `agfm`，沿用 `AGFM_WORKSPACE`
  与既有子命令 / JSON 输出。仓库、文档、crate 徽章与发布说明统一指向 `agfm-core`。
- crate 描述、关键词和分类去掉游戏定位，改为本地优先的分层记忆引擎；README 的宿主、流程图和能力说明
  改为通用 AI 应用 / Agent 叙事，游戏不再作为默认场景。
- crate 文档、`--help`、默认数据目录名、示例与设计文档中的游戏专属措辞改为中性示例；公开 API 与算法未改。
  行为三态、证据来源、知识分类等 API 本就不要求游戏专属值，仍由宿主自由填写。

### 兼容性

- 新 workspace 的 `meta.json` 写 `"format": "agfm-core"`；读取时继续接受旧标识
  `"ai-game-for-memory"`，打开旧 workspace 不会改写它，旧二进制仍可回退读取。
  `doctor` 同样接受两种标识；其他业务文件布局与 schema v1 不变。
- 默认 workspace 目录由 `ai_game_for_memory_data` 改为 `agfm_core_data`。旧目录不自动搬移；
  从原包接入已有 workspace 时可显式 `-w ai_game_for_memory_data` 或先备份再改名。README 新增兼容说明。
- 新增“旧 workspace 标识可读、可写且体检健康”的回归测试；测试总数 119（39 单元 + 79 集成 + 1 文档）。

---

以下条目为共同历史中 `ai-game-for-memory` 0.1.0–0.1.2 的发布记录，保留当时的技术内容与包名。

## 0.1.2 — 2026-12-18 · 元数据更新、清理事务与诊断协调

### 新增

- **知识元数据更新 API**：新增 `KnowledgeUpdate`、`KnowledgeStore::update_metadata` 与 `MemoryHub::update_knowledge_metadata`。可显式设置 `category / source / provenance / verified / confidence / tags / evidence / vector`，支持清空可选字段；无变化不升 revision，有变化才原子写盘、`revision + 1`、追加 `metadata_updated` 并重建分类 / 标签 / 向量索引。非法输入与写盘失败不改内存；移入已有同文条目的分类会被拒绝。CLI 新增 `agfm knowledge update`（标量、标签及清空 flags；evidence / vector 通过 Rust API）。
- **可恢复的 `clear_all` 事务**：所有业务数据路径先原子 rename 到 `.agfm-clear-tx` 备份，清单从 `preparing` 提交为 `committed` 后才清内存并删除备份。提交前移动 / 清单写入失败会全部移回原位、内存不变；提交点之后立即重置内存。进程中断后下次打开会自动回滚未提交事务或完成已提交清理。事务目录由打开 workspace 时自动恢复，不删除 `meta.json` / 锁。
- **诊断与写者协调**：`DoctorReport` 新增 `busy: bool`。独立 `diagnose_workspace` 对已存在的 `.agfm.lock` 取共享锁；有活跃写者时返回 `healthy=false, busy=true, checked_files=0` 的未扫描报告，不再把写入中的 JSONL 尾行误报为损坏。已持锁的 `MemoryHub::doctor` 仍直接扫描。

### 加固

- `clear_context` 在上下文清空保存失败时删除本次自动创建的 `before_context_clear` 快照，避免失败后留下无用快照。
- 归档扫描在写入前对 `(category, dedup_id)` 做同批去重：同一 staging 文件里重复的合法行只写一条 `ARCHIVE_ENTRY`，重复项计入 `skipped`。
- 决策审查 ID 从 32 位 `decision_<8hex>` 加长到 64 位 `decision_<16hex>`，并在写盘前检查目标文件未占用，避免覆盖历史审查记录。

### API / 行为变化

- 新增公开导出 `KnowledgeUpdate`；`DoctorReport` 增加 `busy` 字段（JSON 输出同步增加）。
- `MemoryHub::clear_all` 返回的删除文件数现在统计事务移动的全部数据文件（含 `context_state.json`），并保留空目录结构与空上下文文件。
- 新增 7 项回归测试；测试总数 118（39 单元 + 78 集成 + 1 文档）。README / DESIGN 同步更新。

## 0.1.1 — 2026-12-17 · 数据安全与体检修复

### 修复

- **只读体检**：新增 `diagnose_workspace(path)`；`agfm doctor` 不再先创建 / 打开 `MemoryHub`，不会创建目录、写 meta 或抢独占锁。`meta.json` / `context_state.json` 损坏、workspace 不存在、目录不可读都会进入 `DoctorReport`，`--json` 输出报告并退出 2。
- **清理保护**：归档扫描把无法解析的坏行计入 `failed`；`full_cleanup` 在有坏行时不再删除过期 staging 文件。
- **崩溃尾巴**：staging / archival 的 JSONL 改为按字节切行，单行截断的 UTF-8 只算该行损坏；staging 写失败会关闭并重置行数缓存，`stage` 随后写上下文失败会截断回滚刚追加的行。
- **失败回滚**：`ContextWindow` 保存失败回滚内存；知识删除改为先删文件后更新内存，`clear_all` 失败后从磁盘重建视图；`append_json_lines` 写入 / flush 失败时截断回原长度。行为状态变化改为 `pending_transition` 写前意图 + 带 `transition_id` 的迁移日志，普通失败回滚旧状态并返回组合错误，进程在状态与日志之间中断则由下次打开补写或清除，不重复、不静默丢失审计。
- **知识检索**：`conflict_threshold=0` 仍保留同分类完全同文的幂等去重；`query_vector` 校验非空 / 有限 / 同维，写入端也拒绝混入不同维度的外部向量；`text::cosine` 不再截断比较不同长度向量；hybrid 向量权重为 0 不再返回零分向量命中；摘要对整串做与索引相同的规范化，再用前缀二分映射回原文（覆盖全角、组合字符与小写扩张）。
- **快照**：按快照内嵌创建时间和数值序号排序 / 取最新，不再依赖文件 mtime；损坏候选只在按 ID 时间/序号可能比当前最佳有效快照更新时才报告错误，不静默恢复旧快照，较旧损坏或仅共享前缀的其它名称不阻断查询。
- **边界**：极小正的 `context_eviction_ratio` 不会导致窗口突破上限；`meta.json` 校验 `format` 和整数 `schema_version`，缺失 / 类型错误按 `Corrupt` 拒绝。
- **CLI**：`remember` 需确认退出 3，`decide` 需更多信息退出 3、拒绝退出 4，`archive` / `cleanup` 有失败退出 2，`clear-all` 缺 `--yes` 的 JSON 输出统一为结构化对象；`--json` 下的运行期错误输出 `{"ok":false,"error":...}`。

### API / 行为变化

- 上层 Store 的构造器（`StagingLog::new`、`KnowledgeStore::new`、`SnapshotStore::new` 等）改为 crate 内部可见；外部统一通过持有 workspace 锁的 `MemoryHub` 使用。`SnapshotStore::create/delete/clear_all`、`MemoryHub::delete_snapshot` 要求 `&mut self`。
- `MemoryHub::close` 改为 `&mut self`，与“关闭后还可继续使用”的文档一致。
- `Behavior` 新增 `pending_transition: Option<BehaviorTransition>`（序列化时 `None` 省略，旧行为 JSON 仍可读），并导出 `BehaviorTransition`；迁移日志每行新增 `transition_id` 字段。
- 新增回归测试；测试总数 108（37 单元 + 70 集成 + 1 文档）。README / DESIGN 同步更新。

## 0.1.0 — 2026-12-17 · 首个 Rust 版本

Python 原型重构为独立的 Rust 记忆引擎（库 `ai_game_for_memory` + CLI `agfm`）。

### 新增 / 重构

- **类型化配置、错误与枚举**：`Config` + `with_*` builder 校验；`MemoryError`；`RiskLevel / VerifyStatus / CoarseType / ArchiveCategory / ReviewOutcome / Provenance / BehaviorStatus / SearchMode`。
- **持久化硬化**：所有整文件 JSON 原子写（临时文件 + `sync_all` + rename）；workspace 级操作系统独占锁（`fs4`），二次打开返回 `MemoryError::Locked`；staging 半行修复；`doctor()` 只读体检报告（坏行 / 坏文件 / 未知归档记录）。
- **知识治理**：知识卡片新增 `source / provenance / verified / confidence / tags / evidence / revision / changes`；默认“模型自述、未确认”；`confirm_knowledge` 升级为已验证；检索按 trust 权重降权未确认模型自述。
- **冲突 / 更新闸门**：`remember` 支持 `needs_confirmation`（显式 `doc_id` 已存在且不同 / 同分类 Jaccard ≥ 阈值）；`confirm` 才覆盖，旧正文入 `changes`，`revision + 1`；显式新 `doc_id` + `confirm` 创建独立条目。
- **检索重做**：NFKC 归一化、CJK 单字 + bigram、拉丁词 / 数字；tags 与 category 入索引；BM25 (k1=1.5, b=0.75) 与 128 维 CRC32 哈希向量用 **RRF** 融合（K=10，向量权重默认 0.5）；命中带 ranks / trust / snippet；支持外部向量 + `query_vector`；去除原型 min-max 线性混合。
- **决策审查改版**：废弃“理由长度决定结果”；改为结构闸门（`irreversible=true` 一律拒绝；低 / 配置范围内中风险自动放行；缺理由 / 缺可逆性声明 / 可逆但缺恢复路径 → `needs_more_info`；可逆 + 有恢复路径 → 批准）。长度占比仅作 `audit.advisory_only = true` 的审计字段。
- **上下文窗口**：结构化 `ContextEntry / ContextState`；严格 token 上界 + 截断标记；空上下文快照可恢复并清空窗口；兼容读取原型旧纯文本上下文格式。
- **快照**：完整 JSON state + 结构化上下文；名称 / 前缀 / ID 解析；同秒同名自动序号；删除接口路径穿越防护。
- **行为三态**：重新 `register` 更新定义并在状态变化时写审计；`transitions.log`；幂等的同状态调用。
- **CLI `agfm`**：stage / log / archive / snapshot / remember / recall / knowledge / decide / behavior / context / cleanup / stats / doctor / clear-all，全部支持 `--json`；`doctor` 损坏退出码 2；`clear-all` 需 `--yes`。
- **工程**：`examples/demo.rs`、README 重写、`docs/DESIGN.md`、CI（fmt / clippy / test / demo）、89 项测试。
- **兼容性**：旧 `context_state.json`、快照纯文本 `context`、旧 staging / archival / behaviors 字段形状可读；旧 `rag_index/documents` 知识不自动迁移；旧决策记录字段不同不读取。

### 移除

- Python 包 `ai_game_for_memory/`、`pyproject.toml`、Python 示例与测试（完整保留在 `prototype` 分支，已冻结、不再更新；也在 git 历史中）。
