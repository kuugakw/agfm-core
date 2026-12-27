# AGFM Core

[![tests](https://github.com/kuugakw/agfm-core/actions/workflows/tests.yml/badge.svg)](https://github.com/kuugakw/agfm-core/actions/workflows/tests.yml)
[![Rust](https://img.shields.io/badge/Rust-1.85.1%2B-orange.svg)](https://www.rust-lang.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Release](https://img.shields.io/badge/release-0.2.1-blue.svg)](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.2.1)
[![crates.io](https://img.shields.io/crates/v/agfm-core.svg)](https://crates.io/crates/agfm-core)

> 给**本地 / 离线 AI 应用与 Agent**用的通用分层记忆引擎：纯 Rust、纯文件（JSON / JSONL）、零网络依赖、无数据库。
>
> 上下文有上界，记忆无上界；状态用快照精确恢复，知识用本地检索按需取出；模型自述默认未确认，
> 冲突改写必须先确认；高风险决策按结构闸门审查——不是按谁的文笔更长。
>
> **OS 方向**：三条线里，插件面向 DSH、游戏线面向游戏，agfm-core 是宿主无关的通用**记忆内核**。
> 0.2.0 起提供**保护域**：命名空间 + 能力令牌 + 访问审计——同一个 workspace 里的知识可以按命名空间隔离、按需最小授权。
> `main` 上已有未发布的 0.3 **生命周期与回收**：重要度 / `pinned`、逻辑时钟驱动的衰减与显式 TTL、不删除的软归档、强化复活。
> 以及未发布的 0.4 **通用事件记忆**：Episode（时间 / 命名空间作用域 / 参与者角色 / 直接因果 / 撤回与更正）与显式巩固为知识。
> 还有未发布的 0.5 **概念关系图**：概念节点、有类型 / 权重的关系、知识与概念引用、有界多跳联想（带路径解释）。
>
> **本质上仍是通用的**：OS 是当前方向，不是领域限定。之所以按 OS 来排，是因为它的广度——**OS 需要的隔离、回收、恢复、可审计、稳定接口，插件、游戏和其它本地应用同样需要**。

**仓库**：<https://github.com/kuugakw/agfm-core> · **crate**：`agfm-core` · **库导入名**：`agfm_core` · **命令行**：`agfm`

> 本版是 **AGFM Core 0.2.1**（OS 方向第一版保护域 + 共同底座对齐），从 `ai-game-for-memory 0.1.2` 的通用引擎派生，在本仓库独立演进。原仓库与原包继续保留，两条线并行开发。`main` 是 Rust 主线；冻结的 Python 原型保留在 `prototype` 分支，只作参考、不再更新。
>
> 0.2.0 的磁盘 schema 从 **1 升为 2**（知识带 `namespace`、新增 `access/`）。打开 v1 workspace 会自动迁移；升级前请备份。为什么从插件线与游戏线吸收这些，见 [`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md)。
>
> 0.2.1 把游戏线对**共同底座**（staging / context / knowledge / snapshot / behavior / doctor / util / lock 等共享模块）做的通用加固回灌 core；共享模块清单与剩余差异见 [`docs/SHARED_CORE.md`](docs/SHARED_CORE.md)。
>
> **未发布（0.3 / 0.4 / 0.5，开发中）**：`main` 新增生命周期字段与 API、`episodes/` 事件记忆、`graph/` 概念关系图与知识 `concepts` 引用，磁盘 schema 升为 **5**（旧 workspace 打开时自动升级 meta；0.5 之前的二进制会拒绝 v5，升级前请备份）。Cargo 版本仍是 0.2.1。**0.2.1 本身已发布**：GitHub release [`agfm-core-v0.2.1`](https://github.com/kuugakw/agfm-core/releases/tag/agfm-core-v0.2.1) 与 crates.io [`agfm-core 0.2.1`](https://crates.io/crates/agfm-core/0.2.1)，来自发布提交 `d2b3ee0`；`main` 上 0.2.1 之后的 0.3–0.5 不在该发布内，也没有为它们打 tag 或发版。

---

## 这是什么

`agfm-core` 是一个可以嵌进**离线 Agent、桌面本地 AI、本地服务与其它离线应用**的通用记忆层。它不绑定任何业务领域，只通过宿主传入的动作、事实、决策与状态工作：

```text
本地 AI 应用 / Agent 宿主
   │  写入动作、对话、事实、决策、状态
   ▼
MemoryHub（Rust 库 / agfm CLI）
   ├── 临时流水 staging   每一刻发生了什么（追加写 JSONL，按小时滚动）
   ├── 分类归档 archival  按粗分类整理后的档案（幂等、可重放）
   ├── 快照 snapshots     任意状态的精确快照 / 精确恢复
   ├── 知识库 knowledge   领域事实、应用设定、错误修复……可检索、可审查、可更新
   ├── 事件记忆 episodes  何时、谁参与、发生了什么、因何而起（0.4，未发布）；可撤回 / 更正、显式巩固为知识
   ├── 概念关系图 graph   概念节点 + 有类型 / 权重的关系 + 知识的概念引用（0.5，未发布）；有界多跳联想带路径解释
   ├── 决策审查 decisions 高风险动作的正反合 + 可逆性 / 恢复路径闸门
   ├── 行为三态 behaviors 可复用、可完成、可退场的做事方法
   ├── 上下文 context     有 token 上界的当前窗口，清空前自动快照
   └── 保护域 access      命名空间 + 能力令牌 + 访问审计（0.2.0，默认拒绝）
```

它**不是**：

- DSH 插件。另一份成熟项目 [`dsh-ai-for-memory`](https://github.com/kuugakw/dsh-ai-for-memory) 是面向 DSH 的项目级记忆插件，强依赖 DSH 的会话、工具、面板和模型运行时；本项目是独立的 Rust crate + CLI。
- 聊天记录收藏夹、向量数据库或托管服务。
- 生产级分布式存储。默认单写者、单机本地文件；没有事务性 WAL、没有并发写保护之外的写入协调。
- 安全边界。决策审查是调用方声明驱动的流程；可信度字段由宿主负责如实填写。

### 从 Python 原型到 Rust：保留什么，改了什么

原型（纯 Python 标准库、约 500 行 README 的原型）验证了分层记忆的方向，之后长期未动。
DSH 插件在真实使用中把不少设计打磨成熟。这次重写只吸收**对所有本地 AI 应用都通用**的经验，
不照搬插件形态：

| 原型 | Rust 版 | 来自哪里的经验 |
|---|---|---|
| 单文件复制运行的 Python 包 | 带类型、`Result` 错误、配置校验的 Rust crate + `agfm` CLI + 完整测试集 + CI | 工程化 |
| 状态直接用 `open(..., "w")` 写 | 所有 JSON 状态 **原子写**（临时文件 + `sync_all` + rename） | 崩溃安全 |
| 无并发保护 | 每个 workspace 打开时获取**操作系统级独占文件锁** | 单写者是硬约束 |
| 错误打印一行然后吞掉 | 库返回 [`MemoryError`](src/error.rs)，读取坏行时跳过但 `doctor()` 可查 | 诚实报错 |
| 知识只有 `text / category / vector` | 知识有 `source`、`provenance`、`verified`、`tags`、`evidence`、`revision`、`changes` | 插件：模型自述不是事实 |
| 相同 `doc_id` 直接覆盖、相似文本随便写 | 改写已有 `doc_id` 或与同分类已有条目高度相似 → 返回 `needs_confirmation`，`confirm` 才覆盖，并记录旧正文 | 插件：冲突 / 更新闸门 |
| BM25 与 128 维哈希向量做 min-max 分数线性混合 | BM25 与向量各自排名后做 **RRF 排名融合**；token 加 NFKC + 中文单字/双字；标签与分类可检索；结果带摘要片段 | 插件：RRF、分词与召回经验 |
| 正反合按**理由文本长度**决定批准 / 拒绝 | 长度占比降级为**仅审计**；改为**结构闸门**：不可逆一律拒绝、可逆必须给出恢复路径、缺信息返回 `needs_more_info` | 插件：长度阈值会被“多写点理由”绕过，已废弃 |
| 纯文本上下文 / 恢复时按行切 | 结构化上下文条目；快照保存结构化 `ContextState`；仍兼容读取原型的旧纯文本 | 状态精确恢复 |
| 原型 `rag_index/documents` 目录 | `knowledge/<脱敏ID>_<哈希>.json`；**JSON 文档是唯一事实来源**，内存索引由文档构建 / 增量更新 | 派生视图可丢 |

### 没有从 DSH 插件照搬的部分

插件是 DSH 的插件，它的很多能力只对 DSH 的宿主模型成立；本项目**刻意不做**：

DSH 面板与工具 schema、用户画像层、技能库、MCP / HTTP 服务、
NAS / Git 同步、SQLite 镜像与 SQL 查询、本地 llama.cpp 引擎、DSH 会话日志修复、
自动注入与上下文续接包。

适用范围不同：插件管理**一个项目里多个对话**的长期协作记忆，并在面板里按对话授权；
本 crate 是宿主无关的记忆内核。0.2.0 起它自带**保护域**（命名空间 + 能力令牌 + 访问审计），
让同一个 workspace 里的知识可以按命名空间隔离、用令牌最小授权；其它层（上下文 / 快照 / 流水）
仍是宿主私有的工作记忆。它不是用户身份认证系统，也没有多租户服务端；跨项目 / 跨用户仍建议
在宿主层各开一个 workspace。为什么这样取舍，见 [`docs/DESIGN.md`](docs/DESIGN.md) 与
[`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md)。

---

## 快速开始

### 作为库使用

```toml
# Cargo.toml
[dependencies]
agfm-core = "0.2.1"

# 或直接依赖 GitHub tag / 本地仓库：
# agfm-core = { git = "https://github.com/kuugakw/agfm-core", tag = "agfm-core-v0.2.1" }
# agfm-core = { path = "../agfm-core" }
```

```rust
use agfm_core::{
    AccessRight, Config, DecisionRequest, GrantRequest, KnowledgeUpdate, MemoryHub,
    RememberRequest, RiskLevel, SearchOptions, StageOptions,
};

fn main() -> Result<(), agfm_core::MemoryError> {
    // 每个项目 / 用户一个 workspace；同目录只允许一个实例打开
    let mut hub = MemoryHub::open("project_001_memory")?;
    // 或者：MemoryHub::with_config(Config::new("project_001_memory")
    //     .with_context_max_tokens(8_000).with_rag_top_k(3))?

    // ① 临时流水：动作、错误、推理……写下来，同时进入上下文窗口
    hub.stage_action("打开设置页", StageOptions::default().source("app_loop"))?;
    hub.stage_error("保存配置超时", StageOptions::default().source("config_api"))?;

    // ② 归档：按粗分类幂等路由；重复调用不会写重复条目
    let stats = hub.process_archival(None)?;
    println!("archived={} skipped={} failed={}", stats.archived, stats.skipped, stats.failed);

    // ③ 知识：默认是“模型自述、未确认”，检索时会降权
    let created = hub.remember(
        RememberRequest::new("项目默认端口是 8080", "project_facts")
            .source("dialogue")
            .tag("network"),
    )?;
    let doc = created.doc.expect("created 一定带 doc");

    // 显式更新元数据（正文不变）：标签、置信度、来源、证据、分类或外部向量
    let curated = hub.update_knowledge_metadata(
        &doc.doc_id,
        KnowledgeUpdate::new()
            .confidence(0.95)
            .tags(["network", "port"]),
    )?;
    println!("metadata revision={}", curated.revision);

    // 用户 / 宿主确认之后才升级可信度（verified=true, provenance=user）
    hub.confirm_knowledge(&doc.doc_id)?;

    // 冲突闸门：后续说法“端口是 9090”不会直接覆盖——先返回 needs_confirmation
    let blocked = hub.remember(RememberRequest::new("项目默认端口是 9090", "project_facts"))?;
    println!("{:?}", blocked.status); // NeedsConfirmation
    // 确认后才更新同一条，revision + 1，旧正文进 changes
    let updated = hub.remember(
        RememberRequest::new("项目默认端口是 9090", "project_facts").confirm(true),
    )?;
    println!("{:?}", updated.status); // Updated

    // 保护域：命名空间互相隔离；能力令牌只携带被显式授予的权利与命名空间。
    hub.create_namespace("project_alpha")?;
    hub.remember(
        RememberRequest::new("alpha 的默认端口是 7000", "project_facts")
            .namespace("project_alpha"),
    )?;
    let grant = hub.grant_capability(
        GrantRequest::new("agent:researcher")
            .right(AccessRight::Read)
            .namespace("project_alpha"),
    )?;
    // grant.token 的明文只出现这一次（secret 不落盘）；令牌可撤销、可过期。
    let mut session = hub.session(&grant.token)?;
    let scoped = session.search("默认端口", &SearchOptions::default())?;
    println!(
        "可读命中 {} 条；未授权命名空间里另有 {} 条",
        scoped.hits.len(),
        scoped.hidden
    );

    // ④ 本地检索：BM25 + 128 维哈希向量 RRF 融合；也可以指定 category / mode
    let hits = hub.search("默认端口", &SearchOptions::default().top_k(3))?;
    for hit in &hits {
        println!("{:.4} {} {} {}", hit.score, hit.doc_id, hit.category, hit.snippet);
    }

    // ⑤ 快照：不可逆操作前保存任意 JSON 状态，需要时精确恢复
    hub.add_to_context("用户要求所有环境统一使用 8080 端口", "dialogue")?;
    let snap = hub.create_snapshot(
        "before_config_change",
        Some(serde_json::json!({"theme": "dark", "font_size": 14, "open_panels": ["settings"]})),
        true, // 连当前上下文窗口一起存
        None,
    )?;
    let restored = hub.restore_snapshot(&snap.snapshot_id)?; // 同时精确恢复上下文

    // ⑥ 决策审查：结构闸门，不是文笔比赛
    let review = hub.review_decision(
        DecisionRequest::new("删除全部项目数据", RiskLevel::High)
            .thesis("释放磁盘空间")
            .antithesis("可能丢失未备份的用户内容")
            .irreversible(false)
            .recoverable_via("从 before_config_change 快照回滚"),
    )?;
    println!("{:?} gateway={:?}", review.outcome, review.audit.gate);

    // ⑦ 清空上下文前默认会自动打快照
    let _cleared = hub.clear_context(None)?;
    let _ = restored;
    Ok(())
}
```

更完整的可运行示例：

```bash
cargo run --example demo
```

### 作为命令行工具使用

```bash
# 从 crates.io 安装 v0.2.1（仓库根目录也可用 cargo install --path .）
cargo install agfm-core --version 0.2.1 --locked

agfm -w project_001_memory stage action "打开设置页" --source app_loop
agfm -w project_001_memory archive
agfm -w project_001_memory remember "项目默认端口是 8080" --category project_facts --source dialogue
agfm -w project_001_memory recall "默认端口" --top-k 3
agfm -w project_001_memory decide "删除全部项目数据" --risk high \
  --thesis "释放空间" --antithesis "可能丢失未备份的用户内容" --irreversible false --recoverable-via "从快照回滚"
agfm -w project_001_memory snapshot create checkpoint --state '{"theme":"dark"}' --include-context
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

# 生命周期（0.3，未发布）：逻辑时钟 now 由宿主给；默认只预览，--apply 才软归档（不删除）
agfm -w project_001_memory remember "临时结论" --category project_facts --doc-id tmp_1 \
  --importance 2 --ttl 100 --last-reinforced-at 0
agfm -w project_001_memory lifecycle 25 --stale-after 10               # 预览：列出将归档的条目
agfm -w project_001_memory lifecycle 25 --stale-after 10 --apply       # 应用：status=archived，文件与全文保留
agfm -w project_001_memory recall "临时结论" --include-archived        # 默认检索跳过 archived
agfm -w project_001_memory knowledge reinforce tmp_1 --now 25          # 重要度 +1、锚点刷新、已归档则复活

# 通用事件记忆 Episode（0.4，未发布）：时间 / 命名空间 / 参与者角色 / 直接因果 / 撤回与更正
agfm -w project_001_memory episode record "用户把部署窗口改到周三" --occurred-at 10 \
  --episode-id evt_1 --kind decision --importance 4 --role "user:actor" --tag deploy
agfm -w project_001_memory episode search "部署窗口" --participant user --role user:actor
agfm -w project_001_memory episode correct evt_1 --new-id evt_2 --reason "日期记错" --at 12 \
  "用户把部署窗口改到周四" --occurred-at 11 --kind decision --importance 4 --role "user:actor"
agfm -w project_001_memory episode search "部署窗口" --include-withdrawn   # 旧事件保留，默认检索隐藏
agfm -w project_001_memory episode consolidate --category project_facts --min-importance 4  # 显式巩固为知识

# 概念关系图（0.5，未发布）：概念 / 关系 / 知识引用 / 有界多跳联想
agfm -w project_001_memory graph concept upsert deploy "Deploy Service" --alias deploy
agfm -w project_001_memory graph concept upsert server "Server"
agfm -w project_001_memory graph relation add deploy server --kind runs_on --weight 0.8
agfm -w project_001_memory remember "Deploy service runs on server" --category ops --doc-id deploy_doc --concept deploy
agfm -w project_001_memory graph associate "deploy" --max-hops 2 --top-k 5  # 概念路径 + 关联知识
```

所有子命令都支持 `--json` 输出（stdout 为机器可读 JSON）；默认输出中文摘要。`--json` 下的运行期错误和
`clear-all` 拒执行也会在 stdout 输出 JSON（分别为 `{"ok":false,"error":...}` 和
`{"refused":true,...}`）；clap 的参数解析错误仍由 clap 自行输出。
`-w / --workspace` 可放在子命令前后，也可用环境变量 `AGFM_WORKSPACE` 指定。
默认 workspace 是当前目录下的 `agfm_core_data/`。从 `ai-game-for-memory` 接入已有 workspace 时，原默认目录是 `ai_game_for_memory_data/`；
继续用旧目录只需显式传 `-w ai_game_for_memory_data`，或把目录改名为 `agfm_core_data`。

退出码：`0` 成功；`1` 运行期 / 技术错误（含 `PermissionDenied`：令牌无效 / 已撤销 / 已过期 / 越权）；`2` 数据不健康或需用户补标志（`doctor` 不健康、`archive` / `cleanup`
有 `failed`、`clear-all` 缺 `--yes`）；clap 的参数 / 用法错误同样退出 `2`，但输出在 stderr 且不是 JSON；
`3` 需要补充信息（`remember` 的 `needs_confirmation`、`decide` 的 `needs_more_info`）；`4` 决策被拒绝。
脚本应同时检查 `status / outcome / healthy` 等 JSON 字段。

常用命令：

| 命令 | 作用 |
|---|---|
| `stage <action\|screenshot\|decision\|error\|reasoning\|state\|unknown> <content>` | 追加一条临时流水（`--source/--risk/--verify/--metadata`） |
| `log [--limit N]` | 查看最近的流水 |
| `archive [--category C]` | 归档（幂等）；不带分类时按粗分类自动路由 |
| `remember <text> --category C [--doc-id ID] [--source S] [--provenance model\|user\|authored] [--verified] [--tag T]... [--concept ID]... [--confirm] [--importance 1..5] [--pinned] [--ttl N] [--last-reinforced-at N]` | 写知识；默认未确认模型自述；相似 / 改写冲突需 `--confirm`；`--concept` 引用概念关系图节点 |
| `recall <query> [--top-k N] [--category C] [--mode hybrid\|bm25\|vector] [--include-archived]` | 检索知识（默认跳过已软归档） |
| `knowledge list\|get\|confirm\|reinforce\|update\|remove` | 管理知识；`confirm` 升级为已验证事实；`reinforce <doc_id> --now N` 记使用反馈 / 复活；`update` 显式更新元数据（含 `--importance / --pinned / --archive / --activate / --ttl / --clear-ttl / --concept / --clear-concepts`） |
| `lifecycle <now> --stale-after N [--archive-at-or-below 0..5] [--keep-expired] [--apply]` | 生命周期清理：默认**只预览**；`--apply` 才软归档（保留全文，不删除）；`--keep-expired` 不按 TTL 归档 |
| `episode record\|get\|list\|search\|retract\|correct\|remove` | 通用事件记忆：`record <summary> --occurred-at N` 记录；`search <query>`（空 query 为浏览；`--include-withdrawn` 可查旧事件）；`retract <id> --reason R --at N`；`correct <id> --reason R --at N <新 summary> --occurred-at N` |
| `episode consolidate --category C [--min-importance N] [--namespace NS] [--kind K]... [--from N] [--to N] [--max-items N]` | 显式把重要 Active Episode 的摘要巩固为知识；走冲突闸门，不自动确认、不调用 LLM；**宿主命令**，不接受 `--token` |
| `graph concept upsert\|get\|list\|remove` | 概念节点：`upsert <id> <name> [--namespace NS] [--alias A]... [--description D]`；`remove` 会级联删关系（知识引用变为不可达） |
| `graph relation add\|get\|list\|remove` | 关系：`add <from> <to> --kind K [--weight W] [--note N]`；同一 `(from, kind, to)` 再次提交是更新；`remove <relation_id>` 按精确 ID |
| `graph associate <query> [--top-k N] [--max-hops N] [--hop-decay F] [--min-score F] [--seed ID]... [--relation-kind K]... [--namespace NS] [--include-archived]` | 有界多跳联想：种子 + 带分数的概念路径 + 引用了已到达概念的最终知识（默认只 Active） |
| `snapshot create\|list\|restore\|delete` | 快照；`restore` 会打印 state 并同时恢复上下文 |
| `decide <text> --risk low\|medium\|high [--thesis S] [--antithesis S] [--irreversible true\|false] [--recoverable-via S]` | 正反合 / 可逆性审查 |
| `behavior register\|list\|get\|activate\|complete\|retire` | 行为三态 |
| `context add\|info\|show\|clear` | 有上界的上下文窗口；`clear` 默认先快照 |
| `cleanup` | 归档 + 清理过期流水 + 统计 |
| `stats` / `doctor` | 总览统计 / 只读体检（有损坏或 workspace 忙时退出码 2） |
| `clear-all --yes` | 清空全部业务数据（不加 `--yes` 拒绝执行） |
| `namespace create <name>` / `namespace list` | 创建 / 列出命名空间；`default` 总是存在，列表带各命名空间的文档数（含归档） |
| `capability grant --label L --right read\|write\|confirm... --namespace NS... [--expires-at RFC3339]` | 签发能力令牌（明文只显示这一次；`list` 不回显 secret） |
| `capability list` / `capability revoke <token_id>` / `capability audit [--limit N]` | 查看公开元数据 / 撤销 / 查看访问审计 |

全局 `--token <TOKEN>`（或环境变量 `AGFM_TOKEN`，帮助输出中隐藏其值）让知识、Episode 与概念图命令以令牌身份运行：
`remember / recall / knowledge list|get|confirm|reinforce|update|remove`、`episode get|list|search|record|retract|correct|remove` 与 `graph concept … / graph relation … / graph associate` 只作用于令牌被授予的命名空间与权利；
`episode consolidate` 是宿主批量命令，带令牌会被拒绝；`lifecycle` 同理。
其它命令带令牌会被拒绝（`PermissionDenied`，退出码 1）——staging / 快照 / 上下文等仍是宿主私有。
`remember / recall / knowledge list` 另支持 `--namespace <NS>` 过滤（宿主全权时按命名空间筛选；带令牌时还需该命名空间在授权范围内）。
带令牌的 `recall --json` 输出 `{"hits":[...],"hidden":N}`；不带令牌仍是原来的命中数组。`hidden` 是在未授权命名空间里
按同一检索模式本应命中的条数，只给数量、不泄露正文。
带令牌的 `episode search --json` 同样输出 `{"hits":[...],"hidden":N}`；事件字段与知识一样按 `namespace` 隔离。
带令牌的 `graph associate --json` 只包含可读命名空间的概念路径与知识，不提供 hidden 计数（也不包含未授权内容）。

`--state`、`--metadata` 接受 JSON 字符串或 `@文件路径`。

`knowledge update <doc_id>` 支持 `--category / --source / --provenance / --verified true|false / --confidence / --clear-confidence / --tag / --clear-tags`；
未传字段保持原值，`--tag` 传入时完整替换标签。
`evidence` 与外部 `vector` 的更新使用 Rust API 的 `KnowledgeUpdate::evidence / vector / clear_vector`。

---

## 分层能力

| 层 | 磁盘位置 | 作用 |
|---|---|---|
| 临时流水 | `staging/staging_<YYYYMMDDTHH00>.jsonl` | 每一步过程原样追加；按小时滚动；崩溃最多坏最后一行 |
| 分类归档 | `archival/<category>.jsonl` | 幂等、可重放的事务整理结果；每批带 `START_MARKER` 审计 |
| 快照 | `snapshots/<id>.json` | 全量 JSON 状态 + 可选上下文；精确恢复 |
| 知识库 | `knowledge/<stem>_<hash>.json` | 一条一句的结构化知识；JSON 是唯一事实来源 |
| 事件记忆（0.4，未发布） | `episodes/<stem>_<hash>.json` | 一条事件：发生时间、命名空间、参与者角色、直接因果、来源；撤回 / 更正保留历史与审计 |
| 概念关系图（0.5，未发布） | `graph/graph.json` | 概念节点 + 有类型 / 权重关系；知识文档的 `concepts` 引用；多跳联想 |
| 决策 | `workflow/reviews/<decision_id>.json` | 正反理由、可逆性声明、结论与审计 |
| 行为三态 | `workflow/behaviors/<stem>_<hash>.json` | `in_progress / done / retired` + `transitions.log` |
| 上下文 | `context_state.json` | 有 token 上界的当前窗口 |
| 保护域（0.2.0） | `access/*.json`、`audit.log` | 命名空间 + 能力令牌 + 访问审计 |
| 生命周期（0.3，未发布） | `knowledge/*.json` 的 `importance / pinned / status / ttl …` 字段 | 逻辑时钟驱动的衰减与 TTL、不删除的软归档、强化复活 |

### 1. 临时流水 Staging

- 追加到按 `staging_roll_hours` 对齐的 JSONL 文件；`entry_index` 从 0 递增；`dedup_id = sha256(相对路径 + 换行 + 序号 + 换行)[:40]`；
- 相对路径使整个数据目录搬家后 `dedup_id` 不变；
- 每行写完 `flush`；读到坏行跳过，`doctor()` 报出路径与行号；
- JSONL 按字节切行，单行损坏（包括被截断的 UTF-8 中文字符）只影响该行；打开文件时若末尾没有换行（上次写了一半崩溃），先补 `\n` 再追加，避免两条记录粘成一行；
- 追加中途 I/O 失败会关闭并丢弃当前句柄，下次从文件字节行数恢复序号；`stage` 若随后写上下文失败，会截断回滚刚追加的流水行，避免调用方重试产生重复记录；
- 重启后从已有文件恢复序号；
- **与原型一致**：`MemoryHub::stage_*` 在写流水的同时把 `[ACTION] …` 这样的条目加入上下文窗口；
- `error` 默认 `verify_status=fail`、`risk_level=medium`，其余默认 `pending/low`；可用 `StageOptions` 覆盖；`metadata` 为任意 JSON。

### 2. 分类归档 Archival

- `CoarseType → ArchiveCategory` 路由：`action→action_logs`、`decision/reasoning→decisions_reasoning`、`error→errors_fixes`、`screenshot→ui_facts`、`state→behavior_tristate`、`unknown→action_logs`；`ui_maps`、`snapshots` 是保留分类，可用 `process_archival(Some(..))` 或 `archive_to_category` 显式写入；
- 幂等按“目标分类 + `dedup_id`”去重；同一记录可以被显式归档到多个分类，各自独立去重；
- 只有确实有待归档条目时才会写 `START_MARKER`（含 `batch_id / timestamp / source_files / category`）；真正防重复靠 `dedup_id`；
- 批次写入后更新内存已处理集合；I/O 失败会丢弃该分类缓存，下次从磁盘重读，避免内存与磁盘不一致；
- 崩溃后重新调用 `process_archival` 即补齐缺失条目，不会重复；无法解析的坏行计入 `failed`，且会阻断 `full_cleanup` 删除过期 staging 文件。

### 3. 精确快照 Snapshot

- `create_snapshot(name, state, include_context, metadata)`：`state` 必须是 JSON 对象；`state=None` 记录当前上下文统计；
- 快照 ID = `safe_stem(name) + "_" + 本地时间(YYYYMMDD_HHMMSS)`，同一秒同名自动 `_2`、`_3`… 不覆盖；
- `name` 只影响文件名（脱敏 + 哈希），原始名称保存在内容里；查找支持精确 ID → 名称（取最新）→ ID 前缀（取最新），“最新”按快照内嵌创建时间与同秒数值序号判断，不依赖文件 mtime；若损坏候选按 ID 时间/序号可能比当前最佳有效快照更新则返回错误，不会静默回退；较旧的损坏文件或仅共享名称前缀的其它快照不会阻断查询；
- `restore_snapshot` 返回保存的 `state`；若快照带上下文，则**精确替换**当前上下文窗口；保存的“空上下文”也会把当前窗口清空；
- `delete_snapshot` 只接受精确且安全的 `snapshot_id`，路径穿越字符串返回 `false`；
- 快照的 `context` 字段新版是结构化 [`ContextState`]，同时能读取 Python 原型写出的纯文本 `context`。

### 4. 知识库与来源治理

每条知识是一张 JSON 卡片：

```json
{
  "doc_id": "k_921036f3a1b2",
  "text": "项目默认端口是 8080",
  "category": "project_facts",
  "source": "dialogue",
  "provenance": "model",
  "verified": false,
  "confidence": 0.8,
  "tags": ["network"],
  "evidence": [{ "kind": "dialogue", "reference": "turn-42" }],
  "importance": 3,
  "pinned": false,
  "status": "active",
  "revision": 1,
  "created_at": "2026-12-17T19:30:00.000+08:00",
  "updated_at": "2026-12-17T19:30:00.000+08:00"
}
```

**来源与确认**

- `RememberRequest::new(...)` 的默认值：`provenance = model`、`verified = false`、`source = unknown`；
- 模型 / Agent 自己写入 ≠ 事实。宿主确认后调用 `confirm_knowledge(doc_id)`：`verified=true`、`provenance=user`、`source=user-confirmed`、`revision+1`，并记一条 `changes`；
- 宿主明确知道是用户 / 文档事实时，也可以在请求上 `.verified(true).provenance(Provenance::User)`，或使用 `Provenance::Authored` 表示可追溯的导入；
- 检索时最终分数会乘可解释的 **trust 权重**：已确认 `1.00`；未确认 `user 0.95`、`authored 0.85`、`model 0.70`。这只影响排序，不删结果；命中里带 `verified / provenance / trust_weight`，方便调用方自行过滤。

**元数据更新**

正文没变但元数据要改时，用独立入口 `hub.update_knowledge_metadata(doc_id, KnowledgeUpdate::new()...)`：

- 可更新 `category / source / provenance / verified / confidence / tags / evidence / vector`；未设置的字段保持原值；
- `clear_confidence()`、`tags([])`、`evidence(vec![])`、`clear_vector()` 用于显式清空可选值；
- 没有实际变化时原样返回且不增加 `revision`；有变化时原子写回、`revision + 1`、追加一条
  `changes.reason = "metadata_updated"`，并重建分类 / 标签 / 向量索引；
- 校验全部在写盘前完成：空分类、越界置信度、空 / 非有限 / 错维外部向量、无此 `doc_id` 都返回错误且不改内存；
  把条目移入已有规范化同文条目的分类会被拒绝；移入后与目标分类已有条目相似度 ≥ 阈值（同命名空间内）同样拒绝，改分类不能绕过相似闸门；
- 正文、`doc_id`、`created_at` 不变；改正文仍走 `remember` 的冲突确认 / 覆盖路径。

**冲突与更新闸门**（默认 `conflict_threshold = 0.6`，按同命名空间 + 同分类 token 集合的 Jaccard 相似度）

| 情况 | 未 `confirm` | `confirm = true` |
|---|---|---|
| 显式 `doc_id` 已存在，文本不同 | `needs_confirmation`（`existing_doc_id`），不改盘 | 覆盖该条：`revision+1`，旧正文写入 `changes`，`previous_text` 保留 |
| 显式 `doc_id` 已存在，规范化后文本相同 | `unchanged` | 同左 |
| 新 `doc_id` / 无 `doc_id`，同分类存在相似度 ≥ 阈值且文本不完全相同的条目 | `needs_confirmation`（`similar_text`），不改盘 | 无显式新 `doc_id`：更新那条相似条目；**显式给了新的 `doc_id`：按调用方意图新建独立条目** |
| 同分类文本规范化后完全相同 | `unchanged` | 同左 |
| 不同分类文本相同 | 不冲突，正常新建 | 正常新建 |

规范化比较使用 NFKC + 小写 + 压缩空白；相似度只管“像到需要问一下”，被拦下的写入不会留任何痕迹。
`conflict_threshold = 0` 只关闭“相似但不相同”的拦截，同分类规范化完全相同仍然去重。
`Unchanged` 只按正文判断：它不会应用本次请求里的 `verified / provenance / source / tags / evidence` 等元数据修改。
`confirm = true` 的覆盖会按请求写回其它元数据，但已有 `evidence` 保留并与请求证据去重合并；
要清空证据请用 `update_knowledge_metadata(doc_id, KnowledgeUpdate::new().evidence(vec![]))`。
已有条目要升级确认状态可用 `confirm_knowledge`（只改验证状态与确认来源），或通过上面的
`update_knowledge_metadata` 显式更新任意受支持的元数据。
`confirm` 的语义是“批准覆盖冲突报告里返回的那条已有知识”，不是跳过所有校验：空文本、空分类、越界
`confidence`、空 / 非有限 `vector` 依然返回错误。`RememberResult` 的 `doc` 字段在四种状态下都会返回
对应文档（新建的、更新后的、或冲突 / 未变更时磁盘上已有的）。

**其它**

- `remove_knowledge(doc_id)` 删除知识并同步移除内存索引，不会留下“幽灵命中”；
- `list_knowledge(Some(category))`、`knowledge_stats()` 查看内容；
- 文件名用 `hashed_stem`（ASCII 脱敏 + 8 位哈希）**总是带哈希**，因此 `Foo` 与 `foo` 在大小写不敏感文件系统上也不会互相覆盖。

### 5. 本地检索

| 模式 | 行为 |
|---|---|
| `bm25` | 仅词面 BM25（`k1=1.5, b=0.75`） |
| `vector` | 仅余弦相似度（本地 128 维哈希向量，或外部向量） |
| `hybrid`（默认） | BM25 排名与向量排名做 **RRF**：`Σ weight / (10 + rank)`，BM25 权重 1.0，向量权重 `hybrid_vector_weight`（默认 0.5） |

- **分词**：先 NFKC 归一化并转小写；拉丁字母 / 数字按连续词（允许内部 `.`，如 `127.0.0.1`）切分；
  CJK 连续片段产出**单字 + 相邻双字 bigram**，兼顾单字查询和词组精度；标点切断片段；
- **索引内容**：正文 + `tags` + `category`；所以按标签或分类词检索也能命中；
- **BM25**：IDF 使用整个语料（分类过滤只限制候选，不改变 IDF）；文档长度 = 所有索引 token 数（含标签 / 分类）；
- **哈希向量**：128 维，token 的 CRC32 取模落到某一维，词频累加后 L2 归一化；本质是词袋哈希向量，**不是语义 embedding**。同一段文本在任何进程 / 平台都得到同一向量；
- **防碰撞误命中**：哈希向量通道只给“与查询至少共享一个 token”的文档打非零分；没有共同词的查询在所有模式都返回空；
- **可信度加权**：各通道原始得分排名后，最终 `score` 再乘 trust 权重；命中返回 `score / bm25_score / vector_score / bm25_rank / vector_rank / trust_weight / verified / provenance / category / snippet / text`；
- **摘要片段**：`snippet` 是围绕最佳命中 token 的约 160 字符窗口（超长加 `…`），全文仍在 `text`；
- **外部 embedding**：`RememberRequest::vector(vec![...])` 存的向量只与 `SearchOptions::query_vector(...)` 的查询在向量通道比较；没有 `query_vector` 时这些文档不参与向量通道。一个知识库只接受一种外部向量维度：写入维度不一致的第二个向量会返回 `InvalidInput`；查询向量也必须是同维度的非空有限数字列表（不比较部分维度）。同一空间内仍请使用同一模型；
- 结果只保留分数 > 0 的文档，按 `score` 降序（同分按 `doc_id`）；空 / 纯标点查询返回空；`top_k` 默认取 `rag_top_k`，显式传 0 返回 `InvalidInput`；
  `hybrid_vector_weight = 0` 表示 hybrid 不启用向量通道，不会泄漏零分向量命中；
- 内存索引由文档构建，写入 / 覆盖 / 删除时增量维护；启动时从 `knowledge/*.json` 重建。单篇 JSON 损坏会被跳过，`doctor()` 报告。

### 6. 决策审查：正反合 + 结构闸门

```rust
let review = hub.review_decision(
    DecisionRequest::new("删除全部项目数据", RiskLevel::High)
        .thesis("释放磁盘空间")
        .antithesis("可能丢失未备份的用户内容")
        .irreversible(false)
        .recoverable_via("从 before_config_change 快照回滚"),
)?;
assert!(review.approved);
```

规则按顺序：

1. **`irreversible = true`** → 一律 `rejected`（`gate = irreversible`），即使风险标为 `low`；
2. **`low`**，或 **`medium` 且 `review_high_risk_only = true`**（默认）→ 自动 `approved`，`reviewed = false`（`gate = auto`）；
3. 需要审查但**缺少正面或反面理由** → `needs_more_info`（`missing_sides`）；
4. 没有声明 `irreversible`（`None`）→ `needs_more_info`（`missing_irreversible`）；
5. 声明 `irreversible = false` 但 `recoverable_via` 为空 → `needs_more_info`（`missing_recovery`）；
6. 声明可逆且给出恢复路径 → `approved`（`gate = recoverable`）。

`thesis_weight / antithesis_weight / risk_adjusted_score / risk_multiplier / thesis_length / antithesis_length`
仍然会被计算并保存在 `audit` 里，但 `audit.advisory_only` 恒为 `true`，**不参与任何判定**——把理由写长不能改变结论。
每条审查（包括自动放行）都会原子写入 `workflow/reviews/<decision_id>.json`；ID 为 `decision_` + 16 位十六进制（64 位），写盘前还会检查文件名未占用，避免覆盖已有审查记录。

> ⚠️ 这是**流程约束**，不是安全边界：`risk_level`、`irreversible` 都是调用方声明的。宿主（尤其
> 暴露给 LLM 工具时）必须确保声明诚实；真正的不可逆操作仍应配合备份 / 权限 / 人工授权。

### 7. 行为三态

```rust
hub.register_behavior(
    "handle_timeout",
    "重试 3 次 → 记录错误 → 通知用户",
    "处理 API 超时的标准行为模式",
    BehaviorStatus::InProgress,
)?;
hub.complete_behavior("handle_timeout")?;   // → done
hub.activate_behavior("handle_timeout")?;   // → in_progress
hub.retire_behavior("handle_timeout")?;     // → retired
```

- 重新 `register` 同一 ID 会更新 `pattern / description / status`；
- 状态发生变化（包括 `register` 时状态不同）追加一行 `workflow/transitions.log`：`{transition_id, timestamp, behavior_id, from, to}`；状态文件在提交期间会临时带 `pending_transition`，下次打开据此补齐或清理日志（正常完成后该字段不写出）；
- 状态相同的重复调用是幂等的，不追加日志；未知 ID 的 `complete/activate/retire` 返回 `Ok(false)`，`get_behavior` 返回 `None`。

### 8. 上下文窗口

- `add_to_context(text, source)` 把 `[source] text` 作为一条 `ContextEntry` 追加；`text` 为空返回 `Ok(false)`；
- `current_tokens` 是各条目估算之和（条目正文 + 换行）：中文约 1.5 字符 / token，其他约 4 字符 / token；只是估算，不是 tokenizer；
- 超过 `context_max_tokens` 时按 `context_eviction_ratio`（默认 0.5）淘汰最旧的条目，直到装得下；始终保证 `current_tokens <= max_tokens`；
- 单条内容本身超过整个窗口时截断为最长可行前缀 + `…[truncated]`（窗口小到连标记都放不下时直接硬截断）；整条也算上换行符，上界严格成立；
- 每次变更原子保存到 `context_state.json`，重启后可恢复；旧原型的 `{context_window: "...", context_tokens: N}` 格式会被容忍读取并按行转成条目；
- `clear_context(None)` 按配置 `snapshot_on_context_clear`（默认 `true`）先创建 `before_context_clear` 快照（含上下文）再清空；`clear_context(Some(false))` 不创建；返回被清掉的 token 数；
- `restore_snapshot` 恢复的上下文是**原样恢复**（包括快照里保存的空上下文）；若历史快照比当前 `max_tokens` 大，会先完整恢复，下一次 `add_to_context` 时再按新上限淘汰。

### 9. 保护域：命名空间与能力令牌（0.2.0）

这是 OS 方向的第一块：**隔离**与**最小授权**。同一个 workspace 里的知识可以划成互不越权的命名空间；
宿主签发能力令牌，把“某张令牌能对哪些命名空间做什么”显式写下来。默认拒绝，越权不会返回“空结果”。

- **命名空间**：`default` 总是存在（0.1.0 的旧知识全部归入）；`create_namespace(name)` 新建、`list_namespaces()` 列出并带当前文档数。
  名字 1–64 字节，小写字母 / 数字开头，只含小写字母、数字、`_`、`-`、`.`。命名空间只增不删（`clear_all` 也不清）。
- **知识归属**：`RememberRequest::namespace("...")` 指定目标；`KnowledgeDoc.namespace` / `SearchHit.namespace` 回显；
  `SearchOptions::namespace("...")` 只在某个命名空间内检索。未创建的命名空间写入返回 `InvalidInput`。
- **冲突闸门按命名空间隔离**：同文 / 相似文本只在“同命名空间 + 同分类”内去重或要求 `confirm`；另一个命名空间里是独立条目。
  `doc_id` 仍全 workspace 唯一，跨命名空间复用返回 `InvalidInput`，不会泄露另一侧正文。默认命名空间的自动 `doc_id` 派生与 0.1.0 相同。
- **能力令牌**：`hub.grant_capability(GrantRequest::new("agent:reader").right(AccessRight::Read).namespace("alpha"))`。
  令牌明文形如 `cap_<12hex>.<64hex>`，**只在签发返回值中出现一次**；`access/capabilities.json` 只保存 secret 的 SHA-256。
  可选 `.expires_at("2030-01-01T00:00:00Z")`（RFC 3339，必须晚于当前时间）与 `hub.revoke_capability(token_id)`；
  `hub.list_capabilities()` 只返回公开元数据（`active` 为是否未撤销且未过期）。令牌跨重启有效。
- **权利**：

  | 权利 | 允许的操作 | 备注 |
  |---|---|---|
  | `read` | `search` / `get` / `list` | `write` 与 `confirm` 也蕴含 `read` |
  | `write` | `remember` / `update_metadata` / `reinforce` / `remove` | 含新建、确认覆盖、使用反馈（强化）、删除；使用反馈按**文档所在命名空间**检查与记账 |
  | `confirm` | `confirm_knowledge` | 独立的升级确认权，不随 `write` 默认下发 |

- **受限会话**：`let mut session = hub.session(&token)?;` 得到 `MemorySession<'_>`（借用 hub）。
  `session.search(q, &opts)` 返回 `SearchOutcome { hits, hidden }`：`hits` 只含令牌可读命名空间；
  `hidden` 是按同一检索模式本应命中、但因命名空间未授权被排除的条数（截断前统计，只给数量、不泄露正文）。
  `session.get(doc_id)` 读到未授权命名空间的文档返回 `PermissionDenied`（不存在的 doc 仍是 `Ok(None)`）；
  `session.list(...)` 只列出可读命名空间。越权的 `remember / confirm / update_metadata / remove` 返回
  `MemoryError::PermissionDenied`（退出码 1），磁盘不变。`SearchOptions::namespace(...)` 指向未授权命名空间同样拒绝。
- **审计**：`access/audit.log` 追加 JSONL，`hub.access_audit()` 可读。
  `kind` 为 `namespace_created / capability_granted / capability_revoked / denied`；`denied` 记录令牌公开 ID、标签、
  尝试的权利、目标命名空间（若已知）与 `detail`（`right_not_granted / namespace_not_granted / invalid_token / revoked / expired`）。
  **永不记录 secret 与知识正文**；审计是旁路记录（写失败不改变授权结果），坏行由 `doctor` 报告。
- **边界**：令牌是宿主签发的**句柄**，不是用户身份认证——库只能证明“调用方持有哪张令牌”，不能证明“谁在调用”；
  宿主必须像保管文件描述符一样保管明文。宿主直接拿 `MemoryHub` 就是全权；`MemorySession` 才是受限入口。
  本版保护域只覆盖**知识层**；staging / 上下文 / 快照 / 决策 / 行为仍是宿主私有的工作记忆。
  没有加密、速率限制、每命名空间配额；不支持多写者并发。

反哺来源（插件线的对话隔离 / 单向授权 / hidden 提示；游戏线的“scope 不是权限边界”、fail-closed 与格式版本门槛）
与后续 OS 路线图见 [`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md)。

### 10. 生命周期与回收（0.3，`main` 上未发布）

OS 的“页回收”：旧记忆要能退场，但不是删除。来源是游戏线 `lifecycle`（重要度衰减 / `pinned` / 强化 / 逐条报告）
与插件的重要度 / TTL 经验。**没有后台线程、没有自动调度**：宿主在合适的时候把自己的**逻辑时钟**
（`i64`，单位由宿主定义，内核不解释成秒 / 回合）传给 API。

**知识文档新增字段**（都可缺省；0.2.x 的旧文档读取时默认 `importance=3 / pinned=false / status=active / count=0 / 无锚点 / 无 TTL`）：

| 字段 | 默认 | 含义 |
|---|---|---|
| `importance` | `3` | `1..=5`。只参与生命周期计算与报告，**不改变** BM25 / RRF 排名与 trust 权重 |
| `pinned` | `false` | 跳过**自动**生命周期归档；手动 `archive()` / `remove` / `clear_all` 不受影响 |
| `status` | `active` | `active` 或 `archived`（软归档：文件、全文、向量、原 `importance` 全部保留） |
| `reinforcement_count` | `0` | 强化次数（`reinforce_knowledge` 递增） |
| `last_reinforced_at` | 无 | 逻辑时钟锚点：衰减与 TTL 都从它起算；没有锚点就不衰减、TTL 不生效 |
| `ttl` | 无 | 显式 TTL（逻辑时钟单位，必须 > 0）：`last_reinforced_at + ttl <= now` 时到期；每次强化续期 |

**写入 / 更新**

- `RememberRequest::importance(n).pinned(b).ttl(n).last_reinforced_at(now)`；`importance` 越界或 `ttl <= 0` 返回 `InvalidInput`。
  `remember` 是完整写入请求：确认覆盖会按本次请求写回生命周期字段、重置次数 / 锚点并复活为 `active`（与其它元数据同一语义）；
  同文 `remember` 仍是 `unchanged`，**不会**复活已归档文档——复活请用 `reinforce_knowledge`。
- `KnowledgeUpdate::new().importance(n).pinned(b).archive().activate().ttl(n).clear_ttl()`。
  `archive()` 是手动软归档（不删除、默认检索跳过、对 `pinned` 同样生效）；`activate()` 只改状态不提升重要度。

**衰减与 TTL（显式逻辑时钟）**

```rust
use agfm_core::{LifecyclePolicy, MemoryHub, RememberRequest, SearchOptions};

let doc = hub.remember(
    RememberRequest::new("临时结论", "project_facts")
        .doc_id("tmp_1")
        .importance(2)
        .ttl(100)
        .last_reinforced_at(0),
)?;
let policy = LifecyclePolicy::new(10); // 每 10 个时钟单位衰减 1 级；archive_at_or_below 默认 1，archive_expired 默认 true

let preview = hub.sweep_lifecycle(25, &policy, false)?; // 只读预览：不改盘、不改内存
let report = hub.sweep_lifecycle(25, &policy, true)?;   // 应用：逐条软归档
let archived = hub.search("临时结论", &SearchOptions::default())?; // 默认跳过 archived
let all = hub.search("临时结论", &SearchOptions::default().include_archived(true))?; // 仍可查看
let revived = hub.reinforce_knowledge("tmp_1", 25)?;    // 复活：importance+1、锚点刷新、TTL 续期
```

- **衰减**：`steps = (now - last_reinforced_at) / stale_after`（向下取整；`now <= anchor` 或没有锚点则 0），
  `effective_importance = max(1, importance - steps)`；当 `archive_at_or_below > 0 && steps > 0 && effective_importance <= archive_at_or_below` 时因
  `decayed` 归档。有效值只出现在报告里，**不回写**原 `importance`。`archive_at_or_below(0)` 关闭衰减归档。
- **TTL**：`archive_expired(true)`（默认）且 `ttl` 已到期（`now >= anchor + ttl`，两端用 i128 比较防溢出）时因 `ttl_expired` 归档。
  `archive_expired(false)` 或 `--keep-expired` 不按 TTL 归档。TTL 不按重要度自动缩放；需要缩放请由宿主按 `importance` 设置不同 `ttl`。
- **`pinned` 跳过自动归档**（Active 的 pinned 数量计入报告 `skipped_pinned`）；已 `archived` 的不会重复处理。
- **`sweep_lifecycle(now, &policy, apply)` / CLI `lifecycle <now> --stale-after N [--apply]`**：
  `apply=false` 只返回预计值（`LifecycleReport.applied=false`，`archived` 是候选）；`apply=true` 对每个候选**单独原子写盘**，
  仅改 `status / revision / updated_at / changes`（原因 `lifecycle_decayed` 或 `lifecycle_expired`），不删除文件、不改正文与向量。
  候选与报告按 `doc_id` 升序；报告逐条包含 `doc_id / namespace / reason / effective_importance / decay_steps`，
  汇总包含 `skipped_pinned / active / archived_total`。写盘中途失败立即报错：已归档的保持归档，重试只处理剩余候选（幂等）。
- **`reinforce_knowledge(doc_id, now)`**（CLI `knowledge reinforce <doc_id> --now N`）：`importance +1`（封顶 5）、
  `reinforcement_count +1`、`last_reinforced_at = now`（同时续 TTL）、`status = active`、`revision +1`、`changes += "reinforced"`。
  `now` 不能早于原锚点（逻辑时钟不倒退），否则 `InvalidInput` 且不改任何状态。
- **使用反馈按文档所在命名空间记账**：`MemorySession::reinforce(doc_id, now)` 需要**该文档所在命名空间**的 `write` 权利
  （`write` 蕴含 `read`，但 `read` / `confirm` 不能强化）；越权 `PermissionDenied` 并写入 `denied` 审计，文档不变。
  反馈记在文档自身（它所属的命名空间），不会被记到令牌碰巧拥有的另一个命名空间。
- **检索**：`SearchOptions::include_archived(true)` / CLI `recall --include-archived` 才返回 `archived`；`SearchHit` 新增
  `importance / pinned / status`。`get_knowledge` / `list_knowledge` 仍能看到归档文档（含全文），`knowledge_stats` / `list_namespaces` 计数包含归档。
  已归档文档仍参与同命名空间 + 同分类的同文 / 相似闸门（与游戏线一致：归档不是删除，也不让旧结论“隐身”后被重复写入）。
- **边界**：这是逻辑回收，不是后台 GC；不自动删除任何文件，不按真实时间流逝自动运行，不提供“过期即从磁盘消失”的保证；
  `clear_all` 仍清全部业务数据，`remove_knowledge` 仍是硬删除。TTL 起始锚点需要宿主在创建时传 `last_reinforced_at(now)` 或之后调用一次强化，否则 TTL 不生效。

### 11. 通用事件记忆 Episode 与显式巩固（0.4，`main` 上未发布）

staging / archival 保存原始过程，knowledge 保存结论；**Episode 补中间那层：宿主明确记录“何时、谁参与、发生了什么、因何而起”的可检索事件**。
它同样是通用结构（不是游戏专属）：示例里的“部署窗口”“工单变更”与游戏里的“角色承诺”用的是同一套字段。来源是游戏线 `episode.rs`，
core 把 `game_time` 改成宿主定义的逻辑时钟 `occurred_at: i64`，把 `scope` 改成 core 的 `namespace`。

```rust
use agfm_core::{ConsolidationPolicy, EpisodeRequest, EpisodeRole, EpisodeSearchOptions};

let episode = hub.record_episode(
    EpisodeRequest::new(10, "用户把部署窗口改到周三")
        .episode_id("evt-1")
        .namespace("alpha")
        .kind("decision")
        .role("user", EpisodeRole::Actor)
        .importance(4)
        .tag("deploy"),
)?;
let hits = hub.search_episodes("部署窗口", &EpisodeSearchOptions::default().namespace("alpha"))?;

// 更正：旧事件保留原文并指向替代；替代事件用新 ID，默认检索只看新事件。
let correction = hub.correct_episode(
    "evt-1",
    EpisodeRequest::new(11, "用户把部署窗口改到周四")
        .kind("decision")
        .role("user", EpisodeRole::Actor)
        .importance(4),
    "日期记错",
    12,
)?;

// 显式巩固：把重要的 Active 事件摘要原样写成知识，证据是 episode；冲突只报告、不自动确认。
let report = hub.consolidate_episodes(
    &ConsolidationPolicy::new("project_facts").min_importance(4).namespace("alpha"),
)?;
```

**Episode 卡片**（`episodes/<stem>_<hash>.json`，一条事件一个文件，原子写）：

| 字段 | 缺省 / 含义 |
|---|---|
| `episode_id` | 自动 `ep_<16hex>` 或显式 ID；**只追加**，已存在返回 `InvalidInput`，绝不覆盖 |
| `namespace` | 与知识共用命名空间、能力令牌保护域与过滤；不是普通标签 |
| `occurred_at` | 宿主定义的逻辑时钟 `i64`（与 0.3 的 `now` 同类；内核不解释成秒 / 回合） |
| `recorded_at` | 实际保存时间（RFC 3339），只作审计与排序平局 |
| `summary` / `kind` | 摘要（主要检索正文、显式巩固时就是知识正文）/ 类型（默认 `event`）；均须非空 |
| `participants` / `participant_roles` | 参与者 + `EpisodeRole::{Actor, Patient, Target, Beneficiary, Witness}` 类型化角色；被指派者自动并入 `participants` |
| `caused_by` | **直接**因果前置 Episode ID（不含传递闭包）；必须引用同命名空间里已存在的事件，不能引用自己 |
| `location` / `importance` / `tags` / `source` / `details` | 可选地点；重要度 1..=5（排序、巩固阈值）；标签；来源；任意结构化详情（原样保存、不索引） |
| `status` | `active`（默认）/ `retracted`（已撤回）/ `superseded`（已被更正）；后两者默认检索与巩固都跳过 |
| `status_reason` / `status_changed_at` | 最后一次撤回 / 更正的原因与逻辑时钟值 |
| `superseded_by` / `supersedes` | 旧事件指向替代事件；替代事件回指旧事件 |
| `revision` | 创建为 1；原事件每次撤回 / 更正 +1；**正文从不被覆盖** |

- **`EpisodeRequest::new(occurred_at, summary)`**：可链式 `.episode_id / namespace / kind / participant(s) / role(participant, role) / caused_by / location / importance / tag(s) / source / details`。
  规范化：trim 摘要 / kind / 参与者 / 标签 / 因果引用；参与者、标签、角色按规范化文本去重；任意空字符串、越界 importance、未创建命名空间、已存在 ID → `InvalidInput`（不写盘）。
  `Episode::evidence()` 生成 `Evidence { kind: "episode", reference: episode_id, at: Some(recorded_at) }`。
- **检索**：`hub.search_episodes(query, &EpisodeSearchOptions)` → `Vec<EpisodeHit { episode, score, snippet }>`。
  选项全部 AND：`top_k`（默认 10）、`namespace`、`participants`（必须全部出席）、`participant_roles`（必须全部匹配）、
  `location`、`kind`、`from_occurred_at / to_occurred_at`（闭区间）、`min_importance`、`include_withdrawn`。
  空查询 `""` 是按 `occurred_at` 倒序的浏览（同时间看 importance / 记录时间 / ID）；非空查询做词面 BM25（摘要、kind、参与者、地点、标签），
  没有共同 token 的事件不返回；它不是语义检索。默认只返回 `active`；`include_withdrawn(true)` 才纳入已撤回 / 已更正的旧事件；
  `get_episode` / `list_episodes` 始终能取到旧事件与全文。`list_episodes(namespace)` 按发生时间升序。
- **撤回** `hub.retract_episode(id, reason, at)` / CLI `episode retract <id> --reason R --at N`：只把原事件标为 `retracted` 并记录原因 / 时间 / `revision+1`；
  原文、参与者、角色等全部保留。同一原因重试幂等（不改写第一次的审计时间）；不能把已撤回改成别的原因，不能再撤回已更正的事件。
- **更正** `hub.correct_episode(id, replacement: EpisodeRequest, reason, at)` / CLI `episode correct …`：替代事件强制落在旧事件的命名空间，
  旧事件变成 `superseded` 并写 `superseded_by / status_reason / status_changed_at / revision+1`，新事件 `supersedes = 旧 ID`。
  旧事件必须 Active；替代事件不能沿用旧 ID；可以继续更正替代事件形成链式历史。
  相同参数重试幂等，包括“替代已落盘、旧还没标记”的中断窗口：重试复用内容相同、`supersedes` 指向旧事件的替代事件再完成旧标记，不重复追加。
  返回值 `EpisodeCorrection { episode_id, superseded_by: Option<String>, reason, at }`。
- **显式巩固** `hub.consolidate_episodes(&ConsolidationPolicy)`（CLI `episode consolidate …`）：
  `ConsolidationPolicy::new(category)` 默认 `min_importance = 4`、`max_items = 20`、所有 kind / 时间 / 命名空间；可 `.min_importance / namespace / episode_kind(s) / occurred_range / max_items`。
  - 只处理 `status=active` 的事件；`retracted` / `superseded` 一律跳过（`skipped_withdrawn`），不会自动把旧结论沉淀成新知识；
  - 知识的 `namespace` 永远等于来源事件命名空间；`text` 就是 `episode.summary`（不生成新事实、**不调用 LLM**）；`category` 由策略指定；
    `importance = episode.importance`、`tags` 沿用、`source = "episode:<id>"`、`provenance = model`、`verified = false`（默认未确认），
    `last_reinforced_at = None`（不伪造生命周期锚点）；
  - 走既有 `remember` 冲突闸门：新正文 → 新建并带证据（`created`）；完全同文 → 复用既有知识并补证据（`linked_existing`）；
    相似但不同 → 只报告 `needs_confirmation`（带既有 `doc_id / similarity / conflict_reason`），**不自动确认、不覆盖、不添加证据**；
  - 证据 `kind=episode + reference=id` 就是幂等账本：已有任意知识以该证据引用事件 → `already_linked`，不占尝试额度、不再创建；
    重复调用 / 重启后不会重复；单次可能部分成功，I/O 失败重试会跳过已关联条目；
  - `ConsolidationReport { scanned_episodes, skipped_withdrawn, skipped_by_policy, already_linked, deferred_by_limit, created,
    linked_existing, updated, needs_confirmation, items }`；`items` 逐条给出 `ConsolidationItem { episode_id, outcome, doc_id, similarity, conflict_reason }`。
    `max_items` 只限制本次未关联的尝试条数；`already_linked` 与策略不匹配的不占额度。
  - `hub.remember_from_episode(episode_id, RememberRequest)` 是单条版本：要求请求与事件同命名空间、事件 Active；补上 episode 证据后走 `remember`；
    `unchanged` 且缺证据时用 `KnowledgeUpdate::evidence` 补（revision 可能 +1）；按 `kind + reference` 幂等。
- **访问控制**（同样适用于 Episode）：`MemorySession::record_episode / get_episode / list_episodes / search_episodes / retract_episode /
  correct_episode / remove_episode`。按事件自身 `namespace` 检查对应权利：读需要 `read`，记录 / 撤回 / 更正 / 删除需要 `write`；
  只读令牌不能写；越权 `PermissionDenied` + denied 审计、磁盘不变。受限 `search_episodes` 返回 `EpisodeSearchOutcome { hits, hidden }`，
  `hidden` 只给不可读命名空间里本应命中的数量、不泄露正文。`consolidate_episodes` / `remember_from_episode` 与 `lifecycle` 一样是**宿主命令**，不通过 `MemorySession` 暴露，CLI 带令牌会被拒绝。
- **存储 / 体检 / 清空**：`episodes/` 下每条一个 JSON；JSON 损坏、`episode_id` 与文件名不匹配、重复 ID 的文件会被加载跳过并进入受保护路径，写入 / 删除拒绝覆盖，
  `doctor` 的 `episodes` 层报告（并报告越界 `importance`、非法 `namespace`）；`get/list` 仍能看到字段越界但可解析的事件。`clear_all` 把 `episodes/` 纳入同一 rename 事务并在提交后清空；
  `hub.stats()` 新增 `episodes` 与 `episodes_by_namespace`。
- **边界**：Episode 目前没有知识那样的 `pinned / status=archived / ttl` 生命周期清扫（`importance` 只用于排序和巩固阈值；撤回 / 更正是事实性退场，不是软归档）；
  不自动巩固、不自动摘要、不抽取实体或因果；**撤回 / 更正不会自动改写已经巩固的知识**（知识仍带着指向旧事件的证据，是否需要复核 / 归档由宿主决定）；
  没有跨 episode 的因果传递闭包或图查询（留给 0.5 关系图）；单篇文件存储，不是大规模事件流数据库。

### 12. 概念关系图与有界多跳联想（0.5，`main` 上未发布）

知识是结论，Episode 是事件；**概念关系图补“概念之间怎么联系”**：`Deploy` 是 `Server` 的什么、哪些知识提到了它们。
它是宿主显式维护的概念 / 关系图——**不自动抽取实体、不调用 LLM 发现关系**，只做确定性的词面种子匹配、加权遍历与解释。

```rust
use agfm_core::{AssociationOptions, ConceptRequest, RelationRequest};

hub.upsert_concept(ConceptRequest::new("deploy", "Deploy Service").alias("deploy"))?;
hub.upsert_concept(ConceptRequest::new("server", "Server"))?;
hub.relate(RelationRequest::new("deploy", "server", "runs_on").weight(0.8))?;
// 知识文档用概念引用接入图（remember / update 时也可以传 concepts）：
hub.remember(
    agfm_core::RememberRequest::new("Deploy service runs on server", "ops").concept("deploy"),
)?;

let result = hub.associate("deploy", &AssociationOptions::default().top_k(5))?;
for hit in &result.concepts {
    // score 随跳数与边权衰减，path 给出从种子到该概念的最佳路径
    println!("{} score={} path={:?}", hit.concept.concept_id, hit.score, hit.path);
}
for item in &result.knowledge {
    // 分数 = 文档引用的已到达同命名空间概念中的最高分
    println!("{} score={} matched={:?}", item.doc.doc_id, item.score, item.matched_concepts);
}
```

**概念节点**（`graph/graph.json` 的 `concepts`，按 ID 排序）：

- `Concept { concept_id, namespace, name, aliases, description, created_at, updated_at }`；`concept_id` 全 workspace 唯一，
  `namespace` 默认 `default`。同一 ID 不能属于两个命名空间（`upsert_concept` 返回 `InvalidInput`，不能借此移动概念）。
- `ConceptRequest::new(concept_id, name)` + `.namespace(...) / .alias(...) / .aliases(...) / .description(...)`；
  `upsert_concept` 是完整替换（保留 `created_at`），名称非空，别名 trim 后按规范化文本去重并丢弃空串，描述 trim 后空 → `None`；目标 namespace 必须已创建。
- `get_concept(id)` / `list_concepts(namespace)` / `remove_concept(id)`；`remove_concept` 会**级联删除所有引用该概念的关系**，但知识文档 `concepts` 上的字符串引用不动（变成不可达）。

**有类型 / 权重关系**（`graph/graph.json` 的 `relations`，按 `relation_id` 排序）：

- `Relation { relation_id, namespace, from, to, kind, weight, note, created_at, updated_at }`；
  `relation_id = rel_<sha256(namespace + "\n" + from + "\n" + kind + "\n" + to)[..24]>`，所以关系 ID 与命名空间 / 端点 / kind 绑定。
- `RelationRequest::new(from, to, kind)` + `.weight(w) / .note(n)`；`weight` 默认 1.0，必须是有限数且在 `(0, 1]`；`kind` 非空；不能自环。
  两端概念必须已存在且**在同一命名空间**（跨命名空间边拒绝：`InvalidInput`）。
- 关系是**有向**的（`from → to` 与方向一起保存）；同一 `(from, kind, to)` 再次 `relate` 是更新 `weight / note`（保留 `relation_id` 与 `created_at`）；
  kind 不同或方向不同是另一条边。联想遍历时把边按**双向**走（否则只能从根往外），但返回的 `Relation` 保留原方向。
- `get_relation(relation_id)` / `list_relations(namespace)` / `unrelate(relation_id)`；不存在返回 `false`。

**知识引用概念**（`KnowledgeDoc.concepts: Vec<String>`）：

- `RememberRequest::concept(id) / .concepts(...)`；`remember` 新写入时会 trim、去空、按原样字符串去重；
  `KnowledgeUpdate::concepts(...)` 完整替换 / `.clear_concepts()` 清空，`update_metadata` 写入时同样规范化并记录 `metadata_updated`（实际变化才涨 revision）。
- `remember` 确认覆盖是完整写入语义：`concepts` 像 `tags` 一样按本次请求重置（不传就清空）；`unchanged` 不会改已有文档，补引用请用 `knowledge update`。
- 引用 **不要求此刻存在**，也不校验命名空间；未知 / 被删除 / 别的命名空间的概念在关联时被忽略。
  匹配最终知识时只认“已到达且与文档同命名空间”的概念，跨命名空间引用不会让文档被借用匹配。

**有界多跳联想** `hub.associate(query, &AssociationOptions)` / CLI `graph associate`：

| 选项 | 默认 | 含义 |
|---|---|---|
| `max_hops` | 2 | 最多几跳；允许 `1..=8`；种子为 0 跳，结果 `hops` / `path` 与之一致 |
| `top_k` | 10 | 最终知识返回条数（必须 > 0）；不截断概念路径 |
| `hop_decay` | 0.5 | 每跳额外衰减，`(0, 1]`；路径分 = 种子分 × Π(边权 × hop_decay) |
| `min_score` | 0.05 | 低于该路径分的中间 / 结果概念被剪枝，`[0, 1]`（种子本身保留） |
| `relation_kinds` | 空 = 全部 | 只允许这些 kind 参与遍历（按规范化 kind 比较） |
| `seeds` | 空 | 显式种子概念 ID；不存在或在当前范围外 → `NotFound`；可与文本种子并存，显式种子分 1.0 |
| `namespace` | `None` = 所有 | 只在单个命名空间内联想（概念与最终知识都受限） |
| `include_archived` | false | 最终知识是否也包含已软归档（Archived）的文档 |

- **文本种子**：查询与概念名 / 概念 ID / 别名 / 描述规范化后完全相等 = 1.0；查询包含长度 ≥2 的该词 = 0.9；
  查询的 token 全在该词 token 集合内 = 0.75。空查询没有文本种子（除非给 `seeds`）。匹配是词面的，不是语义的。
- **路径**：从种子出发做最多 `max_hops` 轮的加权松弛（同一节点保留更高分路径；分数低于 `min_score` 剪枝）；
  `ConceptHit { concept, score, hops, path }`，分数四舍五入到 4 位；概念按分数降序、ID 升序。`GraphAssociation { query, seed_concepts, concepts }`。
- **最终知识**：按 `options.namespace`（若设置）、生命周期（默认只 Active；`include_archived(true)` 可含归档）、
  （会话层）令牌可读命名空间过滤；文档分数 = 它引用的已到达同命名空间概念的最高分，`matched_concepts` 按分数降序 / ID 升序；
  知识按分数降序、`doc_id` 升序，再截断到 `top_k`。`AssociatedKnowledge { doc, score, matched_concepts }`，`AssociationResult { query, seed_concepts, concepts, knowledge }`。
- **保护域**：`MemorySession::upsert_concept / get_concept / list_concepts / remove_concept / relate / unrelate / get_relation / list_relations / associate`。
  概念 / 关系按自身 `namespace` 检查 `read` / `write`；`list_*` 只列可读命名空间；`get_*` 越权 `PermissionDenied`；
  `relate` 需起点命名空间的 `write` 且拒绝跨命名空间端点。受限 `associate` 只在可读命名空间内播种 / 遍历并只返回可读命名空间的最终知识；
  范围外显式种子与不存在一样是 `NotFound`。关联结果**不提供 hidden 计数**（不返回、也不列出未授权命中数量）。
- **存储 / 体检 / schema**：图存 `graph/graph.json`（`format = "agfm-concept-graph"`、`version = 1`），单文件原子写；
  `open` 时格式 / 版本 / 键与内嵌 ID / 派生 relation_id / 端点存在与同命名空间等任一不合法 → `Corrupt`（fail-closed）；
  `doctor` 的 `graph` 层只读报告同一套校验。`clear_all` 把 `graph/` 纳入同一 rename 事务并在提交后清空；`hub.stats()` 新增
  `concepts / relations / concepts_by_namespace`。**磁盘 schema 升为 5**（旧 workspace 打开自动升 meta，0.5 之前的二进制拒绝 v5）。
- **边界**：不做自动实体抽取 / LLM 抽关系 / 图嵌入；不是图数据库（整图内存 + 单 JSON，适用于中小规模知识图，不是百万节点压测过的引擎）；
  只做最多 8 跳的加权联想，不提供通用图查询 / 最短路径算法 / 传递闭包；`top_k` 只限制知识，不限制到达的概念数量；
  删除概念不会清理知识里的引用（变不可达）；没有专门的关系生命周期或版本历史（更新关系只改 weight / note，删除不保留旧边）。

---

## 配置

```rust
let config = Config::new("my_workspace")
    .with_context_max_tokens(8_000)
    .with_context_eviction_ratio(0.5)
    .with_staging_roll_hours(1)
    .with_rag_top_k(5)
    .with_review_high_risk_only(true)
    .with_snapshot_on_context_clear(true)
    .with_retention_days(7)
    .with_conflict_threshold(0.6)
    .with_hybrid_vector_weight(0.5);
let hub = MemoryHub::with_config(config)?;
```

| 字段 | 默认值 | 说明 |
|---|---|---|
| `workspace` | `agfm_core_data` | 数据目录 |
| `context_max_tokens` | `128000` | 上下文窗口估算 token 上限，必须 > 0 |
| `context_eviction_ratio` | `0.5` | 超限时一次淘汰最旧内容的比例，`(0, 1]` |
| `staging_roll_hours` | `1` | 流水滚动小时数，`1..=24` |
| `rag_top_k` | `5` | 检索默认返回条数，必须 > 0 |
| `review_high_risk_only` | `true` | `true`：只审查高风险；`false`：中风险也审查 |
| `snapshot_on_context_clear` | `true` | 清空上下文前自动快照 |
| `retention_days` | `7` | 流水文件保留天数；`full_cleanup` 按文件修改时间清理过期文件（跳过当前活动文件） |
| `conflict_threshold` | `0.6` | 同分类相似文本冲突阈值（Jaccard），`0` 关闭相似度拦截（完全同文仍去重） |
| `hybrid_vector_weight` | `0.5` | hybrid RRF 中向量通道权重，`[0, 1]` |

`MemoryHub::with_config` 会先 `validate()`；非法配置返回 `MemoryError::Config`，不会创建半个 hub 或残留锁。

---

## 数据目录与持久化边界

```text
my_workspace/
├── meta.json                    # {"format":"agfm-core","schema_version":5,...}
├── .agfm.lock                   # 独占锁文件（内容无意义，不要删）
├── context_state.json           # 结构化上下文状态
├── access/                      # 保护域（0.2.0 起）：clear_all 不清
│   ├── namespaces.json          # 命名空间注册表（含 default）
│   ├── capabilities.json        # 令牌元数据 + secret 的 SHA-256（不含明文）
│   └── audit.log                # 命名空间创建 / 签发 / 撤销 / 拒绝访问（JSONL）
├── staging/
│   └── staging_20261217T1900.jsonl
├── archival/
│   ├── action_logs.jsonl        # 每行 START_MARKER 或 ARCHIVE_ENTRY
│   └── ...
├── snapshots/
│   └── before_config_change_20261217_193000.json
├── knowledge/
│   └── k_921036f3a1b2_3f6a1c2d.json  # 0.3 起含 lifecycle 字段
├── episodes/                    # 0.4（未发布）通用事件记忆
│   └── ep_0123456789abcdef_<hash>.json
├── graph/                       # 0.5（未发布）概念关系图（整图一个原子写 JSON）
│   └── graph.json
└── workflow/
    ├── behaviors/<stem>_<hash>.json
    ├── reviews/decision_<16hex>.json
    └── transitions.log
```

**保证**

- 所有整文件 JSON 状态（meta / context / 知识 / Episode / 概念图 / 快照 / 行为 / 决策审查）通过临时文件 + `sync_all` + rename 原子替换；
- 命名空间、能力令牌与审计同样是磁盘上的 JSON / JSONL；secret 只保存 SHA-256 摘要，`list_capabilities` / 审计 / 日志都不回显明文；
  能力核验失败、越权访问一律 `PermissionDenied`，受限会话不改写磁盘；
- 生命周期软归档只改 `status / revision / updated_at / changes`，正文与向量原样保留；`sweep_lifecycle` 对每个候选单独原子写盘，
  中途失败时已经归档的保持归档、重试只处理剩余候选；预览（`apply=false`）不写盘；
- Episode 逐条原子写盘；撤回 / 更正只追加审计字段（`status / status_reason / status_changed_at / superseded_by / revision`），原文不覆盖；
  更正必要时先写替代事件再标记旧事件，相同参数重试幂等（复用内容相同的替代事件），不重复追加；损坏 / 错绑的 Episode 文件进入受保护路径、永不覆盖；
- 概念图整图一个 JSON：每次写先克隆状态、写盘成功后才替换内存；格式 / 版本 / 键与内嵌 ID / 派生 relation_id / 端点校验失败时 `open` 返回 `Corrupt`（fail-closed），
  `doctor` 只读报告同样的问题；`clear_all` 清空图并重建空目录；
- 内存状态在写盘失败时回滚：`ContextWindow` 的 `add / clear / restore_*` 失败不留下幽灵条目；`remove_knowledge` 删除失败时保持内存与磁盘一致；`clear_context` 清空失败时会回滚本次自动快照；行为状态变化先把 pending 迁移意图写入行为 JSON，再追加带同一 `transition_id` 的 `transitions.log` 行，最后清除 pending；普通失败会撤销刚发布的状态，进程中断则由下次打开补齐或清理日志；
- 同一个 workspace 只能被一个 `MemoryHub` 实例打开（同进程 / 跨进程）：打开时对 `.agfm.lock` 取操作系统级独占锁，拿不到返回 `MemoryError::Locked`；进程崩溃由操作系统自动释放锁；
- 流水与归档的 JSONL 追加是“写入 + flush”；单行坏数据被读取时跳过，`doctor()` 可查；重新打开会修复被截断的行尾；
- `full_cleanup()` 先归档；本次归档有 `failed` 条目（包括无法解析的坏行）时跳过过期文件清理；当前正在写的文件永不清理；
- `clear_all()` 是跨全部 Store 的 rename 事务：先把 staging、archival、snapshots、knowledge、episodes、graph、workflow 数据与 `context_state.json` 原子移入 workspace 下的 `.agfm-clear-tx/` 备份并写 `preparing` 清单，全部移走后才写 `committed`；移动或提交前失败会全部移回原处，内存状态不变。成功提交后重置各 Store、创建空目录并清理备份；进程中途退出时，下次打开会自动回滚未提交事务或完成已提交事务的清理。`meta.json`、锁与空目录结构保留，hub 可继续使用。

**不保证**

- 不是数据库事务：一次整理跨多个分类文件，不是全局原子提交（靠 `dedup_id` 幂等重放收敛）；每次 JSONL 追加不调用 `fsync`，掉电可能丢最后若干条已 flush 的记录；
- 没有多写者并发协调；不要绕过 `MemoryHub` 直接改文件再同时读写。单写者、串行调用是设计前提：上层 Store 的构造器仅 crate 内部可见，外部统一通过 `MemoryHub` 使用，且其写 API 要求 `&mut self`（`&self` 方法只读）；
- 访问控制覆盖**知识层、Episode 事件层与概念关系图**的命名空间与能力令牌：令牌是宿主签发的句柄而不是用户身份认证，不能防宿主自己拿
  `MemoryHub` 越权；staging / 上下文 / 快照 / 决策 / 行为仍是宿主私有。没有数据加密 / 脱敏；数据目录里可能是完整用户对话；
- `doctor` 只检查元数据、类型与可解析性，不做跨层一致性校验，例如不会验证归档 dedup 是否覆盖 staging 全部记录。

**数据体检**

```bash
agfm -w project_001_memory doctor
```

`diagnose_workspace(path)` 与 `MemoryHub::doctor()` 只读扫描 meta、context、staging、archival、snapshots、
knowledge（含 `doc_id` ↔ 文件名绑定、重复 ID 与越界 `importance` / 非正 `ttl` 的报告）、episodes（`episode_id` ↔ 文件名绑定、重复 ID、越界 `importance` / 非法 `namespace`）、access（命名空间 / 能力 / 审计）、graph（概念键 / 名称 / namespace、规范 relation_id、权重、端点存在与同命名空间）、workflow 下的 JSON / JSONL 与 transitions 日志，返回
`DoctorReport { healthy, busy, checked_files, issues }`；每条 issue 带 `layer / path / line / message`。
`access/namespaces.json` 或 `access/capabilities.json` 语义非法 / 损坏时 `MemoryHub::open` fail-closed 返回 `Corrupt`。
诊断不构造 `MemoryHub`、不创建目录或文件，也不会写文件内容，因此在 `meta.json` 或 `context_state.json` 已损坏时
仍能给出报告；目录枚举失败也会成为 issue。发现损坏时 CLI 退出码为 2。
独立 `diagnose_workspace` 会对已存在的 `.agfm.lock` 尝试取得共享锁并在扫描期间持有：若已有活跃写者，
它返回 `healthy=false, busy=true, checked_files=0` 与一条 `layer="workspace"` 的“请稍后重试”提示，而不是把
正在写入的尾行误报为损坏；写者关闭后再运行即可扫描。已经持有独占锁的 `MemoryHub::doctor()` 直接扫描自己的
workspace，不受此限制。`busy=true` 只表示没有扫描，不代表数据损坏。

---

## 与 `ai-game-for-memory` 并行及数据兼容

`agfm-core` 是从原通用引擎派生的一条独立并行线；原仓库与原包继续保留，不是替代或下线关系。两条线从 schema v1 布局出发，本目录没有仅因品牌变化而重写业务数据；**0.5（未发布）起 core 的 schema 为 5**，游戏线仍是 v1 布局，两边不再保证互相回退读取：

- **Rust 依赖**：把依赖名改为 `agfm-core = "0.2.1"`，代码里的 `use ai_game_for_memory::...` 改为
  `use agfm_core::...`；`MemoryHub` 等公开 API 不变（新增字段 / 变体见 CHANGELOG）。
- **命令行**：二进制仍叫 `agfm`，环境变量仍是 `AGFM_WORKSPACE`，子命令与 JSON 输出不变。
- **默认数据目录**：从 `ai_game_for_memory_data/` 改为 `agfm_core_data/`。旧目录不会被自动移动；用
  `-w ai_game_for_memory_data` 指向它，或先备份再把目录改名。
- **workspace 标识**：新 workspace 的 `meta.json` 写 `"format": "agfm-core"`。打开已有 workspace 时，
  当前版本同时接受旧标识 `"ai-game-for-memory"`，且不会擅自改写它，所以原来的 `agfm` 0.1.x 仍可读取；
  `doctor` 也把两种标识都视为健康。旧二进制不能打开由 `agfm-core` 新建的 workspace。
- **schema v1 → v2（0.2.0）**：知识 JSON 新增 `namespace`（旧文件缺省读为 `default`）；workspace 新增 `access/` 保护域状态。
  打开 v1 workspace 时自动把 `meta.json` 的 `schema_version` 写为 2 并补建 `access/`（含 `default`）；`format` 标识保持原值。
  0.1.0 二进制会拒绝 schema v2——不能把 v2 workspace 回退给旧版本写。升级前备份整个 workspace，升级和回退都应先关闭所有 `MemoryHub` 实例。
- **schema v2 → v3（0.3，未发布）**：知识 JSON 新增生命周期字段 `importance / pinned / status / reinforcement_count / last_reinforced_at / ttl`（旧文件全部有缺省值，
  读取即 `active / 3 / 未固定 / 无锚点 / 无 TTL`）。打开 v2 workspace 自动把 `meta.json` 的 `schema_version` 写为 3；0.2.x 二进制会拒绝 schema v3
  （避免旧二进制读入后丢掉生命周期字段）。仍然只建议升级前备份，并由新版本打开完成 meta 升级。
- **schema v3 → v4（0.4，未发布）**：workspace 新增 `episodes/` 目录（通用事件记忆）；知识文档的字段形状不变。
  打开 v3 workspace 自动把 `meta.json` 的 `schema_version` 写为 4；0.4 之前的二进制（0.2.x / 0.3.x）会拒绝 schema v4，避免旧版本忽略事件目录或新字段。
- **schema v4 → v5（0.5，未发布）**：workspace 新增 `graph/` 目录（概念关系图），知识文档新增默认空的 `concepts` 字段（旧知识读作无概念引用，无需手工迁移）。
  打开 v4 workspace 自动把 `meta.json` 的 `schema_version` 写为 5；0.5 之前的二进制会拒绝 schema v5，避免忽略图或写回时丢掉知识的概念引用。
- **其它磁盘内容**：staging、archival、snapshots、workflow 与 `context_state.json` 的格式未变。

原包 `ai-game-for-memory` 继续独立开发；其 0.1.0–0.1.2 发布记录作为 `agfm-core` 的共同历史来源保留。

---

## 与 Python 原型的数据兼容性

这是一次重构而不是原地升级，磁盘格式有变化：

- **可读**：旧的 `context_state.json`（`context_window` 纯文本）会被转换读取；快照里的旧纯文本 `context` 可恢复；`staging/*.jsonl`、`archival/*.jsonl`、`workflow/behaviors/*.json` 的字段形状基本一致，通常可直接读取；
- **不自动迁移**：原型的知识在 `rag_index/documents/`，Rust 版读 `knowledge/`；旧决策记录的字段结构不同（没有新的 `audit` / `irreversible` 语义）；原型 `workflow/reviews` 可能被 `doctor()` 标为不可解析；
- 如果需要迁移旧知识：读取旧 JSON 的 `doc_id / text / category`，用 `RememberRequest::new(text, category).doc_id(id).verified(true).provenance(Provenance::Authored)`（或先按模型自述写入再确认）重新 `remember` 即可；旧向量是 128 维 CRC32 哈希向量但分词实现不同，不建议直接复用。

---

## 测试与质量门禁

主要面向 **Windows**（`x86_64-pc-windows-msvc`），CI 跑 `windows-latest`、工具链固定 **Rust 1.85.1**。
当前版本的本地门禁在 Windows + Rust 1.100.1（stable）上执行（本版没有使用高于 1.85 的语法 / API）：

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings   # CI 中运行
cargo test
cargo run --example demo
```

测试共 **189** 项：47 个单元测试 + 141 个集成测试（流水 / 归档 / 快照 / 上下文 / 知识检索 / 决策 / 行为 / 总控与体检 / 访问控制 / 共同底座回归 / 生命周期 / 事件记忆 / 概念关系图 / CLI 端到端 / 故障注入回归）+ 1 个文档测试。覆盖包括：

- 流水按小时滚动、重启恢复序号与 `dedup_id`、半行修复、坏行跳过与 `doctor` 报告；
- 归档路由 / 幂等重放 / 强制分类 / 坏行容忍 / 过期文件清理；
- 快照命名冲突、名称与前缀查找、路径穿越防护、空上下文恢复、上下界淘汰与截断；
- 知识新建 / 重复 / 相似冲突 / 显式 ID 覆盖 / 历史记录 / 确认升级 / 元数据更新（设置、清空、无变化、非法输入、索引重建与持久化）/ 删除 / 可信度降权 / 外部向量 / 摘要；
- 决策 6 种闸门与“理由长度不影响结论”、行为三态与审计日志；
- 独占锁与释放、格式版本、旧 workspace 标识兼容、总体统计、`clear_all` 事务及未提交回滚 / 已提交清理恢复、活跃写者时独立 doctor 的 `busy` 报告、损坏体检、重启恢复；
- `agfm` 的 stage→archive→remember→recall→knowledge update→snapshot→context→stats→doctor→clear-all 等端到端流程与错误退出码。
- 失败注入回归：只读/拒绝写入目录场景下的上下文回滚、清空失败自动快照回滚、`stage` 流水补偿、知识删除与行为日志一致性、pending 迁移在两种中断窗口后的恢复、非活动旧文件的坏行阻断过期清理、截断 UTF-8 尾部恢复、独立 doctor、外部向量维度校验、全角/组合字符摘要与快照排序。
- **访问控制（0.2.0，新增 14 项）**：命名空间名校验 / 持久化 / 计数、跨命名空间冲突隔离与 `doc_id` 全局唯一、能力按命名空间与权利隔离、
  `write`/`confirm` 蕴含 `read` 但互不包含、令牌签发校验与去重、撤销幂等、过期 / 篡改 / 无效令牌拒绝、重开保留与 secret 不落盘、
  审计事件与“不含 secret / 正文”、`clear_all` 保留保护状态、doctor 的 `access` 层与 fail-closed、v1 → v2 迁移、
  以及 `namespace` / `capability` / `--token` / `--namespace` / `hidden` JSON 的 CLI 端到端。
- **共同底座回灌（0.2.1，新增 16 项）**：`tests/shared_core_regressions.rs` 12 项——损坏知识文件不被覆盖、哈希碰撞拒写（知识 + 行为）、
  确认覆盖改自己的向量维度、空查询 / `Bm25` 的选项校验、超限上下文下一次 `add` 规范化、确认覆盖合并证据、重复知识 / 行为文件
  fail-closed 且 doctor 报告、doctor 报告未恢复事务目录、只读锁文件不阻断只读 doctor、长名称文件名有界、快照绝对时间排序、
  改分类不能绕过相似闸门；另有 `util` 的 SHA-256 KAT / Windows 设备名 / 长 stem 有界与 `staging` flush 失败 4 项单元测试。
- **生命周期与回收（0.3，未发布；新增 18 项）**：`tests/lifecycle.rs` 12 项 + `tests/cli_lifecycle.rs` 2 项 + `lifecycle` 单元 4 项——
  旧文档 / schema 2→3 缺省、importance / ttl 校验、衰减步数与封顶、预览不改盘 / 应用软归档不删除 / 重复应用幂等、
  archive_at_or_below 阈值与 0 关闭、pinned 跳过自动但允许手动、TTL 到期与强化续期、强化 +1 / 封顶 / 拒绝时钟倒退、
  元数据更新、报告命名空间、令牌强化只按文档命名空间记账（越权拒绝并审计）、确认覆盖按请求重置生命周期并复活、
  doctor 报告越界字段、`lifecycle` CLI 的预览 / 应用 / include-archived / reinforce。
- **通用事件记忆（0.4，未发布；新增 13 项）**：`tests/episode.rs` 11 项 + `tests/cli_episode.rs` 2 项——
  事件记录 / 字段规范化 / 重复 ID 不覆盖 / 因果必须引用同命名空间已存在事件、角色与参与者 /
  空查询倒序浏览与 BM25、全部过滤条件与参数校验、撤回幂等且默认隐藏 / `include_withdrawn` 可查、
  更正保留旧原文与双向指针 / 强制同命名空间 / 链式更正 / 相同参数幂等与中断后重试、显式巩固
  （证据幂等 / 同文复用 / 相似冲突只报告 needs_confirmation / 不确认不覆盖）、策略过滤与 `max_items`、
  `remember_from_episode` 同命名空间与 Active 约束、Episode 持久化 / `clear_all` / schema 升级、
  doctor 的错绑与越界字段、受限会话的命名空间读写 / hidden 计数 / 越权审计，以及 `episode` CLI 全流程与令牌边界。
- **概念关系图（0.5，未发布；新增 9 项）**：`tests/graph.rs` 7 项 + `tests/cli_graph.rs` 2 项——
  概念 CRUD / 命名空间 / 别名规范化 / 同 ID 跨命名空间拒绝 / 删除级联关系；
  关系校验（自环 / 权重 / 空 kind / 跨命名空间端点）/ 同三元组 upsert / 方向与 kind 区分 / 精确删除；
  知识 `concepts` 的 remember / update / clear / 确认覆盖重置；空查询种子、文本种子打分、加权多跳分数 / 路径 / `max_hops` 边界 /
  `min_score` 剪枝 / 显式种子 / relation-kind 过滤 / 参数校验；最终知识按命名空间、生命周期、同命名空间概念引用、分数与 `top_k` 过滤；
  受限会话的种子 / 路径 / 知识可见性与读写权利、跨命名空间关系拒绝、越权审计；图持久化 / schema 5 / `clear_all` / `graph` doctor 与 fail-closed；
  `graph` CLI 全流程、知识概念选项与令牌边界。

CI 见 [`.github/workflows/tests.yml`](.github/workflows/tests.yml)。

---

## 已知限制与后续方向

**有意不做 / 已接受的边界**

1. 检索是词面 BM25 + 词袋哈希向量；同义改写、跨语言语义召回做不到（可传外部 embedding 自己补语义通道）；
2. 冲突检测是 token 集合 Jaccard，可能漏报、误报；阈值可配，0 关闭；被拦截的条目不会自动排队，需要调用方采纳 `needs_confirmation` 的返回；
3. 可信度字段是宿主声明，库无法验证“用户真的确认过”；把它暴露给模型时，规则是：模型调用默认 `model` / 未确认，只有独立的人类确认入口才调用 `confirm_knowledge`；
4. 决策审查是流程而不是安全边界；风险标签与可逆性声明由调用方负责；
5. 没有多写者 / 分布式 / 加密 / 事务 WAL / 大规模（百万级文档）性能验证；
6. token 是启发式估算，不是任何模型的真实 tokenizer；
7. 命名空间 / 能力令牌覆盖**知识层、Episode 事件层与概念关系图**（0.2.0 知识层，0.4 扩展到 Episode，0.5 扩展到图）：令牌是宿主签发的句柄，不是用户身份认证；宿主持有 `MemoryHub` 即全权；
   没有速率限制、配额、加密；审计是旁路尽力记录，不是防篡改日志；命名空间不可删除、`doc_id` / `episode_id` / `concept_id` 全 workspace 唯一。
8. 生命周期是**逻辑回收**，不是后台 GC：不自动按墙钟运行、不自动删除；`ttl` / 衰减都依赖宿主传入的 `now` 与 `last_reinforced_at` 锚点
   （没有锚点就不衰减、TTL 不生效）；TTL 不按重要度自动缩放；归档文档仍参与同命名空间 + 同分类的冲突闸门。
9. Episode 目前没有知识那样的 `pinned / archived / ttl` 生命周期清扫（`importance` 只参与排序与巩固阈值）；撤回 / 更正是事实性退场、不是软归档。
   不自动巩固、不自动摘要、不抽取实体或因果；**撤回 / 更正不会自动改写已经巩固的知识**（知识仍带指向旧事件的证据，由宿主复核 / 归档）；
   没有跨 Episode 的传递闭包 / 图查询；事件检索是词面的，不是语义的。
10. 概念关系图是宿主显式维护的中小规模图（整图一个 JSON、内存索引）：不自动抽实体 / LLM 发现关系，不做图数据库的通用查询 / 最短路径 / 传递闭包；
    文本种子是词面匹配；`top_k` 只限制知识不限制到达的概念数量；删除概念不清理知识里的引用；关系无生命周期 / 版本历史；
    受限 `associate` 不报告 hidden 计数（只返回可见内容）。

**后续可做（按价值排序）**

- [x] 显式的命名空间 / 权限（0.2.0：命名空间 + 能力令牌 + 访问审计 + 跨命名空间受限检索与 hidden 计数）；
- [x] 生命周期与回收（0.3，未发布；来自游戏线 `lifecycle` + 插件重要度 / TTL）：重要度、强化、显式逻辑时钟衰减、TTL、软归档；
- [x] 通用事件记忆 Episode（0.4，未发布；来自游戏线）：命名空间作用域 / 参与者角色 / 直接因果 / 更正撤回 / 显式巩固；
- [x] 知识关系图（0.5，未发布）：概念节点 + 有类型 / 权重关系 + 知识概念引用 + 有界多跳联想（带路径解释）；
- [ ] 全量记忆检查点与时间线分支（0.6，来自游戏线 `checkpoint`）；
- [ ] 版本化命令协议（0.7，来自游戏线 `EngineEnvelope` / bridge，独立 opt-in 包）；
- [ ] 配额 / 批事务 / 回滚失败后的 poisoned 隔离（0.8，来自游戏线有界状态 + 插件 runtime scope 回收）；
- [ ] 更结构化的决策理由（不是长度，而是引用证据 / 关联快照），以及可恢复操作自动校验前置快照存在；
- [ ] 长文档分块与 chunk 级评分、可选真实 embedding / reranker trait；
- [ ] 可选 HTTP / MCP 适配层（独立 opt-in crate，不进入核心依赖）；
- [ ] 与原型 `rag_index/documents` 的一键导入命令；
- [ ] 基准数据（延迟、召回、体积）与规模压测。

OS 方向的来源分析、已吸收的机制与完整路线图见 [`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md)。
设计取舍的详细解释见 [`docs/DESIGN.md`](docs/DESIGN.md)；版本变化见 [`CHANGELOG.md`](CHANGELOG.md)；
本版发布说明见 [`docs/release-notes-agfm-core-v0.2.1.md`](docs/release-notes-agfm-core-v0.2.1.md)；
上一版见 [`docs/release-notes-agfm-core-v0.2.0.md`](docs/release-notes-agfm-core-v0.2.0.md)。
共同底座的共享模块清单与回灌约定见 [`docs/SHARED_CORE.md`](docs/SHARED_CORE.md)。

---

## 致谢与许可

- 思路来自本仓库的 Python 原型，以及同作者的 DSH 记忆插件 [`dsh-ai-for-memory`](https://github.com/kuugakw/dsh-ai-for-memory)：来源治理、冲突闸门、结构化决策审查、RRF 检索、原子写入 / 锁 / 体检，以及 0.2.0 的对话隔离 / 单向授权 / hidden 提示等经验均来自它在真实使用中的迭代；
- 同作者的 [`ai-game-for-memory`](https://github.com/kuugakw/ai-game-for-memory) 游戏线提供了 0.2.0 的另外两条反哺：“宿主声明的 scope 不是权限边界”、fail-closed 可见性与持久格式的版本门槛；更多待吸收机制见 [`docs/OS_DIRECTION.md`](docs/OS_DIRECTION.md)；
- 依赖：`serde` / `serde_json`、`chrono`、`clap`、`thiserror`、`sha2`、`crc32fast`、`unicode-normalization`、`fs4`、`getrandom`；
- MIT，见 [LICENSE](LICENSE)。
