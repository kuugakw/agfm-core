mod common;

use std::fs;

use ai_game_for_memory::{
    BehaviorStatus, DecisionGate, DecisionRequest, MemoryError, ReviewOutcome, RiskLevel,
};

use common::{open_hub, open_hub_with, temp_workspace};

#[test]
fn low_risk_is_auto_approved_and_recorded() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let review = hub
        .review_decision(DecisionRequest::new("整理背包", RiskLevel::Low))
        .unwrap();
    assert_eq!(review.outcome, ReviewOutcome::Approved);
    assert!(review.approved);
    assert!(!review.reviewed);
    assert_eq!(review.audit.gate, DecisionGate::Auto);
    assert!(review.audit.advisory_only);
    assert!(review.decision_id.starts_with("decision_"));
    assert!(review.reason.contains("无需审查"));

    // 每次审查都落盘为一条记录
    let files = fs::read_dir(dir.path().join("workflow/reviews"))
        .unwrap()
        .count();
    assert_eq!(files, 1);
    let saved: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(
            dir.path()
                .join("workflow/reviews")
                .join(format!("{}.json", review.decision_id)),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(saved["outcome"], "approved");
    assert_eq!(saved["audit"]["gate"], "auto");
}

#[test]
fn high_risk_requires_both_sides_then_a_reversibility_declaration() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);

    let missing_both = hub
        .review_decision(DecisionRequest::new("删除存档", RiskLevel::High))
        .unwrap();
    assert_eq!(missing_both.outcome, ReviewOutcome::NeedsMoreInfo);
    assert_eq!(missing_both.audit.gate, DecisionGate::MissingSides);
    assert!(missing_both.reviewed);
    assert!(!missing_both.approved);

    let missing_one = hub
        .review_decision(DecisionRequest::new("删除存档", RiskLevel::High).thesis("释放空间"))
        .unwrap();
    assert_eq!(missing_one.outcome, ReviewOutcome::NeedsMoreInfo);
    assert_eq!(missing_one.audit.gate, DecisionGate::MissingSides);

    let with_both = hub
        .review_decision(
            DecisionRequest::new("删除存档", RiskLevel::High)
                .thesis("释放空间")
                .antithesis("可能丢失进度"),
        )
        .unwrap();
    assert_eq!(with_both.outcome, ReviewOutcome::NeedsMoreInfo);
    assert_eq!(with_both.audit.gate, DecisionGate::MissingIrreversible);
    assert!(with_both.irreversible.is_none());
}

#[test]
fn irreversible_true_is_rejected_even_for_low_risk_and_verbose_thesis() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let review = hub
        .review_decision(
            DecisionRequest::new("删除所有存档", RiskLevel::Low)
                .thesis("理由".repeat(1000))
                .antithesis("小")
                .irreversible(true),
        )
        .unwrap();
    assert_eq!(review.outcome, ReviewOutcome::Rejected);
    assert!(!review.approved);
    assert!(review.reviewed);
    assert_eq!(review.audit.gate, DecisionGate::Irreversible);
    assert!(review.audit.thesis_length > review.audit.antithesis_length);
    // 长度统计只做审计，不影响结论
    assert!(review.audit.advisory_only);
}

#[test]
fn reason_length_no_longer_changes_the_outcome() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);

    // 同样缺失可逆性声明：一篇长正面理由和一篇短正面理由都得到 needs_more_info
    let verbose = hub
        .review_decision(
            DecisionRequest::new("覆盖旧存档", RiskLevel::High)
                .thesis("支持".repeat(500))
                .antithesis("风险"),
        )
        .unwrap();
    let terse = hub
        .review_decision(
            DecisionRequest::new("覆盖旧存档", RiskLevel::High)
                .thesis("支持")
                .antithesis("风险"),
        )
        .unwrap();
    assert_eq!(verbose.outcome, terse.outcome);
    assert_eq!(verbose.outcome, ReviewOutcome::NeedsMoreInfo);
    assert!(verbose.audit.thesis_weight > terse.audit.thesis_weight);

    // 同样声明可逆并给出恢复路径：无论理由长短都批准
    let verbose_ok = hub
        .review_decision(
            DecisionRequest::new("覆盖旧存档", RiskLevel::High)
                .thesis("支持".repeat(500))
                .antithesis("风险")
                .irreversible(false)
                .recoverable_via("先创建快照，可一键恢复"),
        )
        .unwrap();
    let terse_ok = hub
        .review_decision(
            DecisionRequest::new("覆盖旧存档", RiskLevel::High)
                .thesis("支持")
                .antithesis("风险")
                .irreversible(false)
                .recoverable_via("先创建快照，可一键恢复"),
        )
        .unwrap();
    assert_eq!(verbose_ok.outcome, ReviewOutcome::Approved);
    assert_eq!(terse_ok.outcome, ReviewOutcome::Approved);
    assert_eq!(verbose_ok.audit.gate, DecisionGate::Recoverable);
}

#[test]
fn reversible_requires_a_recovery_path_and_is_approved_with_one() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let no_recovery = hub
        .review_decision(
            DecisionRequest::new("重装依赖", RiskLevel::High)
                .thesis("修复损坏的库")
                .antithesis("可能中断服务")
                .irreversible(false),
        )
        .unwrap();
    assert_eq!(no_recovery.outcome, ReviewOutcome::NeedsMoreInfo);
    assert_eq!(no_recovery.audit.gate, DecisionGate::MissingRecovery);

    let with_recovery = hub
        .review_decision(
            DecisionRequest::new("重装依赖", RiskLevel::High)
                .thesis("修复损坏的库")
                .antithesis("可能中断服务")
                .irreversible(false)
                .recoverable_via("回滚到上一个 lockfile 快照"),
        )
        .unwrap();
    assert_eq!(with_recovery.outcome, ReviewOutcome::Approved);
    assert!(with_recovery.approved);
    assert!(with_recovery.reviewed);
    assert_eq!(with_recovery.audit.gate, DecisionGate::Recoverable);
    assert!(with_recovery.reason.contains("回滚到上一个 lockfile 快照"));
}

#[test]
fn medium_risk_only_reviewed_when_configured() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    assert!(!hub.should_review(RiskLevel::Low));
    assert!(!hub.should_review(RiskLevel::Medium));
    assert!(hub.should_review(RiskLevel::High));
    let auto = hub
        .review_decision(DecisionRequest::new("调整数值配置", RiskLevel::Medium))
        .unwrap();
    assert_eq!(auto.outcome, ReviewOutcome::Approved);
    assert!(!auto.reviewed);
    assert_eq!(auto.audit.gate, DecisionGate::Auto);

    let dir2 = temp_workspace();
    let mut hub2 = open_hub_with(&dir2, |config| config.with_review_high_risk_only(false));
    assert!(hub2.should_review(RiskLevel::Medium));
    let needs = hub2
        .review_decision(DecisionRequest::new("调整数值配置", RiskLevel::Medium))
        .unwrap();
    assert_eq!(needs.outcome, ReviewOutcome::NeedsMoreInfo);
    assert_eq!(needs.audit.gate, DecisionGate::MissingSides);
}

#[test]
fn empty_decision_text_is_rejected() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let err = hub
        .review_decision(DecisionRequest::new("   ", RiskLevel::Low))
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));
}

#[test]
fn behavior_tristate_lifecycle_and_audit_log() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let registered = hub
        .register_behavior(
            "handle_timeout",
            "重试 3 次 → 记录错误 → 通知用户",
            "处理超时的标准行为模式",
            BehaviorStatus::InProgress,
        )
        .unwrap();
    assert_eq!(registered.status, BehaviorStatus::InProgress);
    assert_eq!(hub.list_behaviors(None).len(), 1);
    assert_eq!(hub.list_behaviors(Some(BehaviorStatus::Done)).len(), 0);

    assert!(hub.complete_behavior("handle_timeout").unwrap());
    assert_eq!(
        hub.get_behavior("handle_timeout").unwrap().status,
        BehaviorStatus::Done
    );
    assert!(hub.activate_behavior("handle_timeout").unwrap());
    assert!(hub.retire_behavior("handle_timeout").unwrap());
    let behavior = hub.get_behavior("handle_timeout").unwrap();
    assert_eq!(behavior.status, BehaviorStatus::Retired);
    assert_eq!(behavior.pattern, "重试 3 次 → 记录错误 → 通知用户");
    assert_eq!(hub.list_behaviors(Some(BehaviorStatus::Retired)).len(), 1);
    assert_eq!(
        hub.list_behaviors(Some(BehaviorStatus::InProgress)).len(),
        0
    );

    let log = fs::read_to_string(dir.path().join("workflow/transitions.log")).unwrap();
    let lines: Vec<serde_json::Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["from"], "in_progress");
    assert_eq!(lines[0]["to"], "done");
    assert_eq!(lines[1]["to"], "in_progress");
    assert_eq!(lines[2]["to"], "retired");

    // 重新注册同一 ID：更新 pattern / description，状态变化也会记审计
    let created_at = behavior.created_at.clone();
    let updated = hub
        .register_behavior(
            "handle_timeout",
            "重试 5 次 → 报错",
            "新说明",
            BehaviorStatus::Done,
        )
        .unwrap();
    assert_eq!(updated.pattern, "重试 5 次 → 报错");
    assert_eq!(updated.description, "新说明");
    assert_eq!(updated.status, BehaviorStatus::Done);
    assert_eq!(updated.created_at, created_at);
    let log = fs::read_to_string(dir.path().join("workflow/transitions.log")).unwrap();
    assert_eq!(log.lines().count(), 4);

    // 未知 ID 与非法 ID
    assert!(!hub.complete_behavior("nope").unwrap());
    assert!(hub.get_behavior("nope").is_none());
    let err = hub
        .register_behavior("", "p", "d", BehaviorStatus::Done)
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));
}

#[test]
fn behaviors_persist_across_reopen() {
    let dir = temp_workspace();
    {
        let mut hub = open_hub(&dir);
        hub.register_behavior(
            "greet_player",
            "挥手 → 询问来意",
            "NPC 初见",
            BehaviorStatus::InProgress,
        )
        .unwrap();
        hub.retire_behavior("greet_player").unwrap();
    }
    let mut hub = open_hub(&dir);
    let behavior = hub.get_behavior("greet_player").unwrap();
    assert_eq!(behavior.status, BehaviorStatus::Retired);
    assert_eq!(behavior.description, "NPC 初见");
    // 重新激活，日志追加在旧日志之后
    assert!(hub.activate_behavior("greet_player").unwrap());
    let log = fs::read_to_string(dir.path().join("workflow/transitions.log")).unwrap();
    assert_eq!(log.lines().count(), 2);
}
