# AGFM Core 示例

仓库有三个示例，分别用来认识 API、检查长期记忆回归、观察检索延迟。三个示范程序都会创建并清理自己的临时 workspace，不读写默认的
`agfm_core_data`。运行前先看[根 README](../README.md)的安装与版本状态。

| 示例 | 回答什么问题 | 不应拿来做什么 |
|---|---|---|
| `demo.rs` | 一个完整的读写、检索、Episode、图、快照等流程怎样串起来 | 不是生产接入模板，不覆盖每个安全边界 |
| `memory_quality.rs` | 当前 0.11.0 预览在固定长期记忆语料上的回归不变量是否仍成立 | 不是语义质量裁判、排行榜或生产 SLA |
| `retrieval_bench.rs` | 合成语料下三种本地检索模式的延迟量级 | 不是真实语料吞吐、持续压测或固定性能承诺 |

## demo

```bash
cargo run --example demo --locked
```

在 `tempfile::tempdir()` 创建的临时目录里从 `MemoryHub::open` 开始，遍历主要层：过程与知识、检索、Episode / 图、快照、受控写入等。
适合边读源码边运行，不会修改你现有的 workspace。API 的规范说明在[使用手册](../docs/USAGE.md)，不要仅凭 demo 推断默认规则。

## memory_quality

```bash
cargo run --example memory_quality --locked -- --json
```

这是 **0.11.0 未发布预览**的固定语料基准，契约版本 `agfm-memory-quality-v1`。它创建随机命名的空临时目录，通过公开 API 写入时间主张、噪声、
权威事实、未验证模型投毒和 Episode 更正场景，再做带 / 不带时间点的检索、证据回忆与维护重试。结束后删除自己的临时目录，不读取真实 workspace。
失败时退出码为 1；不带 `--json` 输出简短指标。

健康基线不是“零遗漏”：固定语料有一个故意未记录的探针，健康时 `correct_injections=4 / expected_fact_checks=5 / omissions=1`。
过时复用、更正后复发、投毒排在可信事实之前都应保持 0。`noise_rate_bps=6667` 是固定语料中 8/12 个注入项为无关项的真实观测，不应隐藏。
完整解释见[质量基准](../docs/preview-agfm-core-v0.11.0.md#3-可重复的记忆质量基准)。

## retrieval_bench

```bash
cargo run --release --example retrieval_bench --locked -- [docs=2000] [queries=100] [top_k=10] [conflict_threshold=0.0]
```

生成确定性的合成文本，计时 BM25、向量与 hybrid 的冷查询延迟；写入耗时单独打印，结束后删除临时目录。默认 `conflict_threshold=0.0` 不启用相似冲突闸门；
传入 `0.6` 时为了避免合成语料互相要求确认，会给每篇增加独有 token，所以两组语料不完全相同，不要直接比较绝对时间。示例关闭检索缓存，避免 warmup 变热查询。

这是本地烟测观测，不是 CI 阈值或生产 SLA；机器、负载和语料变化都会影响数字。不要在文档里把某次运行数字写成稳定承诺，具体观测说明见
[运行与数据](../docs/OPERATIONS.md#7-测试与发布门禁)。

## 新增示例的约定

- 放 `examples/<purpose>.rs`，文件头写清用途、参数、默认行为与是否为基准。
- 默认不依赖网络或真实用户数据；创建临时目录的示例自行清理，不能把某台机器上的路径写进仓库。
- 非 `no_run` 的 Rust 文档示例会被测试；示例本身也应由严格 clippy 检查。若它只是性能观测，明确说明不是断言 / SLA。
- 在 README 的表格中说明它和“正确性 / 性能 / 教学”的关系；只加一个“大而全”的示例不会替代各层文档。
