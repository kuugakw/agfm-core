# 更新记录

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
