mod common;

use std::fs;

use agfm_core::{Evidence, MemoryHub, RememberRequest};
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

    let report = hub.erase_knowledge(target).unwrap();
    assert_eq!(report.doc_id, target);
    assert!(report.doc_removed);
    assert_eq!(report.evidence_references_scrubbed, 1);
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
