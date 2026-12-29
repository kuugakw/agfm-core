# AGFM Core CLI 参考

> 面向使用者。本文是 `agfm` 命令行的参数、默认值与退出码参考：最新发布 **0.10.0**，另标注本地 **0.11.0 未发布**增量；精确行为以 `agfm <command> --help` 和 [使用手册](USAGE.md) 为准，
> 配置、数据目录与兼容性见 [运行与数据](OPERATIONS.md)，非 Rust 宿主的版本化 JSON 接入见
> [协议参考](PROTOCOL.md)。文档总索引见 [docs/README](README.md)。

**状态约定**：0.2.1 是历史发布；0.3.0–0.10.0 已发布。下文标注 0.3.0–0.8.0 的 CLI 扩展均已随对应版本发布；0.8.0 的只读 `usage`、独立 `passage` 与宿主预构建命令 `knowledge build-passage-index` 可用，配额 / 批写不新增 CLI 参数或命令。0.8.1 不新增命令 / 参数；`archive` / `cleanup` 的增长步骤受高水位门槛约束，`context clear` 默认自动快照也受检。0.8.2 将宿主线协议提升为 v7 并脱敏受限错误正文。0.9.0 新增 `evidence` 只读命令与协议 v8。0.10.0 新增宿主命令 `derived audit` / `derived quarantine` 与协议 v9。**本地 0.11.0 尚未发布**：新增 `timeline` / `maintain` / `erase`，并为 `remember` 增加主张时间字段、为 `recall` / `passage` / `evidence` 增加 `--as-of`；线协议为 v10（28 个命令），磁盘 schema 7；未推送 tag、未发布。旧已发布客户端仍应使用 v9。

## 安装

```bash
# 从 crates.io 安装 v0.10.0（仓库根目录也可用 cargo install --path .）
cargo install agfm-core --version 0.10.0 --locked
```

默认 workspace 是当前目录下的 `agfm_core_data/`。`-w / --workspace` 可放在子命令前后，也可用环境变量
`AGFM_WORKSPACE` 指定。从 `ai-game-for-memory` 接入已有 workspace 时，原默认目录是 `ai_game_for_memory_data/`；
继续用旧目录只需显式传 `-w ai_game_for_memory_data`，或把目录改名为 `agfm_core_data`。

可选的 `AGFM_WORKSPACE_ADMISSION_BYTES=<bytes>` 为本次 `agfm` 命令设置 workspace 高水位写入门槛：当前常规文件总字节
达到 / 超过上限后，增长性命令返回 `QuotaExceeded`（`--json` 的 `error` 文本说明已到写入门槛），读取、删除 / 恢复与不写快照的
`context clear --no-snapshot` 仍可用。0.8.1 起 `archive` 与包含归档步骤的 `cleanup` 超限时也会返回配额错误，不增长归档；
`context clear` 需要默认自动快照时同样受检。
非整数或 `0` 报配置错误；它允许单次从线下开始的写入跨线，不是绝不超线的硬配额。`doctor` 的只读诊断不受此环境变量阻止。

## 快速流程（0.2.1）

```bash
agfm -w project_001_memory stage action "打开设置页" --source app_loop
agfm -w project_001_memory archive
agfm -w project_001_memory remember "项目默认端口是 8080" --category project_facts --source dialogue
agfm -w project_001_memory recall "默认端口" --top-k 3
agfm -w project_001_memory decide "删除全部项目数据" --risk high \
  --thesis "释放空间" --antithesis "可能丢失未备份的用户内容" --irreversible false --recoverable-via "从快照回滚"
agfm -w project_001_memory snapshot create before_change --state '{"theme":"dark"}' --include-context
agfm -w project_001_memory snapshot list
agfm -w project_001_memory stats
agfm -w project_001_memory doctor

# 保护域（0.2.0）：命名空间 + 能力令牌 + 审计
agfm -w project_001_memory namespace create project_alpha
agfm -w project_001_memory remember "alpha 的默认端口是 7000" --category project_facts --namespace project_alpha
agfm -w project_001_memory capability grant --label agent:researcher --right read --namespace project_alpha
# ↑ 打印的 token 明文只出现这一次；下面用环境变量或 --token 传回
export AGFM_TOKEN='cap_...'
agfm -w project_001_memory recall "默认端口"          # 只返回可读命名空间的命中，并提示隐藏数量
unset AGFM_TOKEN
agfm -w project_001_memory capability list            # 不含 secret
agfm -w project_001_memory capability revoke cap_...  # 撤销后令牌立即失效
agfm -w project_001_memory capability audit           # 签发 / 撤销 / 拒绝访问
```

## 全局约定

- 所有子命令都支持 `--json`：stdout 是机器可读 JSON；默认输出中文摘要。
- `--json` 下的运行期错误和 `clear-all` 拒执行也在 stdout 输出 JSON（分别为 `{"ok":false,"error":...}` 和
  `{"refused":true,...}`）；clap 的参数解析错误仍由 clap 写到 stderr。
- 退出码：`0` 成功；`1` 运行期 / 技术错误（含 `PermissionDenied`：令牌无效 / 已撤销 / 已过期 / 越权）；
  `2` 数据不健康或需用户补标志（`doctor` 不健康、`archive` / `cleanup` 有 `failed`、`clear-all` 缺 `--yes`）；
  clap 的参数 / 用法错误同样退出 `2`，但输出不是 JSON；`3` 需要补充信息（`remember` 的 `needs_confirmation`、
  `decide` 的 `needs_more_info`）；`4` 决策被拒绝。脚本应同时检查 `status / outcome / healthy` 等 JSON 字段。
- `--state`、`--metadata` 接受 JSON 字符串或 `@文件路径`。

## 核心命令参考（跨版本总表）

本节不是 0.2.1 快照：它列出自 0.2.1 起长期保留的核心命令，也包含后来版本给这些命令加入的选项（逐项标注在下方各版本小节）。
仅按本节标题会误以为所有选项在 0.2.1 就存在；引入版本与完整新增命令以下面的分版本小节为准。

| 命令 | 作用 |
|---|---|
| `stage <action\|screenshot\|decision\|error\|reasoning\|state\|unknown> <content>` | 追加一条临时流水（`--source/--risk/--verify/--metadata`） |
| `log [--limit N]` | 查看最近的流水 |
| `archive [--category C]` | 归档（幂等）；不带分类时按粗分类自动路由 |
| `remember <text> --category C [--doc-id ID] [--source S] [--provenance model\|user\|authored] [--verified] [--tag T]... [--confirm]` | 写知识；默认未确认模型自述；相似 / 改写冲突需 `--confirm`；需要确认时 human 输出列出可检测的数值 / URL / 开关 / 命名属性差异，`--json` 带可选 `structured_conflicts` |
| `recall <query> [--top-k N] [--category C] [--namespace NS] [--tag TAG]... [--mode hybrid\|bm25\|vector] [--include-archived] [--passages --mode bm25 --passage-chars 400 --passage-overlap 80]` | 检索知识；重复 `--tag` 表示必须全部出现（AND）；`--passages` 返回固定字符窗口 `PassageHit`（仅 BM25，`--top-k` 限窗口数，`--json` 输出数组） |
| `evidence <query> --token-budget N [--top-k 12] [--candidate-limit 32] [--namespace NS] [--mode hybrid\|bm25\|vector] [--include-archived] [--tag TAG]... [--no-passages] [--no-episodes] [--no-graph] [--graph-max-hops 2] [--passage-chars 400] [--passage-overlap 80] [--now N] [--recency-half-life T]` | 0.9.0：在硬 token 预算内跨知识、passage、Active Episode 与图关联组织可解释证据包。`--json` 输出 `EvidencePack`；默认人类输出含每个条目的分数分解、理由、引用、图路径与正文。只读，令牌可用且只返回可读命名空间 |
| `derived audit` | 0.10.0：只读审计所有知识（含归档）的 Episode 证据引用，报告 Retracted / Superseded（带替代事件）/ Missing 与受影响文档；`--json` 输出 `DerivedMemoryAudit`。宿主命令，不接受令牌 |
| `derived quarantine` | 0.10.0：显式把仍为 Active 且有失效 Episode 证据的知识软归档；保留正文 / 证据 / verified 等，只递增 revision 并追加 `derived_evidence_invalidated`。可重复调用，`--json` 输出 `DerivedQuarantineReport`。宿主命令，不接受令牌 |
| `timeline <claim_key> [--namespace default]` | 0.11.0 未发布：按取代链旧到新列出槽位全部版本（含归档 / 已取代），标明区间、`superseded_by` 与 verified；`--json` 输出 `ClaimTimelineEntry` 数组。宿主只读命令，不接受令牌 |
| `maintain --policy FILE` | 0.11.0 未发布：读取完整 `MaintenancePolicy` JSON（now / consolidation / lifecycle / quarantine_invalid_derived），显式运行确定性维护；`--json` 输出 `MaintenanceReport`。宿主命令，不接受令牌 |
| `erase <doc_id>` | 0.11.0 未发布：不可逆定向硬擦除活知识、证据 / supersedes 引用、相关副本与日志；`--json` 输出 `ErasureReport`。`verified_clean=false` 时仍输出报告但退出码为 3，提示未知残留未清零。宿主命令，不接受令牌 |
| `passage <query> [--top-k N] [--category C] [--namespace NS] [--tag TAG]... [--include-archived] [--passage-chars 400] [--passage-overlap 80]` | 独立的长文档固定字符窗口检索（仅 BM25；无需 `--mode`）。沿用 category / namespace / AND 标签 / 归档过滤，`--top-k` 限窗口条数；`--json` 输出顶层 `PassageHit` 数组，带 `--token` 时只返回可读命名空间的窗口且不含 hidden |
| `knowledge list\|get\|confirm\|update\|remove` | 管理知识；`confirm` 升级为已验证事实；`update` 显式更新元数据 |
| `knowledge build-passage-index [--passage-chars 400] [--passage-overlap 80]` | 0.8.0：显式预构建并持久化全部知识的 passage 窗口词频索引（`knowledge/.agfm-passage-index/`），最后写 `manifest.json` 激活自动维护；之后获准的新增 / 改正文自动刷新单篇，删除清理对应文件。`--json` 输出 `{passage_chars, overlap_chars, documents, built, reused}`，`built + reused == documents`。宿主命令不接受 `--token`，本身受 poisoned / workspace 高水位准入约束；随后的 `passage` / `recall --passages` 按需只读复用已校验索引，检索本身不写盘 |
| `snapshot create\|list\|restore\|delete` | 快照；`restore` 会打印 state 并同时恢复上下文 |
| `decide <text> --risk low\|medium\|high [--thesis S] [--antithesis S] [--irreversible true\|false] [--recoverable-via S]` | 正反合 / 可逆性审查 |
| `behavior register\|list\|get\|activate\|complete\|retire` | 行为三态；`register <behavior_id> --pattern P [--description D] [--status in_progress\|done\|retired]`，`--pattern` 必填、说明默认空、状态默认 `in_progress` |
| `context add\|info\|show\|clear` | 有上界的上下文窗口；`clear` 默认先快照，`clear --no-snapshot` 关闭自动快照 |
| `cleanup` | 归档 + 清理过期流水 + 统计；0.8.1 起归档步骤受 workspace 高水位准入，超限返回配额错误而不增长归档（删除型清理先释放空间后再运行） |
| `stats` / `doctor [--stale-transactions-after SECONDS]` | 总览统计 / 只读体检（有损坏或 workspace 忙时退出码 2）；doctor 默认对残留 ≥3600 秒的中断事务标 `stale`，该选项只改告警阈值 |
| `clear-all --yes` | 清空全部业务数据（不加 `--yes` 拒绝执行） |
| `namespace create <name>` / `namespace list` | 创建 / 列出命名空间；`default` 总是存在，列表带各命名空间的文档数（含归档） |
| `capability grant --label L --right read\|write\|confirm... --namespace NS... [--expires-at RFC3339]` | 签发能力令牌（明文只显示这一次；`list` 不回显 secret） |
| `capability list` / `capability revoke <token_id>` / `capability audit [--limit N]` | 查看公开元数据 / 撤销 / 查看访问审计 |

`knowledge update <doc_id>` 支持 `--category / --source / --provenance / --verified true|false / --confidence /
--clear-confidence / --tag / --clear-tags`；未传字段保持原值，`--tag` 传入时完整替换标签。
知识元数据中的证据链与外部 `vector` 更新使用 Rust API 的 `KnowledgeUpdate::evidence / vector / clear_vector`。

## 0.3.0–0.6.0 新增命令（已发布）

以下命令、参数与权限扩展来自 0.3.0–0.6.0，均已发布；0.2.1 的原有命令保持不变。

### 0.3 生命周期与回收

```bash
# 逻辑时钟 now 由宿主给；默认只预览，--apply 才软归档（不删除）
agfm -w project_001_memory remember "临时结论" --category project_facts --doc-id tmp_1 \
  --importance 2 --ttl 100 --last-reinforced-at 0
agfm -w project_001_memory lifecycle 25 --stale-after 10               # 预览：列出将归档的条目
agfm -w project_001_memory lifecycle 25 --stale-after 10 --apply       # 应用：status=archived，文件与全文保留
agfm -w project_001_memory recall "临时结论" --include-archived        # 默认检索跳过 archived
agfm -w project_001_memory knowledge reinforce tmp_1 --now 25          # 重要度 +1、锚点刷新、已归档则复活
```

- `remember` 新增 `--importance 1..5`、`--pinned`、`--ttl N`、`--last-reinforced-at N`。
- `recall` 新增 `--include-archived`。
- `knowledge` 新增 `reinforce <doc_id> --now N`；`update` 新增 `--importance / --pinned / --archive / --activate /
  --ttl / --clear-ttl`。
- 新命令：`lifecycle <now> --stale-after N [--archive-at-or-below 0..5，默认 1] [--keep-expired] [--apply]`。
  默认**只预览**；`--apply` 才软归档（保留全文，不删除）；`--keep-expired` 不按 TTL 归档。

### 0.4 通用事件记忆 Episode

```bash
# 时间 / 命名空间 / 参与者角色 / 直接因果 / 撤回与更正
agfm -w project_001_memory episode record "用户把部署窗口改到周三" --occurred-at 10 \
  --episode-id evt_1 --kind decision --importance 4 --role "user:actor" --tag deploy
agfm -w project_001_memory episode search "部署窗口" --participant user --role user:actor
agfm -w project_001_memory episode correct evt_1 --new-id evt_2 --reason "日期记错" --at 12 \
  "用户把部署窗口改到周四" --occurred-at 11 --kind decision --importance 4 --role "user:actor"
agfm -w project_001_memory episode search "部署窗口" --include-withdrawn   # 旧事件保留，默认检索隐藏
agfm -w project_001_memory episode consolidate --category project_facts --min-importance 4  # 显式巩固为知识
```

| 命令 | 作用 |
|---|---|
| `episode record\|get\|list\|search\|retract\|correct\|remove` | 通用事件记忆：`record <summary> --occurred-at N` 记录；`search <query>`（空 query 为浏览，可选 `--top-k N` 默认 10、`--namespace NS`、`--kind K`、可重复 `--participant P` / `--role P:R` / `--tag T`、`--location L`、`--from N`、`--to N`、`--min-importance N`、`--include-withdrawn`；过滤 AND，重复标签为 AND）；`retract <id> --reason R --at N`；`correct <id> [--new-id ID] --reason R --at N <新 summary> --occurred-at N` |
| `episode consolidate --category C [--min-importance N，默认 4] [--namespace NS] [--kind K]... [--from N] [--to N] [--max-items N，默认 20]` | 显式把重要 Active Episode 的摘要巩固为知识；走冲突闸门，不自动确认、不调用 LLM；**宿主命令**，不接受 `--token` |

### 0.5 概念关系图

```bash
# 概念 / 关系 / 知识引用 / 有界多跳联想
agfm -w project_001_memory graph concept upsert deploy "Deploy Service" --alias deploy
agfm -w project_001_memory graph concept upsert server "Server"
agfm -w project_001_memory graph relation add deploy server --kind runs_on --weight 0.8
agfm -w project_001_memory remember "Deploy service runs on server" --category ops --doc-id deploy_doc --concept deploy
agfm -w project_001_memory graph associate "deploy" --max-hops 2 --top-k 5  # 概念路径 + 关联知识
```

| 命令 | 作用 |
|---|---|
| `graph concept upsert\|get\|list\|remove` | 概念节点：`upsert <id> <name> [--namespace NS] [--alias A]... [--description D]`；`remove` 会级联删关系（知识引用变为不可达） |
| `graph relation add\|get\|list\|remove` | 关系：`add <from> <to> --kind K [--weight W] [--note N]`；同一 `(from, kind, to)` 再次提交是更新；`remove <relation_id>` 按精确 ID |
| `graph associate <query> [--top-k N，默认 10] [--max-hops N，默认 2] [--hop-decay F，默认 0.5] [--min-score F，默认 0.05] [--seed ID]... [--relation-kind K]... [--namespace NS] [--include-archived]` | 有界多跳联想：种子 + 带分数的概念路径 + 引用了已到达概念的最终知识（默认只 Active） |

- `remember` 新增 `--concept ID`（可重复）；`knowledge update` 新增 `--concept / --clear-concepts`。
- `graph concept … / graph relation … / graph associate` 同样受 `--token` / `AGFM_TOKEN` 约束（见下）。

### 0.6 全量记忆检查点与时间线分支

```bash
# 全量检查点不是普通 snapshot：它保存 / 恢复全部业务层（不含 access/ 保护域）
agfm -w project_001_memory checkpoint create before_deploy --message "部署前基线"
agfm -w project_001_memory checkpoint list
agfm -w project_001_memory checkpoint branches

# 默认先自动保存当前状态，再回到目标所属分支 / 检查点
agfm -w project_001_memory checkpoint restore before_deploy
# 从目标状态创建并切换到新分支；--no-save 关闭自动保护检查点
agfm -w project_001_memory checkpoint restore before_deploy --branch what-if --no-save
agfm -w project_001_memory checkpoint delete <checkpoint_id>
```

| 命令 | 作用 |
|---|---|
| `checkpoint list` | 按创建序号列出全量检查点（`--json` 输出完整 `MemoryCheckpoint` 数组） |
| `checkpoint create <name> [--message M]` | 保存当前全部业务层；`name` 可重复，按名称查找取最新 |
| `checkpoint restore <target> [--branch NEW] [--no-save]` | 恢复全部业务层并重建内存索引；`--branch` 从目标状态创建并切换到新分支；默认先保存 `before-restore-<目标名称>` 保护检查点，`--no-save` 关闭 |
| `checkpoint branches` | 列出时间线分支、当前活动分支与各分支头（`--json` 输出 `{active_branch, branches}`） |
| `checkpoint delete <checkpoint_id>` | 删除精确 ID；仍是分支头或其它检查点父节点时拒绝 |

`checkpoint` 是**宿主命令**：`--token` / `AGFM_TOKEN` 不能授权它。`stats` 输出新增
`memory_checkpoints / memory_branches / memory_branch`；`doctor` 会检查
`memory_checkpoints` 层和 `.agfm-restore-tx` 残留。

### 0.8 workspace 实际占用观测

| 命令 | 作用 |
|---|---|
| `usage` | 递归扫描 workspace 常规文件，输出总字节数与 13 个固定区域；`--json` 输出 `WorkspaceUsage { total_bytes, by_area }`。只读观测、不是配额，不会拒绝写入 |
| `recover` | 仅对已初始化的 workspace：正常打开并关闭以完成中断事务恢复，报告打开前发现的残留后重新体检。`--json` 输出 `RecoverReport { recovered_transactions, report }`；0 健康 / 2 仍有问题 / 1 失败；不接受令牌。`doctor` 仍只读 |

`usage` 包含检查点副本、事务残留、日志与未归类 `other`，不跟随符号链接；数值是文件逻辑长度，不是磁盘分配块。
与 `stats` 不同：`stats` 是业务记录数量，`usage` 是实际文件字节。`usage` 是**宿主命令**，带 `--token` / `AGFM_TOKEN`
会被拒绝；它会在不存在的 workspace 上创建空目录结构（与 `stats` 相同）。

`doctor` 的成功扫描报告也带同一 `workspace_usage` 快照：`doctor --json` 的 `DoctorReport.workspace_usage` 为
`{"total_bytes":...,"by_area":{...}}`，默认输出在健康 / 问题列表之后追加一行 `workspace 实际占用: <total_bytes> 字节`。
活跃写者（`busy: true`）、锁探测失败或 workspace 不是可读目录时该字段为 `null`；占用统计失败会进入 `issues`。
`issues` 每条带 `layer / path / line / message / age_seconds / stale`；只有 `transactions` 问题会填年龄与 `stale`。
年龄优先取事务清单的 RFC 3339 `created_at`，否则取事务目录 mtime；`stale=true` 表示年龄达到阈值（默认 3600 秒，
`doctor --stale-transactions-after 0` 可让有可读年龄的残留立即标 stale）。它只是告警标记，不清理、不改变健康判定。

`recover` 是显式的事务恢复入口：`doctor` 只报告 `.agfm-restore-tx` / `.agfm-clear-tx` / `.agfm-batch-tx` 残留；
`recover` 用当前版本正常打开并关闭 workspace（与任何其它会打开 workspace 的命令相同，会完成恢复并可能升级
schema），再重新体检。它要求 workspace 已初始化，未初始化时返回运行期错误且不创建目录；仍活跃的写者会按普通
打开失败处理。它不做定时 / 阈值清理，也不忽略 `doctor` 报告的其它损坏。

`recover --json` 输出 `RecoverReport`。下面是字段形状示意（数值是示例；成功打开并体检的 workspace 至少计入 `meta.json`，
`workspace_usage` 不会是 `null`，`by_area` 始终有 13 个键）：

```json
{
  "recovered_transactions": [
    { "layer": "transactions", "path": ".agfm-batch-tx/...", "line": null, "message": "...", "age_seconds": 42, "stale": false }
  ],
  "report": {
    "healthy": true,
    "busy": false,
    "checked_files": 1,
    "issues": [],
    "workspace_usage": {
      "total_bytes": 512,
      "by_area": {
        "knowledge": 0, "episodes": 0, "graph": 0, "staging": 0,
        "archival": 0, "snapshots": 0, "checkpoints": 0, "workflow": 0,
        "access": 0, "context": 0, "metadata": 512, "transactions": 0, "other": 0
      }
    }
  }
}
```

`recovered_transactions` 是打开前只读体检中 `layer == "transactions"` 的问题清单（随后由正常打开完成恢复 / 清理）；
没有残留时为 `[]`，不是持久化恢复日志。打开失败时命令只输出普通错误。健康 / 退出码由 `report` 决定，
因此 `--json` 调用方应读取 `report.healthy`（或退出码），不是顶层的 `healthy`。人类输出先列出清理前的残留路径，
再打印恢复后的体检结果。

### 0.9 预算证据回忆

`evidence` 的 `--token-budget` 必填且大于 0；输出条目的 `token_estimate` 按核心 `util::estimate_tokens(text)` 估算正文，
元数据与引用不计入，`used_tokens <= token_budget`。默认四路全开；`--no-passages` / `--no-episodes` / `--no-graph` 可关闭对应通道，
整条知识始终参与。`--now` 与 `--recency-half-life` 都提供时才计算新鲜度；两者都是逻辑时钟，不读取系统时间。
`--tag` 对所有通道为 trim 后精确 AND，不支持旧 `recall` 的 `--category`；可选的分类限定请用 `recall`，或在宿主用窄候选完成选择。

```bash
agfm evidence "部署窗口" --token-budget 1200 --top-k 8 --namespace ops --no-graph \
  --now 100 --recency-half-life 50 --json
```

`--json` 顶层就是 `EvidencePack`（不是数组，也不套 `hits`）：`query / token_budget / used_tokens / remaining_tokens / weights /
candidates_considered / omitted_by_budget / omitted_by_limit / omitted_duplicates / items`。每个 item 有
`kind`（`knowledge / passage / episode / graph_knowledge`）、`text`、`token_estimate`、`score`、`reasons`、`citation`，
图关联另有 `matched_concepts / graph_path`。人类模式首先打印预算与四项计数摘要，再逐条打印分数、引用 / 字节偏移、理由与正文。
打分、去重、贪心与估算限制见 [使用手册第 15 节](USAGE.md#15-预算证据回忆090)。
CLI 不暴露核心的 `weights`、外部 `query_vector` 或图显式种子；需要这些时用 Rust API / 协议 `recall_evidence`。
带 `--token` / `AGFM_TOKEN` 时 `evidence` 属于令牌可用命令白名单，未指定命名空间只取可读集合；显式指定无权命名空间返回
`PermissionDenied`（运行期退出码 1），不输出隐藏计数。无效预算等 `InvalidInput` 同样是运行期退出码 1。

### 0.10 派生记忆证据审计与隔离

`agfm derived audit` 只读，输出 `scanned_documents / episode_references_checked / active_references / affected`；每个 affected 带
`doc_id / namespace / category / status / evidence`，每条 issue 是 `{episode_id,state,superseded_by?}`，`state` 为
`retracted / superseded / missing`。重复的 Episode 引用只报一个问题；无 Episode 证据的普通知识不受影响。

`agfm derived quarantine` 重新审计后只归档 affected 中仍为 `active` 的文档，JSON 为
`{audit, quarantined, already_archived}`，其中 `audit` 是动作前快照。它不改正文、证据、verified、confidence、重要度，
不删除 Episode，不自动改写；恢复用协议 / Rust 的知识元数据激活，恢复不修补证据，所以再次审计仍会命中。
再次运行 quarantine 通常得到空 `quarantined` 与相应的 `already_archived`，不会重复递增 revision。
逐文档写入而并非跨文档事务；失败后安全重试会跳过已完成项。两者是宿主管理命令，带 `--token` / `AGFM_TOKEN` 会被拒绝（退出码 1）。
核心行为、公式外的边界与示例见 [使用手册第 16 节](USAGE.md#16-派生记忆证据审计与显式隔离0100)。

### 0.11 未发布：主张时间线、确定性维护与定向擦除

**状态：当前本地源码 0.11.0，未发布；不要用这些命令的当前行为替代 0.10.0 稳定参考。** 磁盘 schema 7，打开 schema 6 时由既有流程升级；
0.10.0 及更早二进制拒绝更高 schema，升级前备份。协议 v10 新增 `claim_timeline` / `run_maintenance` / `erase_knowledge`，
`remember` 支持 `claim_key / valid_from / valid_until / supersedes`，`recall / passage / evidence` 支持 `--as-of`。

- `remember ... --claim-key K --valid-from N --valid-until M --supersedes PREV`：区间左闭右开，逻辑值由宿主提供。
  同一命名空间 / 规范化槽位只允许一条当前链尾；后续新断言只能指向链尾，不能分支、回指旧版或跨命名空间。显式取代不再额外要
  `--confirm` 绕过相似冲突；旧正文不原地改写。`--supersedes` 要求 `--claim-key` 与 `--valid-from`。
- `recall / passage / evidence ... --as-of T`：只取该时刻有效且未被已生效取代遮蔽的知识 / passage / 图关联候选。默认无 `as_of` 时
  仍隐藏已取代旧版。`timeline` 不看逻辑时钟，返回完整链（如不存在则为空数组）。
- `maintain --policy FILE`：策略是完整 JSON（不省略会默认；`consolidation` 可用 null，`lifecycle` 可用 null 或完整三字段对象）。
  先隔离失效派生知识，再显式巩固 Episode，再生命周期软归档；不会读系统时钟 / 调模型 / 启动线程，不自动确认冲突、不硬删除。
  非全局事务，失败可重试。协议同类命令 `run_maintenance` 使用相同字段。
- `erase DOC_ID`：不可逆。删除活文档、脱去其它知识证据引用、清空指向它的 `supersedes` 反向引用；含目标标识的快照 / 检查点副本
  以及 staging / archival / 审计 / 上下文 / Episode / 图 / workflow 日志采用整份或整类保护性清除。所有数量、删除对象与
  `residual_files` 都在 JSON 中；报告不干净时输出仍有效但退出码为 **3**，不会伪称完整成功。重复调用安全。
  它不能控制 workspace 外的备份 / 导出 / 系统日志；未知文件残留必须由宿主清除后再运行。所有新命令不接受 `--token` / `AGFM_TOKEN`。

核心语义、限制和返回类型字段见 [使用手册第 17 节](USAGE.md#17-0110-未发布增量主张时间维护质量与擦除)。

## 令牌与命名空间

全局 `--token <TOKEN>`（或环境变量 `AGFM_TOKEN`，帮助输出中隐藏其值）让命令以令牌身份运行。

- **0.2.1 已发布**：`remember / recall / knowledge list|get|confirm|update|remove` 可在令牌权利与命名空间范围内运行；
  `remember / recall / knowledge list` 另支持 `--namespace <NS>` 过滤（宿主全权时按命名空间筛选；带令牌时还需该命名空间在授权范围内）。
- **0.3.0–0.6.0 新增**：`knowledge reinforce` 与 Episode / 概念图命令也接受令牌；
  `episode get|list|search|record|retract|correct|remove` 按事件命名空间校验；`graph concept … / graph relation … / graph associate`
  按概念 / 关系自身命名空间校验。
- 宿主命令 `episode consolidate`、`lifecycle`、`checkpoint` 与 `knowledge build-passage-index` 带令牌会被拒绝；其它非知识命令带令牌也会被拒绝
  （`PermissionDenied`，退出码 1）——staging / 快照 / 上下文等仍是宿主私有。
- 带令牌的 `recall --json` 输出 `{"hits":[...],"hidden":N}`；不带令牌仍是原来的命中数组。`hidden` 是在未授权命名空间里
  按同一检索模式本应命中的条数，只给数量、不泄露正文。
- 带令牌的 `episode search --json` 同样输出 `{"hits":[...],"hidden":N}`；事件字段与知识一样按 `namespace` 隔离。
- 带令牌的 `graph associate --json` 只包含可读命名空间的概念路径与知识，不提供 hidden 计数（也不包含未授权内容）。
