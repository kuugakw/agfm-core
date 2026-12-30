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
