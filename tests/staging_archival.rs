mod common;

use std::fs;
use std::time::{Duration, SystemTime};

use ai_game_for_memory::{
    ArchiveCategory, CoarseType, MemoryError, RiskLevel, StageOptions, VerifyStatus,
};
use serde_json::json;

use common::{open_hub, temp_workspace};

#[test]
fn stage_then_archive_routes_to_all_categories_and_is_idempotent() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);

    let action = hub
        .stage_action("点击设置菜单", StageOptions::default().source("gui"))
        .unwrap();
    let error = hub
        .stage_error("保存超时", StageOptions::default().source("gui_api"))
        .unwrap();
    hub.stage_decision("关闭设置", StageOptions::default())
        .unwrap();
    hub.stage_screenshot("设置页三个选项卡", StageOptions::default())
        .unwrap();
    hub.stage_reasoning("超时后应重试 3 次", StageOptions::default())
        .unwrap();
    hub.stage_state("当前阶段：配置管理", StageOptions::default())
        .unwrap();
    hub.stage(CoarseType::Unknown, "未分类内容", StageOptions::default())
        .unwrap();

    // 错误类型的默认值；其余类型为 pending/low
    assert_eq!(error.verify_status, VerifyStatus::Fail);
    assert_eq!(error.risk_level, RiskLevel::Medium);
    assert_eq!(action.verify_status, VerifyStatus::Pending);
    assert_eq!(action.risk_level, RiskLevel::Low);

    // 每条流水同时进入上下文窗口（与原型一致）
    assert_eq!(hub.context_info().entry_count, 7);

    let records = hub.read_all_staging().unwrap();
    assert_eq!(records.len(), 7);
    let mut ids: Vec<_> = records
        .iter()
        .map(|record| record.dedup_id.clone())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 7, "dedup_id 必须互不相同");

    let stats = hub.process_archival(None).unwrap();
    assert_eq!(stats.archived, 7);
    assert_eq!(stats.skipped, 0);
    assert_eq!(stats.failed, 0);

    let mut categories = hub.list_archival_categories().unwrap();
    categories.sort();
    assert_eq!(
        categories,
        vec![
            "action_logs",
            "behavior_tristate",
            "decisions_reasoning",
            "errors_fixes",
            "ui_facts",
        ]
    );
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::ActionLogs))
            .unwrap(),
        2 // action + unknown 兜底
    );
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::DecisionsReasoning))
            .unwrap(),
        2 // decision + reasoning
    );
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::ErrorsFixes))
            .unwrap(),
        1
    );
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::UiFacts))
            .unwrap(),
        1
    );
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::BehaviorTristate))
            .unwrap(),
        1
    );
    assert_eq!(hub.get_archived_count(None).unwrap(), 7);

    // 再整理一次：全部跳过，没有新增
    let stats = hub.process_archival(None).unwrap();
    assert_eq!(stats.archived, 0);
    assert_eq!(stats.skipped, 7);
    assert_eq!(stats.failed, 0);
    assert_eq!(hub.get_archived_count(None).unwrap(), 7);

    // 归档文件首行是 START_MARKER 审计标记
    let errors_file = fs::read_to_string(dir.path().join("archival/errors_fixes.jsonl")).unwrap();
    let first: serde_json::Value =
        serde_json::from_str(errors_file.lines().next().unwrap()).unwrap();
    assert_eq!(first["type"], "START_MARKER");
    assert!(first["source_files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v.as_str().unwrap().starts_with("staging/staging_")));
    let second: serde_json::Value =
        serde_json::from_str(errors_file.lines().nth(1).unwrap()).unwrap();
    assert_eq!(second["type"], "ARCHIVE_ENTRY");
    assert_eq!(second["coarse_type"], "error");
    assert_eq!(second["risk_level"], "medium");
    assert!(second["archived_at"].is_string());
}

#[test]
fn forced_category_and_manual_archive_are_idempotent() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let record = hub
        .stage_action("进入房间", StageOptions::default())
        .unwrap();

    let stats = hub.process_archival(Some(ArchiveCategory::UiMaps)).unwrap();
    assert_eq!(stats.archived, 1);
    assert!(hub
        .list_archival_categories()
        .unwrap()
        .contains(&"ui_maps".to_string()));
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::UiMaps))
            .unwrap(),
        1
    );
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::ActionLogs))
            .unwrap(),
        0
    );

    // 手动归档到另一个分类可以成功；再来一次则是重复
    assert!(hub
        .archive_to_category(ArchiveCategory::ActionLogs, &record)
        .unwrap());
    assert!(!hub
        .archive_to_category(ArchiveCategory::ActionLogs, &record)
        .unwrap());
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::ActionLogs))
            .unwrap(),
        1
    );

    // 该记录的自动路由目标正是 action_logs，已经手动归档过 → 自动整理应跳过它
    let stats = hub.process_archival(None).unwrap();
    assert_eq!(stats.archived, 0);
    assert_eq!(stats.skipped, 1);
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::ActionLogs))
            .unwrap(),
        1
    );
}

#[test]
fn archival_survives_corrupt_lines_and_reopen_does_not_duplicate() {
    let dir = temp_workspace();
    {
        let mut hub = open_hub(&dir);
        hub.stage_action("第一次", StageOptions::default()).unwrap();
        let stats = hub.process_archival(None).unwrap();
        assert_eq!(stats.archived, 1);

        // 往归档文件里塞一行坏数据
        let path = dir.path().join("archival/action_logs.jsonl");
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str("{broken json\n");
        fs::write(&path, text).unwrap();
        assert_eq!(hub.get_archived_count(None).unwrap(), 1);
    }

    // 重开后已归档记录仍然被识别，不会重复写入
    let mut hub = open_hub(&dir);
    hub.stage_action("第二次", StageOptions::default()).unwrap();
    let stats = hub.process_archival(None).unwrap();
    assert_eq!(stats.archived, 1);
    assert_eq!(stats.skipped, 1);
    assert_eq!(hub.get_archived_count(None).unwrap(), 2);

    let report = hub.doctor().unwrap();
    assert!(!report.healthy);
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "archival" && issue.line == Some(3)));
}

#[test]
fn reopening_recovers_staging_index_and_dedup_ids() {
    let dir = temp_workspace();
    let first = {
        let mut hub = open_hub(&dir);
        hub.stage_action("第一条", StageOptions::default()).unwrap()
    };
    let second = {
        let mut hub = open_hub(&dir);
        let record = hub.stage_action("第二条", StageOptions::default()).unwrap();
        assert_eq!(hub.read_all_staging().unwrap().len(), 2);
        record
    };
    assert_ne!(first.dedup_id, second.dedup_id);
    // 除非测试正好跨过整点滚动边界，同一文件的序号应连续递增
    if first.source_file == second.source_file {
        assert_eq!(second.entry_index, first.entry_index + 1);
    }
}

#[test]
fn metadata_is_persisted_and_empty_content_is_rejected() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let record = hub
        .stage_error(
            "保存超时",
            StageOptions::default()
                .source("gui_api")
                .risk_level(RiskLevel::High)
                .verify_status(VerifyStatus::Pending)
                .metadata(json!({"code": 504})),
        )
        .unwrap();
    assert_eq!(record.risk_level, RiskLevel::High);
    assert_eq!(record.verify_status, VerifyStatus::Pending);
    assert_eq!(record.metadata, Some(json!({"code": 504})));
    let records = hub.read_all_staging().unwrap();
    assert_eq!(records[0].metadata, Some(json!({"code": 504})));

    let err = hub.stage_action("", StageOptions::default()).unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));
    assert_eq!(hub.read_all_staging().unwrap().len(), 1);
}

#[test]
fn corrupt_staging_line_is_skipped_and_reported() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.stage_action("有效记录", StageOptions::default())
        .unwrap();
    let active = hub.stats().unwrap().active_staging_file.unwrap();
    let mut file = fs::OpenOptions::new().append(true).open(&active).unwrap();
    use std::io::Write as _;
    writeln!(file, "this is not json").unwrap();
    drop(file);

    let scan = hub.scan_staging().unwrap();
    assert_eq!(scan.records.len(), 1);
    assert_eq!(scan.corrupt.len(), 1);
    assert_eq!(scan.corrupt[0].line, 2);
    assert_eq!(hub.read_all_staging().unwrap().len(), 1);

    let report = hub.doctor().unwrap();
    assert!(!report.healthy);
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "staging" && issue.line == Some(2)));
}

#[test]
fn full_cleanup_removes_expired_staging_but_keeps_active_file() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.stage_action("当前记录", StageOptions::default())
        .unwrap();
    let active = hub.stats().unwrap().active_staging_file.unwrap();
    assert!(std::path::Path::new(&active).exists());

    // 伪造一个过期的旧流水文件
    let old_path = dir.path().join("staging/staging_20200101T0000.jsonl");
    fs::write(&old_path, "").unwrap();
    let old_time = SystemTime::now() - Duration::from_secs(30 * 86_400);
    let old_file = fs::File::options().write(true).open(&old_path).unwrap();
    old_file.set_modified(old_time).unwrap();
    drop(old_file);

    let report = hub.full_cleanup().unwrap();
    assert_eq!(report.archival.archived, 1);
    assert_eq!(report.expired_staging_removed, 1);
    assert!(!old_path.exists());
    assert!(
        std::path::Path::new(&active).exists(),
        "当前活动文件不应被清理"
    );
    assert!(report
        .archival_categories
        .contains(&"action_logs".to_string()));
    assert_eq!(report.snapshots, 0);
}
