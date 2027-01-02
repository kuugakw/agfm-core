mod common;

use std::fs;
use std::io::Write;

use agfm_core::{
    ArchiveCategory, EpisodeRequest, Evidence, MemoryHub, RememberRequest, StageOptions,
};
use common::temp_workspace;
use serde_json::json;

fn files_under(path: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            files_under(&entry.path(), out);
        } else {
            out.push(entry.path());
        }
    }
}

#[test]
fn erase_knowledge_removes_live_doc_evidence_refs_and_snapshot_checkpoint_copies() {
    let dir = temp_workspace();
    let target = "erased-secret-target-doc";
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("erased secret payload is cobalt", "ops").doc_id(target))
        .unwrap();
    let linked = hub
        .remember(
            RememberRequest::new("independent note citing erased doc", "ops")
                .doc_id("linked")
                .evidence(Evidence::new("knowledge", target)),
        )
        .unwrap()
        .doc
        .unwrap();
    let with_target = hub
        .create_snapshot(
            "contains-target",
            Some(json!({"copied_doc": target, "text": "erased secret payload is cobalt"})),
            false,
            None,
        )
        .unwrap();
    let unrelated = hub
        .create_snapshot("unrelated", Some(json!({"ordinary": 42})), false, None)
        .unwrap();
    let checkpoint = hub
        .create_memory_checkpoint("before-erasure", Some("contains target"))
        .unwrap();
    // 模拟已有访问审计事件：自由文本显式带目标 ID。擦除应整份去掉含目标标识的审计日志。
    let audit_path = dir.path().join("access").join("audit.log");
    let audit_event = json!({"at": "2026-01-01T00:00:00Z", "kind": "denied", "doc_id": target, "detail": "fixture"});
    let mut audit = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&audit_path)
        .unwrap();
    writeln!(audit, "{audit_event}").unwrap();
    drop(audit);
    assert_eq!(hub.access_audit().unwrap().len(), 1);

    let report = hub.erase_knowledge(target).unwrap();
    assert_eq!(report.doc_id, target);
    assert!(report.doc_removed);
    assert_eq!(report.evidence_references_scrubbed, 1);
    assert_eq!(report.access_audit_events_cleared, 1);
    assert_eq!(
        report.snapshots_deleted,
        vec![with_target.snapshot_id.clone()]
    );
    assert!(report.checkpoint_history_cleared);
    assert_eq!(
        report.checkpoints_deleted,
        vec![checkpoint.checkpoint_id.clone()]
    );
    assert!(report.verified_clean);
    assert!(report.residual_files.is_empty());
    assert!(hub.access_audit().unwrap().is_empty());
    assert!(hub.get_knowledge(target).is_none());
    let remaining = hub.get_knowledge("linked").unwrap();
    assert!(remaining.evidence.is_empty());
    assert_eq!(remaining.revision, linked.revision + 1);
    assert_eq!(remaining.text, linked.text);
    let snapshots: Vec<String> = hub
        .list_snapshots()
        .unwrap()
        .into_iter()
        .map(|meta| meta.snapshot_id)
        .collect();
    assert_eq!(snapshots, vec![unrelated.snapshot_id.clone()]);
    assert!(hub.list_memory_checkpoints().is_empty());

    // 重启后从磁盘复核：删除与脱引用都已持久化，未留下可恢复副本。
    drop(hub);
    let reopened = MemoryHub::open(dir.path()).unwrap();
    assert!(reopened.get_knowledge(target).is_none());
    assert!(reopened
        .get_knowledge("linked")
        .unwrap()
        .evidence
        .is_empty());
    assert_eq!(reopened.list_snapshots().unwrap().len(), 1);
    assert!(reopened.list_memory_checkpoints().is_empty());
    drop(reopened);
    let mut files = Vec::new();
    files_under(dir.path(), &mut files);
    for file in files {
        let bytes = fs::read(&file).unwrap();
        assert!(
            !String::from_utf8_lossy(&bytes).contains(target),
            "erased identifier remained in {}",
            file.display()
        );
    }
    // 重试是无害的：不存在也可再次确认副本清理，不报 NotFound。
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    let again = hub.erase_knowledge(target).unwrap();
    assert!(!again.doc_removed);
    assert_eq!(again.evidence_references_scrubbed, 0);
    assert!(again.snapshots_deleted.is_empty());
    assert!(!again.checkpoint_history_cleared);
    assert!(again.verified_clean);
}

#[test]
fn erase_knowledge_purges_staging_and_archival_logs_that_contain_target_id() {
    let dir = temp_workspace();
    let target = "erased-staged-doc";
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("staging erasure target payload", "ops").doc_id(target))
        .unwrap();
    let staged = hub
        .stage_action(
            &format!("operation referenced {target} and secret payload"),
            StageOptions::default().source("erasure-test"),
        )
        .unwrap();
    assert!(hub
        .archive_to_category(ArchiveCategory::ActionLogs, &staged)
        .unwrap());
    assert!(!hub.read_all_staging().unwrap().is_empty());
    assert_eq!(
        hub.get_archived_count(Some(ArchiveCategory::ActionLogs))
            .unwrap(),
        1
    );
    let report = hub.erase_knowledge(target).unwrap();
    assert!(report.doc_removed);
    assert_eq!(report.staging_files_cleared, 1);
    assert_eq!(report.archival_files_cleared, 1);
    assert!(
        report.residual_files.is_empty(),
        "{:?}",
        report.residual_files
    );
    assert!(report.verified_clean);
    assert!(hub.read_all_staging().unwrap().is_empty());
    assert_eq!(hub.get_archived_count(None).unwrap(), 0);
    assert!(!audit_or_staging_contains(dir.path(), target));
}

fn audit_or_staging_contains(dir: &std::path::Path, target: &str) -> bool {
    let mut files = Vec::new();
    files_under(dir, &mut files);
    files
        .iter()
        .filter(|path| path.file_name().is_none_or(|name| name != ".agfm.lock"))
        .any(|path| String::from_utf8_lossy(&fs::read(path).unwrap()).contains(target))
}

#[test]
fn erasure_clears_episode_history_that_copies_target_and_scrubs_orphan_evidence() {
    let dir = temp_workspace();
    let target = "erased-episode-source-doc";
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.record_episode(
        EpisodeRequest::new(1, format!("event mentions {target} and secret payload"))
            .episode_id("copying-episode"),
    )
    .unwrap();
    hub.remember(RememberRequest::new("episode source erasure target", "ops").doc_id(target))
        .unwrap();
    hub.remember(
        RememberRequest::new("other derived note", "ops")
            .doc_id("other-derived")
            .evidence(Evidence::new("episode", "copying-episode")),
    )
    .unwrap();
    let report = hub.erase_knowledge(target).unwrap();
    assert!(report.doc_removed);
    assert!(report.episodes_history_cleared);
    assert_eq!(report.episode_evidence_references_scrubbed, 1);
    assert!(
        report.residual_files.is_empty(),
        "{:?}",
        report.residual_files
    );
    assert!(report.verified_clean);
    assert_eq!(hub.episode_count(), 0);
    assert!(hub
        .get_knowledge("other-derived")
        .unwrap()
        .evidence
        .is_empty());
    assert!(!audit_or_staging_contains(dir.path(), target));
}

#[test]
fn unknown_workspace_residual_is_reported_instead_of_claiming_clean() {
    let dir = temp_workspace();
    let target = "erased-residual-probe-doc";
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("residual probe payload", "ops").doc_id(target))
        .unwrap();
    // 未知的自定义导出不在任何已知 Store 内：不能偷偷宣称已清除，必须进入统一残留报告。
    fs::write(
        dir.path().join("custom-export.json"),
        format!("{{\"unknown_export\":\"{target}\"}}"),
    )
    .unwrap();
    let report = hub.erase_knowledge(target).unwrap();
    assert!(report.doc_removed);
    assert!(report
        .residual_files
        .contains(&"custom-export.json".to_string()));
    assert!(!report.verified_clean);
    assert!(fs::read_to_string(dir.path().join("custom-export.json"))
        .unwrap()
        .contains(target));
    // 明确残留后可重复确认；仍不会伪称干净。
    let again = hub.erase_knowledge(target).unwrap();
    assert!(!again.doc_removed);
    assert_eq!(again.residual_files, vec!["custom-export.json".to_string()]);
    assert!(!again.verified_clean);
}

#[test]
fn erasing_absent_or_unbacked_doc_does_not_delete_unrelated_snapshots() {
    let dir = temp_workspace();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("ordinary live note", "ops").doc_id("ordinary"))
        .unwrap();
    let snapshot = hub
        .create_snapshot("unrelated", Some(json!({"foo": "bar"})), false, None)
        .unwrap();
    let report = hub.erase_knowledge("never-existed").unwrap();
    assert!(!report.doc_removed);
    assert!(report.verified_clean);
    assert_eq!(report.snapshots_deleted, Vec::<String>::new());
    assert_eq!(
        hub.list_snapshots().unwrap()[0].snapshot_id,
        snapshot.snapshot_id
    );
    assert_eq!(
        hub.get_knowledge("ordinary").unwrap().text,
        "ordinary live note"
    );
    assert!(matches!(
        hub.erase_knowledge("  "),
        Err(agfm_core::MemoryError::InvalidInput(_))
    ));
}

#[test]
fn erasure_reports_identifier_in_unknown_file_and_directory_names() {
    let dir = temp_workspace();
    let target = "erased-name-only-marker";
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("payload", "facts").doc_id(target))
        .unwrap();
    let named_directory = dir.path().join("exports").join(target);
    fs::create_dir_all(&named_directory).unwrap();
    let nested = named_directory.join("unrelated.txt");
    fs::write(&nested, "no identifier in this content").unwrap();
    let named_file = dir.path().join(format!("custom-{target}.txt"));
    fs::write(&named_file, "also unrelated content").unwrap();

    let report = hub.erase_knowledge(target).unwrap();
    assert!(!report.verified_clean, "{report:?}");
    assert_eq!(
        report.residual_files,
        vec![format!("custom-{target}.txt"), format!("exports/{target}"),]
    );
    assert!(named_file.exists());
    assert!(nested.exists());
}

#[test]
fn erasure_reports_context_entry_count_not_cleared_token_total() {
    let dir = temp_workspace();
    let target = "erased-context-count-marker";
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("payload", "facts").doc_id(target))
        .unwrap();
    hub.stage_action(
        "ordinary context entry with several tokens",
        StageOptions::default(),
    )
    .unwrap();
    hub.stage_action(
        &format!("this context entry mentions {target} and has a longer payload"),
        StageOptions::default(),
    )
    .unwrap();
    let before = hub.context_info();
    assert!(before.entry_count >= 2);
    assert_ne!(before.current_tokens, before.entry_count);

    let report = hub.erase_knowledge(target).unwrap();
    assert_eq!(report.context_entries_cleared, before.entry_count);
    assert_eq!(hub.context_info().entry_count, 0);
    assert_eq!(hub.context_info().current_tokens, 0);
}

#[test]
fn erasure_never_deletes_a_different_snapshot_named_by_a_mismatched_embedded_id() {
    let dir = temp_workspace();
    let target = "erased-snapshot-identity-marker";
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("payload", "facts").doc_id(target))
        .unwrap();
    let unrelated = hub
        .create_snapshot("unrelated", Some(json!({"ordinary": 42})), false, None)
        .unwrap();
    let damaged = hub
        .create_snapshot(
            "contains-target",
            Some(json!({"copied": target})),
            false,
            None,
        )
        .unwrap();
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&damaged.file_path).unwrap()).unwrap();
    value["snapshot_id"] = json!(unrelated.snapshot_id);
    // Keep the damaged copy after the unrelated snapshot so the old loop would
    // scan it second, delete the unrelated file by its embedded ID, and return.
    value["timestamp"] = json!("2999-01-01T00:00:00+00:00");
    fs::write(&damaged.file_path, serde_json::to_vec(&value).unwrap()).unwrap();

    let report = hub.erase_knowledge(target).unwrap();
    assert!(report.snapshots_deleted.is_empty(), "{report:?}");
    assert!(unrelated.file_path.exists());
    assert!(damaged.file_path.exists());
    assert!(
        report
            .residual_files
            .iter()
            .any(|path| damaged.file_path.ends_with(path)),
        "{report:?}"
    );
    assert!(!report.verified_clean);

    let diagnosis = hub.doctor().unwrap();
    assert!(!diagnosis.healthy);
    assert!(diagnosis.issues.iter().any(|issue| {
        issue.layer == "snapshots"
            && issue.message.contains("snapshot_id")
            && issue.message.contains("不一致")
    }));
}
