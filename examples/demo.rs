//! 端到端示例：在一个临时 workspace 里走完七层记忆的主要 API。
//!
//! 运行：`cargo run --example demo`

use ai_game_for_memory::{
    BehaviorStatus, DecisionRequest, MemoryHub, Provenance, RememberRequest, RiskLevel,
    SearchOptions, StageOptions,
};
use serde_json::json;

fn main() -> Result<(), ai_game_for_memory::MemoryError> {
    let dir = tempfile::tempdir()?;
    let mut hub = MemoryHub::open(dir.path())?;
    println!("=== AI Game for Memory · Rust 示例 ===");
    println!("临时工作区: {}\n", dir.path().display());

    // ① 临时流水
    hub.stage_action("进入酒馆", StageOptions::default().source("game_loop"))?;
    hub.stage_error("存档写入超时", StageOptions::default().source("save_api"))?;
    hub.stage_screenshot("酒馆里有老板、柜台和一张悬赏告示", StageOptions::default())?;
    let records = hub.read_all_staging()?;
    println!("[1] 临时流水: {} 条", records.len());
    for record in &records {
        println!(
            "    {} [{}] {} (risk={}, verify={})",
            record.timestamp,
            record.coarse_type,
            record.content,
            record.risk_level,
            record.verify_status
        );
    }

    // ② 归档
    let stats = hub.process_archival(None)?;
    println!(
        "\n[2] 归档: archived={} skipped={} failed={}；分类: {:?}",
        stats.archived,
        stats.skipped,
        stats.failed,
        hub.list_archival_categories()?
    );

    // ③ 知识：默认模型自述未确认；确认后升级；冲突需要 confirm
    let first = hub.remember(
        RememberRequest::new("酒馆老板叫老约翰", "world_facts")
            .source("dialogue")
            .tag("tavern")
            .evidence(ai_game_for_memory::Evidence::new("dialogue", "turn-1")),
    )?;
    let doc = first.doc.as_ref().expect("created 带 doc");
    println!(
        "\n[3] 写入知识 {}：{}（provenance={}, verified={}）",
        doc.doc_id, doc.text, doc.provenance, doc.verified
    );

    let blocked = hub.remember(RememberRequest::new("酒馆老板叫小约翰", "world_facts"))?;
    println!(
        "    改口未确认 → status={:?}, similarity={:.2}，已有正文仍为：{}",
        blocked.status,
        blocked.similarity.unwrap_or(0.0),
        blocked.doc.as_ref().unwrap().text
    );
    let updated =
        hub.remember(RememberRequest::new("酒馆老板叫小约翰", "world_facts").confirm(true))?;
    let doc = updated.doc.as_ref().expect("updated 带 doc");
    println!(
        "    确认覆盖 → status={:?}, revision={}, 旧正文记录在 changes[0]",
        updated.status, doc.revision
    );
    let confirmed = hub.confirm_knowledge(&doc.doc_id)?;
    println!(
        "    用户确认 → verified={}, provenance={}, source={}",
        confirmed.verified, confirmed.provenance, confirmed.source
    );

    // 宿主明确知道的设定事实可以直接标记为已确认
    hub.remember(
        RememberRequest::new("商人的商店在广场东侧", "world_facts")
            .verified(true)
            .provenance(Provenance::User)
            .source("design_doc"),
    )?;
    hub.remember(RememberRequest::new(
        "存档写入超时时先重试 3 次，仍失败则提示玩家稍后再试",
        "errors_fixes",
    ))?;

    // ④ 本地检索
    println!("\n[4] 检索 “酒馆老板”（hybrid）:");
    for (index, hit) in hub
        .search("酒馆老板", &SearchOptions::default().top_k(3))?
        .iter()
        .enumerate()
    {
        println!(
            "    {}. score={:.4} {} [{}] verified={} :: {}",
            index + 1,
            hit.score,
            hit.doc_id,
            hit.category,
            hit.verified,
            hit.snippet
        );
    }
    println!("    检索 “存档超时” (category=errors_fixes):");
    let error_hits = hub.rag_search(
        "存档超时",
        Some(3),
        Some("errors_fixes"),
        ai_game_for_memory::SearchMode::Bm25,
    )?;
    for hit in &error_hits {
        println!(
            "    score={:.4} {} :: {}",
            hit.score, hit.doc_id, hit.snippet
        );
    }

    // ⑤ 快照 + 上下文
    hub.add_to_context("玩家接受了酒馆老板的委托：找到地窖钥匙", "dialogue")?;
    let before = hub.context_info();
    let snapshot = hub.create_snapshot(
        "before_boss",
        Some(json!({"hp": 87, "gold": 120, "quest": "find_key"})),
        true,
        Some(json!({"reason": "demo"})),
    )?;
    println!(
        "\n[5] 快照 {}：state_size={}, has_context={}, 上下文={}/{} tokens",
        snapshot.snapshot_id,
        snapshot.state_size,
        snapshot.has_context,
        before.current_tokens,
        before.max_tokens
    );
    hub.clear_context(Some(false))?;
    println!(
        "    清空后上下文 tokens={}；恢复快照后…",
        hub.context_info().current_tokens
    );
    let restored = hub.restore_snapshot(&snapshot.snapshot_id)?;
    println!(
        "    恢复状态={:?}；上下文 tokens={}（与清除前一致：{}）",
        restored,
        hub.context_info().current_tokens,
        hub.context_info().current_tokens == before.current_tokens
    );

    // ⑥ 决策审查
    let approved = hub.review_decision(
        DecisionRequest::new("删除所有存档", RiskLevel::High)
            .thesis("释放磁盘空间")
            .antithesis("可能丢失玩家进度")
            .irreversible(false)
            .recoverable_via("从 before_boss 快照回滚"),
    )?;
    println!(
        "\n[6] 决策审查：outcome={:?}, reviewed={}, approved={}, gate={:?}",
        approved.outcome, approved.reviewed, approved.approved, approved.audit.gate
    );
    println!("    reason: {}", approved.reason);
    let rejected = hub.review_decision(
        DecisionRequest::new("直接删除所有存档", RiskLevel::Low)
            .thesis("想要一个干净的开局")
            .antithesis("不可恢复")
            .irreversible(true),
    )?;
    println!(
        "    标记不可逆的决策（即使风险标 low，且理由写得很长）：outcome={:?}, gate={:?}",
        rejected.outcome, rejected.audit.gate
    );
    let needs =
        hub.review_decision(DecisionRequest::new("改写存档", RiskLevel::High).thesis("想改"))?;
    println!(
        "    缺少反面理由：outcome={:?}, gate={:?}",
        needs.outcome, needs.audit.gate
    );

    // ⑦ 行为三态
    hub.register_behavior(
        "handle_timeout",
        "重试 3 次 → 记录错误 → 通知用户",
        "处理保存超时的标准做法",
        BehaviorStatus::InProgress,
    )?;
    hub.complete_behavior("handle_timeout")?;
    hub.retire_behavior("handle_timeout")?;
    println!(
        "\n[7] 行为模式: {:?}",
        hub.list_behaviors(None)
            .iter()
            .map(|behavior| format!("{}={}", behavior.behavior_id, behavior.status))
            .collect::<Vec<_>>()
    );

    // ⑧ 综合整理与体检
    let report = hub.full_cleanup()?;
    let overview = hub.stats()?;
    let doctor = hub.doctor()?;
    println!("\n[8] full_cleanup: {:?}", report.archival);
    println!(
        "    总览: 流水 {} 条 / 归档 {} 条 / 知识 {} 条 / 快照 {} 个 / 行为 {} 个",
        overview.staging_records,
        overview.archived_by_category.values().sum::<usize>(),
        overview.knowledge_docs,
        overview.snapshots,
        overview.behaviors
    );
    println!(
        "    体检: healthy={} checked_files={} issues={}",
        doctor.healthy,
        doctor.checked_files,
        doctor.issues.len()
    );

    hub.close()?;
    println!("\n=== 演示完成（临时工作区已清理） ===");
    Ok(())
}
