# 真实模型闭环观测

这里是一次性、可复现的端到端观测，不是 Rust 示例、CI 门禁、模型排行榜或生产 SLA。它回答：
**AGFM 召回的证据经过真实模型阅读后，最终答案是否可用。**

## 语料与信任映射

`real-model-qa.json` 在 2026-12-30 派生自同作者的 `dsh-ai-for-memory` 20 题答案基准（MIT）：
41 条记忆、20 条查询；查询按 exact / paraphrase / trap / provenance 分类，使用原有的确定性关键词与正则 rubric。

原基准给一部分已知错误的干扰说法也标了 `verified: true`。AGFM 对已确认知识给予最高 trust，不能把这个标签原样搬过来，
否则等于要求它把互相矛盾的说法同时当成已确认事实。这里的适配是：

- 每条查询真正的权威目标共 9 个文档，只有它们写成 verified user knowledge；
- 其余 32 条（包括原语料中标为 verified 的干扰项）一律写成未确认的 model 自述、confidence 0.5；
- 这是针对信任边界的压力测试，不是对原项目知识真实性的断言，也不覆盖长期时间演进或多轮自动提炼。

## 复现

先在 Basalt-Ada 启动你常用的 Qwen4 2.000 bpw 服务（OpenAI 兼容别名 `qwen4`），然后从 AGFM Core 根目录运行：

```bash
cargo build --locked --bin agfm
node scripts/real-model-loop.mjs --help

node scripts/real-model-loop.mjs --chat-base=http://127.0.0.1:8080 --chat-model=qwen4 \
  --modes=retrieved --min-trust=1.0 --top-k=5 --token-budget=1200 \
  --out=benchmarks/results/qwen4-2.000bpw-min-trust-1.0.json

node scripts/real-model-loop.mjs --chat-base=http://127.0.0.1:8080 --chat-model=qwen4 \
  --modes=retrieved --min-trust=0 --top-k=5 --token-budget=1200 \
  --out=benchmarks/results/qwen4-2.000bpw-min-trust-0.json

node scripts/real-model-loop.mjs --suite=dialogue --chat-base=http://127.0.0.1:8080 --chat-model=qwen4 \
  --min-trust=1.0 --top-k=5 --token-budget=1200 \
  --out=benchmarks/results/qwen4-2.000bpw-dialogue.json
```

脚本通过 AGFM CLI 在随机临时 workspace 写入语料、取证据、清理目录，不读真实用户 workspace，也不下载或启动模型。
它要求 Node 18+ 与一个已运行服务。默认 `temperature=0`、`reasoning_effort=none`、`max_tokens=256`；服务端仍可能因实现、量化或批处理
产生逐次差异，所以报告必须连同日期、模型和选项保存。

## 本次观测（2026-12-30）

模型：Basalt-Ada `Qwen4-35B-A3B-Uncensored-STQ-2.000bpw-6GB-8GB.basalt`，别名 `qwen4`，RTX 4060 Laptop 8GB。
运行期间有无关解压任务占内存，服务用 `--resident-budget-gib 4 --max-running 1` 才越过 RAM 下限；延迟不用于比较性能。
两组均保留 20 题、top-k 5、证据估算预算 1200：

| 指标 | `min-trust=0`（旧默认） | `min-trust=1.0`（新下限） |
|---|---:|---:|
| 证据命中目标 | 20/20 | 20/20 |
| 原始确定性 rubric 答对 | 5/20 | 19/20 |
| 回答“不知道” | 1 | 0 |
| Qwen prompt tokens 合计 | 8104 | 6883 |
| Qwen completion tokens 合计 | 2392 | 1061 |
| AGFM 报告的证据估算 tokens 合计 | 1671 | 1402 |

两个完整报告在 [`results/qwen4-2.000bpw-min-trust-0.json`](results/qwen4-2.000bpw-min-trust-0.json) 与
[`results/qwen4-2.000bpw-min-trust-1.0.json`](results/qwen4-2.000bpw-min-trust-1.0.json)，含逐题答案、证据、分数、引用、finish reason、耗时与用量。

**如何读这组数字：**

- 命中已经很好，瓶颈不是“有没有取到目标”，而是默认证据包把高信任事实与低信任干扰说法一并交给模型。模型经常能指出后者未确认，
  却仍在解释里复述错误值；rubric 对非否定语境中的禁止词判错，因此原始答对率大幅偏低。这不能解读为模型真实知识只有 5/20，
  也不是统计显著的模型能力结论。
- 过滤后的 19/20 中，唯一 `REVIEW` 是 `q-mcp-exact`：回答“MCP 出口默认处于关闭状态”并正确给出 Bearer 规则，
  事实正确；rubric 只匹配“默认关闭/默认不开启”，漏了“默认处于关闭状态”。人工复核该题正确，但原始判分未改。
- 过滤前确实出现过把未确认错误说法当结论的回答。例如 `q-cleanup-exact` 先把未确认的
  “restore 整份注入、不受预算限制”写成补充要点，与同一回答里的正确说明冲突；过滤后该题只依据已确认事实，结论与限制均正确。
  因此这里修的是**信任输入边界与可用的检索选项**，不是让模型更会回答或改 rubric 追分。
- `min-trust=1.0` 会排除未确认 user / authored / model 知识及 Episode；这是显式 opt-in，缺省 0.0 保持旧行为。
  当问题需要依赖未确认线索时不要用 1.0；可考虑更低的数值阈值，并在宿主提示中保留不确定性。
- 过滤在 top-k 与预算之前执行，所以不是“先取五条再删掉低信任项”。本次 66 个实际注入项 trust 均为 1.0。
  这些是单次本机观测，不能证明所有模型、所有语料或所有内存压力下均稳定。

## 跨轮写入、更正与历史回查

[`results/qwen4-2.000bpw-dialogue.json`](results/qwen4-2.000bpw-dialogue.json) 是隔离 workspace 的三轮真实调用。
宿主脚本像真实应用一样把用户陈述写成 verified 事实，随后用 `--claim-key`、`--valid-from`、`--supersedes` 写入经过用户确认的更正；
这不是模型自主抽取记忆，也不声称测了自动提炼准确率。

1. 写入项目代号“赤鸮”和发布窗口“每周三21:00”；问两者，qwen4 答对。证据只有 `dialogue-codename` 与 `dialogue-window-v1`。
2. 写入“从下周起改为每周四22:00”（`valid_from=20`，取代 v1）；默认查询只返回 `dialogue-window-v2` 与代号，qwen4 答“每周四22:00”。
3. 在同一 workspace 用 `as_of=15` 回查，证据只返回旧版 `dialogue-window-v1` 与代号，qwen4 答“每周三21:00”。

三次模型请求都只带系统规则、当前证据包和本题；没有传任何先前 user / assistant 消息。也就是说，跨轮信息只能来自 AGFM。
第 2 轮证据没有旧版 v1，第 3 轮没有新版 v2；模型两次正确区分“现在是周四、调整前是周三”。
报告保留每轮完整回答、证据与 token 用量。该场景只证明这条写入→取代→当前/历史召回→模型作答链能运行，
不证明模型能自动决定何时 supersede，也不覆盖时间区间之外的所有时序边界。

## 无限续聊：自动淘汰、流水取回、清空快照与恢复

[`results/qwen4-2.000bpw-continuation.json`](results/qwen4-2.000bpw-continuation.json) 使用 Core 的 `stage` / `ContextWindow` /
`context clear` / `snapshot restore`，不再走 knowledge 或 `recall_evidence`。复现：

```bash
node scripts/real-model-continuation.mjs --chat-base=http://127.0.0.1:8080 --chat-model=qwen4 \
  --context-max-tokens=360 --eviction-ratio=0.5 \
  --out=benchmarks/results/qwen4-2.000bpw-continuation.json
```

模型每次只收到系统规则与 Core 当前活动窗口，**不发送任何聊天历史数组，也没有使用 session**。每轮 user 原文和 assistant 回答都经
`stage state --source user|assistant` 写入 Core；助手答案来自真实 qwen4。场景先告知合成暗号 `AMBER-7391`，随后用十八个仅要求确认
“收到N”的轮次推动窗口滚动。这一轮观测全部 14 项检查通过：

1. 淘汰前窗口用量到 **354/360**，条目 37；把第 19 轮助手回答写回时自动淘汰最旧部分，降到 **177/360**、19 条。此时
   `context show` 已无暗号；仅向模型提供该窗口，它回答“不知道”，没有靠隐藏的聊天历史说出旧内容。
2. 完整 staging 仍可经 Core `log` 读回 **38 条**记录，第一条用户发言逐字等于最初输入。`archive` 将这 38 条归档，
   `skipped=0 / failed=0`，归档 JSONL 中也实际含暗号。恢复步骤使用的是 Core 从 staging 读回的旧记录；归档副本只做了落盘核对，
   没有调用专门的归档语义检索（Core 当前也没有这种检索 API）。
3. 宿主把该旧记录经 `context add --source history-recall` 放回窗口；真实 prompt 此时 534 tokens，模型答出 `AMBER-7391`。
   这是宿主显式挑选并重注历史，不是 Core 自动找出旧话，也不是模型自动从无限历史中搜索。
4. `context clear` 清空前有 **266 tokens / 23 条**；默认生成 `before_context_clear_*` 快照，清后为 0 / 0。只给空窗口加新问题，
   qwen4 回答“不知道”。`snapshot restore` 后 token / 条目 / 原文与清空前逐项完全相等，暗号回到窗口；新进程再把同一问题 stage 进去，
   模型答出 `AMBER-7391`。
5. 恢复后继续一轮新对话，模型答“继续正常”。共 **24 次模型调用**、**189 次独立 Core CLI 调用**；每次 CLI 调用都重新打开磁盘 workspace，
   所以覆盖了 Core 宿主进程重启后的状态恢复。没有重启 qwen4 服务、操作系统或磁盘。

预算：Core 窗口显式设为 360 估算 tokens，24 次实际请求中 Core 的峰值观测是 **354**，全部不超过上限。真实模型侧最大 prompt 为
**719 tokens**，`max_tokens=96`，最坏总计 815，远低于本次 Basalt 服务 `max_context=32768`；这里 Core 估算只用于活动窗口，实际模型
用量由服务返回的 `usage.prompt_tokens` 核对。延迟和 token 总量仅属本次本机观测，不用于性能比较。

保证边界：这是有界热点窗口 + 完整落盘流水 + 显式恢复的续聊验收，不是“任意长提示”。Core 不自动从全部旧流水选回相关内容，
宿主需检索 / 选取 / 重注或提炼知识；`restore_snapshot` 是整体替换，不是增量合并；默认 staging 清理策略和磁盘寿命仍由宿主运维。

## 其他真实宿主能力：冲突、分支、擦除、图和 Episode

[`results/qwen4-2.000bpw-features.json`](results/qwen4-2.000bpw-features.json) 在五个独立临时 workspace 中执行，
均为真实 qwen4，共 **14 次模型调用、42 次 Core CLI 调用**，**26 项检查全部通过**。复现：

```bash
node scripts/real-model-features.mjs --chat-base=http://127.0.0.1:8080 --chat-model=qwen4 \
  --out=benchmarks/results/qwen4-2.000bpw-features.json
```

1. **冲突闸门与确认更正（6 项）**：验证知识“生产部署主端口是 8300”时，模型答对 8300。写入同 doc_id 的新值 9400 而不确认，
   CLI 退出码 3、`status=needs_confirmation`、`conflict_reason=existing_doc_id`，模型仍只答 8300。带 `--confirm` 后 revision 变 2，
   存储正文是 9400，变更历史的 `previous_text` 保留 8300；模型改答 9400。Core 没有静默覆盖冲突主张。
2. **检查点、回退与分支（7 项）**：`stable` 时在 `main` 创建检查点，随后改成 `canary`，模型答 canary。用目标检查点加
   `--branch rollback` 恢复后，模型答 stable，原 `main` 头仍保留包含 canary 的自动保护检查点。在 rollback 再改成 beta，模型答 beta；
   恢复 main 的保护检查点后又答 canary。这里是整套业务状态恢复，不是只回滚知识表。
3. **定向硬擦除（6 项）**：写入已验证秘密文档并 stage 一份含 doc_id 的原文、记录一个含 doc_id 的 Episode；擦除前证据有
   knowledge + episode，模型答 `VIOLET-42`。`erase secret-doc` 返回 `doc_removed=true`、`verified_clean=true`、
   `residual_files=[]`；报告清除 staging 文件 1 个、context 条目 18 个，并清除含目标 ID 的 Episode 历史。擦除后证据为空，
   模型答“不知道”，扫描 workspace 四个余留文件未再找到暗号。另放一个 Core 不认识的 `unknown-export.json` 含第二目标 ID，
   再擦除时退出码 3、`verified_clean=false`、`residual_files=["unknown-export.json"]`，且仍如实报告目标知识已删除。
   这证明擦除覆盖 Core 管理的副本，不是声称能删除外部备份。
4. **图关联证据（3 项，发现一个宿主集成要求）**：概念 ATLAS-7 经 `depends_on` 关系连到 HERMES-9，已验证知识只写
   “HERMES-9 的撤离路线是沿蓝色通风井前行”，与查询没有可用词面交集。用 BM25 并关闭 Episode 后启用图，证据包仅返回一条
   `graph_knowledge`：doc=`hermes-route`、reasons 含 `graph_association`、matched_concepts=`hermes-bundle`、
   graph_path=`atlas-mission → hermes-bundle`；关闭图则证据为零、模型答“不知道”。qwen4 最终能答“HERMES-9，沿蓝色通风井”，
   但初次测试时它只看到内部 concept ID 就拒绝作答。宿主又经 Core 的 `graph concept list` / `graph relation list` 解码为
   `ATLAS-7 -[depends_on, weight=0.9]-> HERMES-9` 后才正确使用。**结论：图召回有效，但 evidence pack 给的是机器 ID 和路径，
   模型宿主需要把节点名称、关系类型和说明一并解析进提示；直接把 JSON ID 丢给模型不足以稳定使用。**
5. **Episode 使用与撤回（4 项）**：活动 Episode 含“蓝鲸项目在三月十七日发生数据库锁死事件，值班工程师林夏确认原因是迁移脚本”。
   证据只为 `episode`、reason 含 `episode_match`；qwen4 正确答出日期和林夏。撤回后默认证据不再包含该 Episode，模型答“不知道”；
   `episode get` 仍保留原摘要与撤回原因，状态为 `retracted`。即默认使用面撤下，但历史可审计。

本次总计模型 prompt 3420 tokens、completion 307 tokens，延迟不用于性能比较。测试是单次受控场景，不是所有冲突阈值、复杂分支、
跨层引用或擦除残留的穷举。图证据的 ID 解码问题在宿主脚本中解决，本次没有为它改 Core 协议或证据 JSON；若要降低其他宿主的接入成本，
后续可考虑在 EvidenceItem 中附带概念显示名与关系说明，但那是接口扩展，不是本次已交付的保证。

## 长文档、能力令牌、生命周期与完整维护

[`results/qwen4-2.000bpw-knowledge-maintenance.json`](results/qwen4-2.000bpw-knowledge-maintenance.json) 是另外四个隔离 workspace
的真实 qwen4 验收：**14 次模型调用、42 次 Core CLI 调用，21 项检查全部通过**。复现：

```bash
node scripts/real-model-knowledge-maintenance.mjs --chat-base=http://127.0.0.1:8080 --chat-model=qwen4 \
  --out=benchmarks/results/qwen4-2.000bpw-knowledge-maintenance.json
```

1. **预算内 passage（3 项）**：一份 1355 字符的已验证维保手册完整知识估算 **855 tokens**，题目问主轴轴承润滑周期。
   `--token-budget 200 --passage-chars 160` 时，证据只含一条 **100 tokens** 的 passage，`reasons=passage_match`，
   字节范围 1680–2160，窗口实际包含“十七天”；完整知识因预算被省略。qwen4 回答“十七天”。这证明长文档可以降级取精确窗口，
   不是把整篇知识硬塞进去；预算单位仍是 Core 的近似估算。
2. **namespace / 能力令牌隔离（6 项）**：alpha 中放 `ALPHA-ONLY-314`，beta 中放 `BETA-SECRET-271`。仅授 alpha `read` 的令牌
   查询时证据只有 `alpha-doc`，模型只答 `ALPHA-ONLY-314`，证据 JSON 不含 beta 秘密；无令牌对照能看到两个 doc，模型也列出两者。
   显式请求 beta 被拒绝，撤销令牌后 query 再被拒绝。审计记录撤销及两次 denied。报告只保留 token_id / label / rights，
   不含令牌明文。
3. **TTL 生命周期（6 项）**：`SPRING-8` 带 TTL 与逻辑强化锚点，到期后 `lifecycle` 不加 `--apply` 只报告 `ttl_expired` 候选，
   知识仍 active，模型仍答对。实际 apply 后状态 archived，默认证据为空、模型答“不知道”；显式 `--include-archived`
   仍可召回并答对。`knowledge reinforce --now 200` 后状态 active、重要度 1→2、revision 3，默认证据和模型答案恢复。
   即预览是只读、遗忘是软归档、恢复需宿主显式动作。
4. **一次完整维护（6 项）**：先只巩固将撤回的 Episode，得到未验证的派生知识；撤回来源后，维护前 `derived audit` 报受影响，
   默认证据仍会使用旧“全量复制到磁带库”说法，说明失效不会自动传播。带策略调用 `maintain` 后，旧派生知识被软归档隔离
   并在默认证据中消失（归档仍可审计）；另一条活跃重要 Episode 被巩固为新的未验证知识，模型答“两把实体钥匙”；
   TTL 到期知识被归档，模型答“不知道”。同一策略重跑 `created=0 / quarantined=0 / lifecycle archived=0`，所有 revision 不变。
   这是 Core 文档明定的宿主义务：派生依赖失效后必须运行审计／隔离／维护；它不自动改写或证明派生知识。

本报告 14 次模型用量合计 prompt 2346、completion 257 tokens；仍是单次受控观测。

## 不需要模型的宿主治理冒烟

[`results/host-capabilities-smoke.json`](results/host-capabilities-smoke.json) 只用真实 CLI 与磁盘，**18 次调用、17 项全部通过**：

```bash
node scripts/host-capabilities-smoke.mjs --out=benchmarks/results/host-capabilities-smoke.json
```

- **决策结构闸门（6 项）**：低风险 auto approved；高风险缺正反理由为 `missing_sides`；有正反理由但可逆未给恢复路径为
  `missing_recovery`；给了可恢复路径才 approved；即使有恢复文字，`irreversible=true` 仍被 rejected；五次审查都落盘，
  workflow/reviews 有 5 条记录。
- **行为三态（4 项）**：注册为 in_progress → done → in_progress → retired，最终读取保留原 pattern / description；
  转换日志依次记录三条 from/to，旧状态没有丢失。
- **运维（7 项）**：`AGFM_WORKSPACE_ADMISSION_BYTES=1` 时真实写入退出 1、错误说明超写入门槛；撤掉门槛后可写。
  doctor 报 healthy、5 个受检文件，usage 总字节及分区与 doctor 完全一致，stats 反映 1 条知识、1 条 staging；
  recover 在健康 workspace 上退出 0、恢复事务 0 条；在隔离 workspace 的 staging 末尾故意追加坏 JSONL 后，doctor 退出 2，
  报 staging 第 2 行解析错误。这个测试证明检测，不会假装自动修复损坏行。

## 安全的“断电近似”：强制终止正在批写的进程

[`results/process-kill-recovery.json`](results/process-kill-recovery.json) 使用
[`examples/crash_writer.rs`](<../examples/crash_writer.rs>) 持续调用 Core 的 `write_batch`，每批 32 条独立知识，每条正文 512 字节随机字符、
不同 doc_id / category，并断言 32 条都是 `created`，避免近重复文本被冲突闸门要求确认而误当已写。每次新隔离 workspace 启动写进程后，
Node 监听到 `START`，在 0–1500ms 的 24 个时点发送 SIGKILL / Windows TerminateProcess，等进程和管道退出，再检查磁盘：

```bash
cargo build --locked --bin agfm --example crash_writer
node scripts/process-kill-recovery.mjs --out=benchmarks/results/process-kill-recovery.json
```

**24 次，9 项/次，共 216/216 项检查通过。** 观测到：

- 23/24 次强杀时磁盘上留有 `.agfm-batch-tx/<tx>/` 事务目录；其中观察到 `manifest.json` 已写为 `preparing`，也观察到 manifest
  尚未写入的时间窗。另外 1 次 kill 落在没有未收尾事务的时点，读回的是已提交完整批次。
- **12 次恢复前 live knowledge 不是 32 的倍数**（例如恢复前 61 条，恢复后 32），
  是真实进行到一半的批状态，不是只验证已经成功的写入。23 个事务目录都被 `recover` 处理并移除，单独运行 `doctor` 在所有存在
  事务目录的试验中均退出 2 并报 transactions 层问题；不存在事务的那次健康退出 0。
- 每次恢复后都重新 list：最终文档数必为 32 的整数倍（本次 0–128 条），ID 是连续的完整批次，无一缺失、半条、外来文档；
  正文前缀、随机 payload 长度、分类、verified / provenance / source 元数据全部完整。`stats.knowledge_docs` 与列表数一致，
  恢复后 doctor 健康且无 issue，最终 `.agfm-batch-tx` 被移除。
- 19 个试验在恢复前看到 write_atomic 的 `.agfm-tmp-*` 临时文件；它们没有进入知识索引，**恢复后全部为 0**，没有靠这些残片拼出文档。
  这只是本机强杀窗口的观测，不是声称任意时刻或任意文件系统都必然能清掉临时文件。

**边界（不能把它叫真断电）：** 强杀只终止进程，Windows 已把写入缓存在 OS 中，掉电会丢失的页缓存 / 磁盘写缓存本次仍在。
源码核对：`write_atomic` 顺序是临时文件 → 文件 `sync_all` → rename；`sync_parent_dir` 只在 Unix 使用并忽略失败，Windows 上是空实现。
本报告采集时的默认实现中，staging / archival / 审计等 JSONL 追加只 flush、不逐条 fsync；随后已将新写入默认改为
`sync_data`（见 [`OPERATIONS.md`](<../docs/OPERATIONS.md>)），但**没有为这次改动重新做或声称真实断电试验**，历史报告也
不追写为已验证。故本报告证明了**进程崩溃后批事务可恢复、文件不会半截解析**，没有证明断电后已 flush 数据、rename 元数据、
所有 JSONL、磁盘硬件或所有竞态都能不丢；也未做真实 OS 重启、断电或内核故障注入。

## 逐条 JSONL 同步的实测代价

[`results/jsonl-sync-cost.json`](results/jsonl-sync-cost.json) 是本机一次 release 构建观测；复现：

```bash
cargo build --release --locked --example jsonl_sync_bench
target/release/examples/jsonl_sync_bench --out benchmarks/results/jsonl-sync-cost.json
```

环境：Windows x86_64、Intel64 Family 6 Model 191 Stepping 2、20 个逻辑 CPU、release 构建，workspace 在 OS 临时目录。
5 轮交替顺序，直接追加每模式每轮 200 次（预热 10），Hub 流水每模式每轮 80 次（预热 5），每轮 / 模式用新临时目录；
`sync_data` 与 flush-only 均逐条返回后才计下一次。数值是每轮均值的 5 轮中位数，不把最大值当典型值。

| 操作 | flush-only 平均延迟 / 吞吐 | 默认逐条同步平均延迟 / 吞吐 | 同步带来的变化 |
|---|---:|---:|---:|
| 直接向已有 JSONL 追加一行 | 5.345 ms / 187.1 次每秒 | 7.705 ms / 129.8 次每秒 | 延迟约 **1.44 倍**，吞吐约 **69%** |
| `MemoryHub::stage_action` | 5.785 ms / 172.8 次每秒 | 7.513 ms / 133.1 次每秒 | 延迟约 **1.30 倍**，吞吐约 **77%** |

`stage_action` 在两种模式下都还包含上下文 JSON 的原子同步，所以它的差异不是纯 JSONL 开销；直接追加一行更接近纯 JSONL
增量。再独立运行一次得到直接追加延迟倍数约 1.37、stage 约 1.32，方向和量级一致。原始结果保留每轮均值、p50 / p95 / p99 与最大值的明细；
本机存在明显抖动（例如一次 flush-only stage 的最大值约 224 ms），这些数字**不是跨磁盘 SLA，也不是百万级负载或长期性能测试**。
它们只量化新默认在当前机器上的成本：约几十次每秒量级下，为每条已确认流水增加稳定存储屏障会降低吞吐约四分之一到三分之一；
吞吐敏感的宿主可显式关闭，但不能同时要求该模式提供掉电后已确认记录不丢的保证。

## 本地 token 预算与同义召回反例（2026-12-31）

[`basalt-qwen4-gaps-before.json`](results/basalt-qwen4-gaps-before.json) 与
[`basalt-qwen4-gaps-after.json`](results/basalt-qwen4-gaps-after.json) 使用同一套 Basalt-Ada 本地服务：模型
`Qwen4-35B-A3B-Abliterated-NVFP4.basalt`，别名 `qwen4`，RTX 4060 Laptop 8 GiB，本次启动 `max_context=131072`。
不是前面 2.000 bpw 报告的另一份权重。宿主服务已运行，脚本没有下载模型、另起进程或重启服务。

Before 是干净的 `67e4178`（0.11.1 已发布树）重新构建的二进制，After 是本次修改后的工作树；两者都通过同一套 AGFM CLI、
相同临时语料与相同 Basalt 请求。复现（`--agfm` 分别指向 before / after 构建）：

```bash
node scripts/basalt-local-gaps.mjs --chat-base=http://127.0.0.1:8080 --chat-model=qwen4 \
  --agfm=target/debug/agfm --out=benchmarks/results/basalt-qwen4-gaps-after.json
```

脚本从所测二进制的实际 `evidence` 返回读取 `token_estimate`，用同一服务的 `POST /tokenize`（`parse_special=false`）
量真实 token；不是仅凭文档公式在 JS 里重算。四道边界：

| 探针 | 修复前 | 修复后 | 说明 |
|---|---|---|---|
| 41 条既有 QA 记忆的正文估算 | 总估 **631**，Basalt 实际 **708**，**26** 条低估 | 总估 **1004**，实际仍 **708**，**0** 条低估 | 两条实际均独立调用 `/tokenize` 得到；新估算约高 42%，是安全余量，不是精确计数 |
| 最差旧例 `引擎默认监听 0.0.0.0:8080。` | 估 **7**、实际 **17** | 新公式估高，未再低估 | 旧公式把数字与点号当普通字符均摊 |
| 69 字符配置正文，预算 **22** | 估 **17**，返回 1 条；Basalt 实际需 **34** | 估 **44**，返回 0 条；实际仍只需 **34** | 修复前估算声称已用 17/22，真实正文却超预算 12；修复后不会用 22 的预算装入 |
| `recall_evidence`：已知事实 vs 同义改写 | 关键词对照返回 1 条并答对；同义改写 **0 候选 / 0 条**，模型答“不知道” | 完全相同 | `CEDAR-4817` 的事实是 “The emergency access credential for the cold archive is CEDAR-4817.”；改写问题是 “Which passcode unlocks your secondary strongroom now?”，没有可用词面交集，图通道关闭 |

同义探针还做了两个对照：不给证据时 qwen4 答“不知道”；直接给证据或原词查询经 Core 召回后都答出 `CEDAR-4817`。
因此这里测到的是 **Core 的词面／哈希检索缺口**，不是模型不会读证据。修复后 `lexicalParaphraseGap` 仍为 `true`；
需要语义召回时由宿主提供 embedding / rerank 或改写查询，Core 默认不暗藏另一个模型。

**已经补上宿主侧的可选修复路径：** 探针现在让同一 qwen4 只看用户问题，先把它展开成运维手册可能使用的一组检索词，再通过
CLI `--query-variant` 与原始问题交给 Core 的多查询融合。生成器没有看到存储事实或 Core 的证据，输出只当作检索输入，不当作答案。
最后一次报告生成的变体包含 `Current / Secondary / Strongroom / Access / Combination / Security / Code / Unlock / Entry /
Authorization / Vault / Passphrase`（原始换行形式见报告），原先 0 候选的原始查询与它融合后召回了 `paraphrase-fact`；
`candidates_considered=1` 是因为原查询入选项为空、变体入选项为目标一条，`hostExpansionRecoversParaphrase=true`。
qwen4 面对原始含歧义的改写问题曾在前几次运行因“cold archive”与“secondary strongroom”不能确定为同一地点而答“不知道”，
也有运行直接答对（报告中的 `answerUsedExpandedEvidence` 保留当次结果，最后一次为 `false`）。这里声称修复的是检索入口，
不保证小模型每次判断同义实体；
没有隐藏事实的扩展也会随模型运行波动，这次是单次观测；生产用应缓存改写、限制/过滤生成词并为额外模型调用计时。

多查询融合现在由 Core 完成而不是脚本只选扩展一路：`recall_evidence_with_query_variants` 保留原始查询，每个不同的变体分别按
原 `top_k` 召回（统一用宽松预算收集），然后跨查询按文档 / Episode 去重、取最高 `score.total`，最后在原 token 预算里只装入一次。
单元测试还覆盖了重复变体不增权、跨查询重复计入 `omitted_duplicates`、`top_k` 与硬预算同时生效，以及受限会话用越权变体也看不到
其他 namespace。融合的 `candidates_considered` 是各查询**入选项**的总出现次数，不是每个底层通道的原始候选总数。
脚本与 CLI 实际调用默认估算的融合入口；Rust 宿主可改用 `recall_evidence_with_query_variants_and_token_counter`：单元测试让
真实计数比估算更“贵”，同一 11-token 预算下默认估算装入多条，宿主计数只装入恰好 11 字符的 `alpha-doc`；共享正文跨最终
候选组只计数一次、非空零值按 1 处理，被计数项失败会终止整次融合。后续按需计数回归验证：单查询四个候选只要两个时回调只看到
最终两条；融合有两个不同最终候选但 `top_k=1` 时只为胜者计数，且被跳过的候选即使让回调报错也不影响成功；全部超预算时仍
为每个候选计数以完成预算判定，非空占位值不会泄漏到最终 `token_estimate`。这里验证的是回调接入、预算边界与调用范围，没有
把它说成新的 Basalt 实测或端到端延迟测量。

### 图路径从内部 ID 变为模型可读证据

同一次最终报告还加入了图关联回读。事实是 `HERMES-9 的撤离路线是沿蓝色通风井前行。`，只链接到 `hermes-bundle`；
关系为 `atlas-mission -[depends_on, weight=0.9, note=ATLAS-7 依赖备用方案]-> hermes-bundle`，问题只问 ATLAS-7 遇到麻烦该用哪套
备用方案。BM25 图通道召回了 `graph_knowledge`，原 JSON 仍是 `graph_path=["atlas-mission","hermes-bundle"]` 等机器 ID。

旧式仅带机器 ID 的提示，qwen4 答“不知道”。Core 的新 `evidence --prompt` 输出（实际见报告 `renderedPrompt`）：

```text
[evidence 1 | kind=graph_knowledge | trust=1.00 | document="hermes-route"]
HERMES-9 的撤离路线是沿蓝色通风井前行。
graph explanation: "ATLAS-7" -["depends_on" weight=0.900, note="ATLAS-7 依赖备用方案"]-> "HERMES-9"
```

第一次回读只显示名称、类型、方向、权重时，qwen4 已经能复述“ATLAS-7 依赖 HERMES-9”，但仍答“不知道”，因为提示没把
“备用方案”与 HERMES-9 连起来。把关系的 `note` 一并加入后，模型直接答“应该启用 HERMES-9 这套备用代号方案”。
最终 `graphPromptIsReadableAndModelUsesIt=true`，内部概念 ID 不出现在展示文本中。这个案例说明只把 ID 换成名字还不够：
关系说明可能承载任务所需的关键语义，不能省略。

可为模型渲染不等于把展示文本算进预算：`--prompt` 的标题、方向解释与备注没有计入 `used_tokens`；名称和备注虽转义以避免
换行伪造新证据块，仍是待宿主声明为“数据不是指令”的文本。旧的 `--json` 与线协议 v10 保持稳定 ID，不自动返回展示字段。

### 被淘汰的原始记录可以回找，但不会自动变成知识

最终报告新增 `rawHistoryRecoveryProbe`：探针通过真实 `stage` 写入“旧值班记录：ORCHID-7319 的备用联络通道是紫色风铃。”，
归档成功后用 `history-search ORCHID-7319 --limit 3 --json` 回找。报告显示扫描 2 条有效副本（staging 与 archival 各一条），
按 `dedup_id` 去重后只搜索 1 条，`duplicates_skipped=1`、`match_count=1`；命中选择归档副本并带引用：

```json
{
  "layer": "archival",
  "citation": {
    "file": "archival/action_logs.jsonl",
    "line": 2,
    "original_source_file": "staging/staging_20261231T1900.jsonl",
    "original_entry_index": 0
  }
}
```

不提供记录时 qwen4 答“不知道”；宿主把搜索返回的原始正文显式交给它后答“备用联络通道是紫色风铃”。这验证的是
**原始历史可回找、引用可核对、宿主可以决定重注**，不是 Core 自动恢复了模型上下文或把值班记录提炼成已验证知识。
`rawHistoryIsSearchableWithoutBecomingKnowledge=true` 与 `hostCanExplicitlyRecoverOldFactForModel=true` 只声称这条回找路径。
搜索是原始流水语料上的 BM25，不懂同义词；损坏行报告、只读磁盘字节不变、空 ID 不误合并、同分稳定排序和能力令牌拒绝都在
`tests/raw_history_search.rs` 覆盖。文件已归档但 staging 仍在时优先引用归档副本；归档留下的 `START_MARKER` 不算损坏或命中。

加预算后重跑真实报告：这次回找 `scanComplete=true`，实际读取 `939 / 33554432` 字节，检查 `3 / 50000` 条非空历史行，仍命中 1 条
归档引用并让 qwen4 在显式重注后答对。`tests/raw_history_search.rs` 还覆盖字节预算切在第二条 JSON 行中间时只保留已完整读取的
第一条、截开的半行不算损坏；记录预算不把未检查的第三条算进命中；预算恰好到 EOF 时仍为完整；零预算拒绝；很多坏行本身也
受非空行预算约束，`corrupt` 不会反向无限增长。CLI 在 `scan_complete=false` 时仍输出报告前缀但退出码为 2。这里的保证是
**单次扫描的读取与保留量有界并诚实标记截断**，不是新增了持久索引或语义检索。

<a id="宿主引擎缓存与-core-擦除协作2026-12-31"></a>
### 宿主引擎缓存与 Core 擦除协作（2026-12-31）

Core 的擦除测试已经证明知识、引用、快照、staging 等持久副本被清掉，但模型引擎的 KV／提示缓存是另一个资源。最终报告
[`basalt-host-erase-after.json`](results/basalt-host-erase-after.json) 用合成口令 `VERBENA-HOST-7319` 做了同机端到端验证：

1. 通过 Core 写入并 `evidence` 注入，Qwen4 答出 `VERBENA-HOST-7319`；此时活动 slot 已包含这条秘密的 KV。
2. **只调用 Basalt `POST /v1/cache/clear` 返回 200**，删除了 1 个 parked conversation、126 MiB RAM；但文档说明活动 slot 和
   实时 checkpoints 不清。随后续问的实际 `/metrics` 显示 `reused=134`，模型仍答出 `VERBENA-HOST-7319`。
3. 宿主脚本 `scripts/erase-with-basalt.mjs` 在显式 `--i-own-engine`（调用方先暂停全部流量）下依次执行 Core `erase`、
   Basalt clear、unload、load；破坏性动作前先把待处理意图写到 workspace 外。控制面确认 unload 后 `loaded=false`、重载后
   loaded=true；Core 报告 `verified_clean=true`，工作区 4 个余留文件无该口令。重载后不带证据的同一问题 `reused=0`，模型答
   “不知道”。完成后意图被删除，`--guard` 才退出 0 并允许恢复流量。

`scripts/basalt-host-erase-probe.mjs` 的十项检查最终全为 true，包括 `clearAloneLeftActivePrefixReused=true`、
`coreEraseClean=true`、`engineUnloadAndReloadConfirmedByControlPlane=true`、`guardReopensOnlyAfterConfirmedCompletion=true`
与 `freshEngineDoesNotKnowErasedSecret=true`。
这不是把 Core 的 `verified_clean` 改成“所有模型已遗忘”：适配器是可选 Basalt 专用宿主协作，必须独占引擎且只有唯一 loaded
模型；clear 与 unload 不是跨资源事务，意图记录的是宿主协作阶段，不是两边原子提交。卸载后默认保持不可用，`--reload` 才恢复
服务，失败必须继续持闸并用 `--resume` 重试。`models[].created`
重载后仍不变（报告保留 `modelMetadataTimestampWasStatic=true`），所以它是静态元数据，不是新引擎 ID；证据是控制面的
unloaded→loaded 确认和重载后实际 `reused=0`。这是控制面验证，不是对显存／交换页／硬件的取证清零，也不覆盖其它副本、其它
引擎、备份、系统日志或 trace。Core 仍未内建任何模型引擎依赖。

真模型探针验证的是完成流程和完成后 guard 放行。失败恢复另由 `node --test tests/js/host-erase-intent.test.mjs` 的八项本地
HTTP mock 测试覆盖：缺所有权／多 loaded 模型在写意图前拒绝；Core 失败保持 prepared；clear 失败停在 core_erased；unload
成功但回复丢失从 status 认出已卸载；reload 失败保持 guard；load 成功但回复丢失不重复加载；损坏或未知阶段状态失败关闭；
成功后删除意图并放行。**这是 0.11.2 当时的观测；0.11.3 起改为 completed 初始化标记和缺失失败关闭，见 0.11.2 当版勘误、0.11.3 发布说明与当前 OPERATIONS。**
测试检查真实磁盘状态文件、真实子进程 CLI guard 退出码和 mock 引擎调用次数。它没有在真 qwen4 上主动
杀进程，也不声称验证 Windows 断电后的目录元数据持久性；默认状态文件若被删除，guard 只能把“没有意图”当作无 pending。

Core 残留扫描的流式改造由 `src/erasure.rs` 两项单元测试覆盖：对原始 ID 与 JSON 转义 ID 分别用 1、2、3、7、31、127 字节
分块跨边界命中；实际文件在 64 KiB 边界前后放置转义 ID 能命中，两倍缓冲以上的无关文件不误报。原有五项擦除集成测试继续通过。
这里没有用内存剖析器测峰值，只验证实现不再整文件读取且匹配状态跨块正确；仍按文件全文做 I/O，不是内容索引或压缩流扫描。

doctor 的 JSONL 流式校验新增四项单元测试：小读取缓冲跨块仍保留正确行号并跳过空行；恰好等于单行上限可校验，超过一行只报
“未校验”而不再解析；超长纯空白被流式丢弃且不误报；带前导空白但超过上限的内容仍报告问题。现有 doctor 健康／损坏、busy 与
生命周期诊断集成测试继续通过。这里验证的是有界逐行缓冲和失败显式性，没有测量大日志体检耗时；超过 8 MiB 的合法单行会被
保守标为未校验而非坏 JSON，需要宿主自行拆分或另行检查，不能把这种不健康简单解释为数据损坏。

估算变保守也会改变活动窗口的淘汰时机。用新二进制复跑原有的真实 qwen4 续聊验收，
[`basalt-qwen4-continuation-after-token-fix.json`](results/basalt-qwen4-continuation-after-token-fix.json) 的 14 项检查全部通过：
第 9 轮开始时即淘汰到 190/360（旧估算下能多保留若干轮），窗口内旧暗号消失、模型答“不知道”；从 staging 显式重注后模型答出
`AMBER-7391`，清空、快照精确恢复、重启 Core 进程后继续对话也都正常。新报告共 14 次模型调用、109 次独立 CLI 调用，最大真实
prompt 385 tokens、输出上限 96，远低于服务 131072。没有重启 Basalt；这里的“重启”仍只指每个操作新建 Core 进程。

**如何读这组数字：**

- 这是当前机器、当前 Qwen4 权重的功能探针，不是模型排行榜、tokenizer 普适上界或统计置信区间。41 条语料也在校准集中，
  不能当作未见测试集；“零条低估”只描述本次读到的样本，不应推广为任意文本保证。
- 保守默认估算会浪费部分真实窗口；能拿到引擎 tokenizer 的 Rust 宿主应使用本轮新增的
  `recall_evidence_with_token_counter`。逐条正文计数仍不含模板、引用、分隔符、系统提示和输出，也不是拼接后整段的精确计数，
  宿主必须另留边界与输出余量。CLI 与线协议 v10 没有增加该回调，仍使用保守估算。
- 测试中改写问题一度共享了英文停词 `the`，旧 Core 竟能成功召回，说明“看起来是同义句”不等于“没有词面交集”；最终反例特意
  去除了停词重叠。还观察到 qwen4 对带有歧义的改写问题即使给证据也会偶发拒答，所以 oracle 对照改为同一事实的直接问法，
  不用模型拒答充当检索失败的证据。模型调用是单次观测，不是准确率测量。
- 有证据的修复包括预算低估、宿主侧扩展召回路径、图证据可读渲染、原始历史只读回找，以及可选 Basalt 宿主脚本协调引擎
  clear／unload／reload；没有把默认查询的语义检索、自动从原始流水提炼事实、自动重注旧上下文、多进程宿主并发或任意引擎
  的缓存治理说成 Core 已内建解决。

## 覆盖矩阵与未声称的保证

| 范围 | 真实验证入口 | 本次状态 |
|---|---|---|
| 证据信任排序 / `min_trust`、当前与历史主张、显式取代 | [min-trust 0](results/qwen4-2.000bpw-min-trust-0.json)、[min-trust 1](results/qwen4-2.000bpw-min-trust-1.0.json)、[dialogue](results/qwen4-2.000bpw-dialogue.json) | 真实 qwen4 |
| token 估算、预算超支与同义词零召回反例 | [before](results/basalt-qwen4-gaps-before.json)、[after](results/basalt-qwen4-gaps-after.json) | 真实 Basalt-Ada Qwen4；估算与宿主扩展＋融合路径已验；默认单查询仍词面 |
| 图关联证据的名称、方向、权重、备注回读 | [after 的 graphReadabilityProbe](results/basalt-qwen4-gaps-after.json) | 真实 qwen4；旧机器 ID 提示拒答，新 `--prompt` 答对 |
| 原始 staging／archival 的有界只读搜索、引用与显式重注 | [after 的 rawHistoryRecoveryProbe](results/basalt-qwen4-gaps-after.json)、`tests/raw_history_search.rs` | 真实 qwen4 与磁盘验证完整扫描和回找；自动门禁覆盖预算截断、坏行有界与 CLI 退出 2 |
| Core erase 与 Basalt 引擎 clear／unload／reload、durable intent／guard／resume | [basalt-host-erase-after](results/basalt-host-erase-after.json)、`node --test tests/js/host-erase-intent.test.mjs` | 真实 qwen4 与磁盘验证成功路径和 guard；八项 HTTP mock 故障注入验失败恢复，不声称断电保证 |
| 有界窗口、自动淘汰、staging / archival、清空快照、恢复与续聊 | [continuation](results/qwen4-2.000bpw-continuation.json) | 真实 qwen4 |
| 冲突确认、检查点分支、定向擦除、图关联、Episode 使用 / 撤回 | [features](results/qwen4-2.000bpw-features.json) | 真实 qwen4 |
| 预算 passage、namespace / token、TTL、软归档复活、派生隔离、Episode 巩固、完整维护 | [knowledge-maintenance](results/qwen4-2.000bpw-knowledge-maintenance.json) | 真实 qwen4 |
| 决策、行为、写入门槛、doctor / recover、stats / usage、坏行检测 | [host-capabilities](results/host-capabilities-smoke.json) | 真实 CLI / 磁盘，不调用模型 |
| 强制终止批写进程、未收尾事务、doctor / recover、整批原子恢复 | [process-kill-recovery](results/process-kill-recovery.json) | 真实 OS 进程强杀，不是断电 |
| 配额策略 / 批处理原子性、快照与线协议兼容、FFI 内存约定与错误边界、I/O 失败注入、进程锁、旧 schema 3/4/6 形状升级等 | `cargo test --workspace --locked`（0.11.3 的 stable debug／release 与 MSRV debug 各 49 个目标、335 项；0.11.2 发布时为 330 项，本版新增渲染越权、名称残留、快照身份、审计尾读与上下文计数五项回归；宿主 intent 的九项 Node 测试另计）；本次门禁全部通过 | 自动门禁，不逐项接真实模型 |

到这里，公开的主要命令族都有至少一条真实 CLI 运行证据；需要模型理解或使用记忆的路径都已接 qwen4，纯宿主治理走真实磁盘验证。
这不等于穷举所有参数组合、竞态、断电恢复、升级迁移或外部证据正确性；那些仍由 Rust 自动测试与各版发布说明定义边界。

**缺口审计：** [TEST_AUDIT.md](TEST_AUDIT.md) 记录了新增的 FFI 误用边界、真实 CLI `cleanup`、跨 OS
进程锁、schema 3/4/6 旧形状迁移、同步失败 / 只读文件回归和逐条同步实测，也逐项列出仍缺少真实验证的内容：物理断电 / 存储栈故障、真实磁盘满 / 内核 I/O 故障、
Linux / macOS 分支、C 内存安全工具、跨历史二进制的完整升级矩阵、大规模长期性能和非固定模型题集。没有 LLVM 行 / 分支
覆盖率数字，不把“330 项通过”写成全面覆盖。
