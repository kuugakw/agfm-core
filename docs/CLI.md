# AGFM Core CLI 参考

> 适用于 `agfm` 0.11.3（2027-01-02 发布）。行为以 `agfm <command> --help` 和[使用手册](USAGE.md)为准；本文按任务组织命令，不再按版本回顾。
> 0.11.3 的安全、擦除、审计与宿主 guard 修复和升级步骤见[发布说明](release-notes-agfm-core-v0.11.3.md)。

## 安装与全局约定

```bash
# 从 crates.io 安装 0.11.3；也可从仓库根 cargo build --locked --bin agfm（target/debug/agfm）
cargo install agfm-core --version 0.11.3 --locked
```

```text
agfm [GLOBAL OPTIONS] <COMMAND> [ARGS]
  -w, --workspace <DIR>    数据目录；默认 agfm_core_data；也可用 AGFM_WORKSPACE
      --json               成功输出为 JSON；运行错误输出 {"ok":false,"error":"..."}
      --token <TOKEN>      受限能力令牌；也可用 AGFM_TOKEN
      --context-max-tokens N       本次打开的活动窗口估算上限；也可用 AGFM_CONTEXT_MAX_TOKENS
      --context-eviction-ratio R   本次打开超限时一次淘汰最旧内容的比例 (0,1]；也可用 AGFM_CONTEXT_EVICTION_RATIO
      --no-sync-jsonl-writes       显式关闭 JSONL 追加的逐条 sync_data；默认开启同步，也可用 AGFM_NO_SYNC_JSONL_WRITES=true
  -h, --help · -V, --version
```

- 全局选项可写在子命令前后。大多数 `--json` 输出的是领域对象本身（例如检索是数组），不是统一信封；协议信封只属于 `agfm-core-protocol`。
- `--token` 只能用于知识、Episode 和图相关命令；宿主管理命令拒绝令牌。错误时退出码通常为 1；JSON 模式也会把错误写到 stdout 的 JSON。
- `--context-max-tokens` / `--context-eviction-ratio` 是 0.11.1 新增的窗口覆盖选项，分别对应 `Config::with_context_max_tokens` /
  `with_context_eviction_ratio`。它们只在本次 `agfm` 进程打开 workspace 时生效，不写回默认配置；同一 workspace 的连续命令必须传同一组覆盖值。
  默认仍为 128000 / 0.5。要把 CLI 当成真实模型的宿主时，须把窗口设到模型预算以内；这两个选项不改变快照精确恢复可暂时超限的语义。
- JSONL 追加默认逐条持久化：`stage`、归档、访问审计、行为迁移在写入并 flush 后同步数据，才返回成功，所以断电风险
  不等于“当前小时全部未保存”。`--no-sync-jsonl-writes` 仅本次进程显式退回纯 flush，不推荐用于不能重建的流水；它不把
  多文件写入变成事务。目录项 / 硬件边界见[运行与数据](OPERATIONS.md#4-持久化与失败语义)。
- `--state`、`--metadata`、`--details` 等 JSON 参数可传字面量，也可用 `@文件` 从文件读取。状态、元数据都应是 JSON 对象。

| 退出码 | 含义 |
|---:|---|
| 0 | 成功。注意 `needs_confirmation` / `unchanged` 等业务状态仍可能以 0 返回，需读输出 |
| 1 | 参数 / 配置 / 权限 / 配额 / IO 等运行错误；`--json` 时看错误对象 |
| 2 | 需注意：`doctor` 发现不健康，或归档 / 清理有失败条目等 |
| 3 | 需进一步动作：例如写入需确认、决策需补信息；0.11.0 `erase` 有残留时也为 3 |
| 4 | 决策审查被拒绝（不可逆等） |

## 写入过程与工作记忆

| 命令 | 作用与要点 |
|---|---|
| `stage <action\|screenshot\|decision\|error\|reasoning\|state\|unknown> <content> [--source S] [--risk R] [--verify V] [--metadata JSON]` | 追加过程流水并进入上下文 |
| `log [--limit N]` | 查看最近流水 |
| `history-search QUERY [--limit 10] [--max-scan-bytes N] [--max-records N]` | 有默认硬预算的只读 BM25 检索，返回磁盘文件／行号引用与损坏行；预算耗尽退出 2；宿主命令，拒绝能力令牌 |
| `archive [--category C]` | 幂等归档流水；不指定按粗分类路由 |
| `snapshot create NAME [--state JSON] [--include-context] [--metadata JSON]` | 保存调用方 state 与可选上下文，不备份知识 / Episode |
| `snapshot list` / `snapshot restore TARGET` / `snapshot delete ID` | 查看、按精确 ID / 名称 / ID 前缀恢复、按精确 ID 删除；恢复会同时恢复快照中的上下文 |
| `context add TEXT [--source S]` / `info` / `show` / `clear [--no-snapshot]` | 有界上下文；清空默认先自动快照 |
| `cleanup` | 归档 + 清过期流水 + 统计；本次归档失败时跳过删除 |
| `stats` | 总览统计（含已归档 / 撤回等历史记录） |

`snapshot` 是精确的小状态存档；下一节 `checkpoint` 才是全部业务记忆版本。流水按宿主传入的 source / risk / verify 记录，不把模型过程自动变成事实。

`history-search` 不查询知识或 Episode，只读 `staging/*.jsonl` 与 `archival/*.jsonl`；输出 `query / limit / max_scan_bytes / max_records /
bytes_read / examined_lines / scan_complete / incomplete_reason / scanned_records / searched_records / duplicates_skipped /
match_count / items / corrupt`。每条命中有当前 `layer`、原文和 `citation.file/line/dedup_id`，归档优先作为同 ID 引用，不写回
上下文、不生成知识、不修复坏行。坏行放进 `corrupt` 而不使其它命中失败；`limit` 只限制返回条数。
默认最多读 32 MiB、检查 50000 条非空历史行（含重复、坏行和 marker）；`--max-scan-bytes` / `--max-records` 可调低或调高，零值报错。
预算耗尽的 JSON 报告仍有命中前缀，`scan_complete=false`、`incomplete_reason=byte_budget|record_budget`，CLI 退出码 **2**；
此时 `match_count` 与空命中都不是全归档结论。因预算截开的半行不报损坏；没检查到的坏行也不在列表里。
这是宿主私有的原始工作记忆，`MemorySession` 和 `--token` 都不能调用；它不是线协议命令。
`history-search` 在打开 `MemoryHub` 前直接调用只读扫描，所以不拿写锁、不执行打开时的尾部修复：即使日志最后是未写完的半行，
也只把它放进 `corrupt`，不会为读取而补换行或改写日志。写入方正并发追加时，末尾可能读到瞬时半行；需要在独占边界内查看时，
由已持有 `MemoryHub` 的宿主调用 `search_raw_history` 方法。

## 知识与检索

### 写入、更新与删除

```bash
agfm remember TEXT --category ops [--doc-id ID] [--namespace NS] [--source S]
  [--provenance model|user|authored] [--verified] [--confidence 0.8] [--tag TAG]...
  [--concept ID]... [--confirm] [--importance 1..5] [--pinned]
  [--ttl N] [--last-reinforced-at N]
# 主张时间参数（0.11.0 新增）：
  [--claim-key KEY] [--valid-from N] [--valid-until N] [--supersedes DOC_ID]
```

默认写入未确认的模型自述。同命名空间 / 同分类的相似或同 `doc_id` 改写返回需确认（退出码 3），检查差异后加 `--confirm` 才覆盖；旧正文进入修订。
`--doc-id` 已存在且同文为 unchanged。`--claim-key` 是宿主任命的单值槽位；新版本用 `--supersedes` 指向当前链尾且必须有 `--valid-from`，
不再额外要求 `--confirm` 绕过相似闸门。区间左闭右开，`valid_from/valid_until` 都省略表示无界。详见[发布说明的时间规则](release-notes-agfm-core-v0.11.0.md#1-主张级时间语义)。

| 命令 | 作用 |
|---|---|
| `knowledge list [--category C] [--namespace NS]` | 列出，含归档；可按分类 / 命名空间 |
| `knowledge get DOC_ID` | 查看完整文档与修订 / 证据 |
| `knowledge confirm DOC_ID` | 设为 verified=true、provenance=user、来源用户确认；已确认是幂等 |
| `knowledge update DOC_ID [选项]` | 只改元数据，不改正文；不传保持原值。选项见下 |
| `knowledge reinforce DOC_ID --now N` | 重要度 +1、强化次数 +1、刷新锚点 / 续 TTL、归档则复活 |
| `knowledge remove DOC_ID` | 单条硬删除；不会做 0.11.0 `erase` 的副本 / 引用级联 |
| `knowledge build-passage-index [--passage-chars N] [--passage-overlap N]` | 宿主命令：显式预构建派生 passage 缓存；不接受令牌 |

`knowledge update` 选项：`--category / --source / --provenance / --verified true|false / --confidence / --clear-confidence /
--tag（完整替换）/ --clear-tags / --concept（完整替换）/ --clear-concepts / --importance / --pinned true|false / --archive / --activate /
--ttl / --clear-ttl`。证据链与外部向量更新用 Rust API。`knowledge remove` 不可撤销，且不等于完整擦除。

### 查询

```bash
agfm recall QUERY [--top-k N] [--category C] [--namespace NS] [--tag TAG]...
  [--mode hybrid|bm25|vector] [--include-archived]
  [--passages --mode bm25 --passage-chars 400 --passage-overlap 80] [--as-of N]
agfm passage QUERY [--top-k N] [--category C] [--namespace NS] [--tag TAG]...
  [--include-archived] [--passage-chars 400] [--passage-overlap 80] [--as-of N]
```

- `recall` 默认 hybrid；`--passages` 或独立 `passage` 只做 BM25 固定字符窗口检索，返回带原文及字节偏移的 `PassageHit`；`--top-k` 在窗口模式限窗口数。
- 多个 `--tag` 是 AND，trim 后大小写敏感精确匹配。受限令牌只返回可读命名空间；`recall` 的带令牌 JSON 为 `{hits, hidden}`，`passage` 不报 hidden。
- `--as-of N` 是 0.11.0 新增参数：只取该逻辑时刻有效且未被已生效取代遮蔽的知识 / passage。无它时当前 `recall` 隐藏已被取代旧版。
- `build-passage-index` 产生的缓存是派生词频，不改变命中正文语义；不存在 / 损坏会自动回退内存构建。

```bash
agfm evidence QUERY --token-budget N [--top-k 12] [--candidate-limit 32]
  [--namespace NS] [--mode hybrid|bm25|vector] [--include-archived] [--tag TAG]...
  [--no-passages] [--no-episodes] [--no-graph] [--graph-max-hops 2]
  [--passage-chars 400] [--passage-overlap 80] [--now N] [--recency-half-life N] [--as-of N]
  [--min-trust 0.0..1.0] [--prompt] [--query-variant QUERY]...
```

`evidence` 只读地从知识 / passage / Active Episode / 图关联取候选，在近似 token 预算内贪心装入。`--json` 输出 `EvidencePack`；人类模式显示理由、
分数分解、引用与图路径。它不调用模型、不保证最优；预算只估算正文，真实模型 tokenizer 需宿主留余量。`--as-of` 为 0.11.0 新增，不改变 Episode 通道。

`--prompt` 输出供模型阅读的普通文本，把 `graph_path` 中的内部 ID 解析为概念名称，并把相邻节点间的存储方向、关系类型、权重和可选
备注转义后写入 `graph explanation`；例如 `"ATLAS-7" -["depends_on" weight=0.900, note="ATLAS-7 依赖备用方案"]-> "HERMES-9"`。
它不改变 `--json` 的 `EvidencePack` 或线协议 v10 中的稳定 ID，不能与 `--json` 同时使用。展示用标题、图解释与系统提示另占 token，
没有被计入 `--token-budget`；名称与备注虽已转义，仍是数据而非指令。`--prompt` 是 0.11.2 新增 CLI 选项（此前需宿主自行解码图 ID）。

`--query-variant QUERY` 可重复，用于提交宿主模型生成的同义查询／检索词。Core 保留原始查询，对每个不同查询独立取原 `top_k` 的候选，
再按文档／Episode 去重、保留最高证据分，并只按原来的 `--token-budget` 与 `--top-k` 装入一次；重复变体被忽略，空变体报错。
`query` 仍是主查询，`candidates_considered` 是各查询入选项的总出现次数，多出来的跨查询重复计入 `omitted_duplicates`。
它不调用模型，也不把生成文本当答案；帮助生成变体是宿主责任。该选项是 0.11.2 新增 CLI 能力，线协议 v10 不变。
CLI 不能提供 tokenizer 回调，融合仍用默认保守估算；需要真实计数与多查询的 Rust 宿主使用
`recall_evidence_with_query_variants_and_token_counter`。

`--min-trust N` 是 0.11.1 新增的选项：只保留 trust 权重不低于 `N` 的候选（含端点），并在评分、`top_k` 与预算选择前过滤。
缺省 `0.0` 不改变旧行为；`--min-trust 1.0` 只留已确认知识及其 passage / 图关联，排除未确认说法与中性 trust 的 Episode。
适合“只依据已确认事实回答”的宿主；线协议 v10 尚未提供此字段。

## Episode 与概念图

```bash
agfm episode record SUMMARY --occurred-at N [--episode-id ID] [--namespace NS]
  [--kind K] [--participant P]... [--role P:actor|patient|target|beneficiary|witness]...
  [--caused-by EPISODE_ID]... [--location L] [--importance 3] [--tag T]... [--source S] [--details JSON]
agfm episode search QUERY [--top-k N] [--namespace NS] [--kind K] [--participant P]...
  [--role P:ROLE]... [--location L] [--from N] [--to N] [--min-importance N] [--tag T]... [--include-withdrawn]
agfm episode get ID | list | remove ID
agfm episode retract ID --reason R --at N
agfm episode correct ID SUMMARY --occurred-at N --reason R --at N [--new-id ID] [其余记录选项]
agfm episode consolidate --category C [--min-importance 4] [--namespace NS] [--kind K]...
  [--from N] [--to N] [--max-items 20]
```

Episode 只追加。`retract` / `correct` 保留旧事件并加状态、原因、时间与替代关系，默认检索只取 Active；`get/list` 和 `--include-withdrawn` 可看历史。
`episode remove` 是硬删除，不做知识引用级联。`episode consolidate` 是宿主命令：把满足策略的 Active Episode 摘要原样变知识并加证据，
走冲突闸门、不自动确认、不调用模型；带令牌不接受。空 `QUERY ""` 按事件时间浏览。`--tag` 在 event search 是 AND。

```bash
agfm graph concept list|get ID|remove ID
agfm graph concept upsert ID NAME [--namespace NS] [--alias A]... [--description D]
agfm graph relation add FROM TO --kind K [--weight 0.8] [--note N]
agfm graph relation list|get ID|remove ID
agfm graph associate QUERY [--seed CONCEPT_ID]... [--max-hops 2] [--top-k 10]
  [--hop-decay 0.5] [--min-score 0.05] [--relation-kind K]... [--namespace NS] [--include-archived]
```

图是宿主显式维护的加权有向概念关系。`associate` 从文本匹配或显式种子做最多 8 跳的加权联想，返回概念分数 / 路径与关联知识。
不自动抽实体，不提供通用图查询或合并；删除概念会删相关边，但知识里的概念引用变不可达。`graph` 受令牌保护，受限令牌看不到范围外概念 / 知识。

## 生命周期、维护与擦除

```bash
agfm lifecycle NOW --stale-after N [--archive-at-or-below 1] [--keep-expired] [--apply]
agfm derived audit
agfm derived quarantine
agfm timeline CLAIM_KEY [--namespace default]                          # 0.11.0 新增
agfm maintain --policy FILE                                            # 0.11.0 新增
agfm erase DOC_ID                                                      # 0.11.0 新增，不可逆
```

- `lifecycle` **默认只预览**；`--apply` 才把衰减 / TTL 到期候选软归档（不删除，可 `knowledge reinforce` 复活）。`--archive-at-or-below 0` 关闭衰减归档；
  `--keep-expired` 不按 TTL 归档。时间为宿主逻辑时钟目标 `NOW`，不是系统时间；带令牌会被拒绝。
- `derived audit` 只读报告引用 Retracted / Superseded / Missing Episode 的派生知识；`derived quarantine` 显式把仍 Active 的受影响知识软归档，
  保留正文 / 证据，幂等可重试。两者都不修补证据、不自动传播更正，宿主命令。
- `timeline` 返回某命名空间槽位全部版本（含归档 / 已取代），旧到新；`--json` 是 `ClaimTimelineEntry` 数组，不按时间过滤。只读但只开放全权宿主句柄。
- `maintain --policy FILE` 读取完整 `MaintenancePolicy` JSON，在一次调用中按固定顺序执行启用的派生隔离 → Episode 巩固 → 生命周期软归档。
  只给 lifecycle 的策略例见[发布说明](release-notes-agfm-core-v0.11.0.md#2-显式确定性维护)。步骤间无全局事务，失败可重试；不后台运行、不调模型、不自动确认冲突。
- `erase DOC_ID` **不可逆**：删活知识、移除其它知识的证据引用、清空指向它的 `supersedes`；命中快照 / 检查点 / staging / archival / 审计 / 上下文 /
  Episode / 图 / workflow 时整份或整类清除，可能影响无关记忆。报告列出每项数量与 `residual_files`（未知文件或目录的名称命中目标 ID 也列入）；
  `context_entries_cleared` 是条目数而非 token 数。`verified_clean=false` 仍有报告但退出码 **3**；
  未知残留需宿主清除后再运行。不控制 workspace 外的备份 / 导出 / 系统日志。详见[擦除边界](release-notes-agfm-core-v0.11.0.md#4-定向硬擦除与残留报告)。

若原知识曾被送入 Basalt 模型，Core `erase` 不会清模型 KV。可选宿主脚本 `scripts/erase-with-basalt.mjs --workspace DIR --doc-id ID
--i-own-engine [--reload]` 在调用方已暂停全部流量后先把意图写到 workspace 外，再串行执行 Core erase、Basalt clear、unload，
并核对 loaded=false；`--reload` 重新加载并核对 loaded=true。每阶段确认后才更新状态，成功后以不含目标或模型细节的 `completed`
标记替换意图。首次部署或确认状态丢失后，宿主在引擎已清理、空闲的前提下显式运行同一脚本的 `--init-guard --workspace DIR`
（或显式 `--state-file FILE`）；pending 存在时拒绝覆盖。宿主流量闸在每个请求前调用 `--guard --workspace DIR`（或同一显式
`--state-file FILE`），只有已初始化、无 pending 且可读才退出 0；未初始化、pending、丢失、损坏或不可读都退出 2。
失败后用 `--resume --workspace DIR`（或显式 `--state-file FILE`）继续，`--status` 只读查看。只清 parked cache 的 `/v1/cache/clear` 不会清除活动 slot／实时 checkpoint，所以脚本不是只调用它。这是 Basalt 专用
宿主适配器，不是新的 Core CLI 命令、协议能力或对任意引擎的保证；详细权限、退出码与边界见[使用手册](USAGE.md#15-0110-新增时间维护质量与擦除)。

## 检查点与分支

```bash
agfm checkpoint create NAME [--message TEXT]
agfm checkpoint list
agfm checkpoint branches
agfm checkpoint restore TARGET [--branch NEW_NAME] [--no-save]
agfm checkpoint delete CHECKPOINT_ID
```

检查点保存全部业务层（staging、archival、snapshots、知识、Episode、图、workflow、上下文）的完整副本与校验 manifest；不含 `checkpoints/` 自己、
`access/`、`meta.json`、锁。`TARGET` 是精确 ID 或精确名称（同名取最新）。默认恢复前自动保存当前状态，`--no-save` 关闭保护；
`--branch NEW_NAME` 会从目标创建新分支，不接受已存在名称。`delete` 拒绝分支头或其它检查点的父节点；没有合并 / rebase / 按层恢复。
默认分支 `main`。需回滚知识 / Episode / 图等整套业务记忆时用 checkpoint，不是 `snapshot`。此组为宿主命令，不接受令牌。

## 决策、行为、保护域与运维

```bash
agfm decide TEXT --risk low|medium|high [--thesis S] [--antithesis S]
  [--irreversible true|false] [--recoverable-via S]
agfm behavior register ID --pattern P [--description D] [--status in_progress|done|retired]
agfm behavior list|get ID|activate ID|complete ID|retire ID

agfm namespace create NAME | list
agfm capability grant --label L --right read|write|confirm... --namespace NS... [--expires-at RFC3339]
agfm capability list | revoke TOKEN_ID | audit [--limit N]

agfm doctor [--stale-transactions-after SECONDS]
agfm recover
agfm usage [--json]
agfm cleanup
agfm clear-all --yes
```

- `decide`：声明不可逆立即拒绝（退出码 4）；缺正反理由 / 可逆性 / 恢复路径为需补信息（退出码 3）。高风险或启用中风险审查时必须论证；理由长度不参与判定。
  它是流程约束，不验证声明是否真实，不是安全边界。
- `behavior` 状态变化写迁移日志；重复同状态幂等。`get` 未知 ID 或转换未变化看输出约定。
- `namespace create/list`：`default` 恒存在，命名空间只增不删。`capability grant` 明文 `cap_...` **只显示一次**；`list` 不回显 secret，`audit` 记录签发 / 撤销 / 拒绝。
  名称规则及权利语义见[使用手册](USAGE.md#11-保护域)。CLI 中这些是宿主命令，不接受 `--token`。
- `capability audit --limit N` 只保留最后 N 条有效事件，流式扫描审计日志，不再把整份日志和全部事件载入内存；`--limit 0` 返回空数组。
  带 `--token` 的列表命令在会话过期／撤销时返回权限错误；Rust 调用方应使用 `try_list*` 区分无权限与真实空表。
- `doctor` 只读检查损坏、哈希、ID 绑定、事务残留等；JSONL 流式逐行校验，单行（不含换行）超过 8 MiB 会报“未校验”并使
  `healthy=false`，不等于断言该行损坏。不健康或 workspace 忙退出码 2。`recover` 只对已初始化 workspace，会打开、完成中断事务恢复、重建索引并重新体检，
  可能修改数据；不接受令牌。不要把 `doctor` 的 busy 当损坏，也不要手工删 `.agfm-*-tx`。
- `usage` 统计整个目录常规文件逻辑字节（含检查点 / 事务 / 日志，不是物理块）；与只统计知识 + Episode 的配额不是一回事。
- `cleanup` = 归档 + 清过期流水 + 统计，归档失败时跳过删除。`clear-all --yes` 清全部业务层并保留结构 / schema / 锁 / 访问控制；不是物理销毁目录。

## 常见工作流

```bash
# 写事实 -> 确认 -> 检索 -> 强化；用逻辑时钟做生命周期预览再应用
agfm -w data remember "服务默认端口 8080" --category ops --doc-id port
agfm -w data knowledge confirm port
agfm -w data recall "默认端口" --top-k 3
agfm -w data knowledge update port --tag network
agfm -w data knowledge reinforce port --now 100
agfm -w data lifecycle 200 --stale-after 50            # 预览
agfm -w data lifecycle 200 --stale-after 50 --apply    # 写盘软归档

# 事件更正 -> 审计派生知识 -> 显式隔离
agfm -w data episode record "部署改到周三" --occurred-at 10 --episode-id deploy-day
agfm -w data episode correct deploy-day "部署改到周四" --occurred-at 11 --reason "日期记错" --at 12
agfm -w data derived audit
agfm -w data derived quarantine

# 0.11.0：新版本取代旧版本，读历史与当前
agfm -w data remember "默认端口 8443" --category ops --doc-id port-v2 --claim-key service.port --valid-from 20 --supersedes port
agfm -w data timeline service.port
agfm -w data recall "默认端口" --mode bm25 --as-of 25
```

`knowledge update` 的 `--tag` 可重复，传入时完整替换旧标签；清空用 `--clear-tags`，不要混淆“替换为一组标签”和“清空”。所有写命令均须先确认目标
workspace 和版本；`erase`、`checkpoint restore`、`clear-all` 等高风险动作先在副本 / 临时目录验证。
