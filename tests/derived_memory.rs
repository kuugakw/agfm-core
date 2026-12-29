mod common;

use agfm_core::{
    DerivedEvidenceState, EpisodeRequest, EpisodeStatus, Evidence, KnowledgeUpdate,
    LifecycleStatus, RememberRequest,
};
use common::{open_hub, temp_workspace};

#[test]
fn retracted_source_audit_is_read_only_then_quarantine_is_soft_idempotent_and_reversible() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.record_episode(EpisodeRequest::new(10, "alpha build passed yesterday"))
        .unwrap();
    let source_id = hub.list_episodes(None)[0].episode_id.clone();
    let derived = hub
        .remember_from_episode(
            &source_id,
            RememberRequest::new("alpha build passed yesterday", "ops")
                .doc_id("derived")
                .verified(true)
                .confidence(0.9)
                .importance(4),
        )
        .unwrap()
        .doc
        .unwrap();
    hub.remember(
        RememberRequest::new("alpha manual fact without episode evidence", "ops").doc_id("manual"),
    )
    .unwrap();

    let initial = hub.audit_derived_memory();
    assert_eq!(initial.scanned_documents, 2);
    assert_eq!(initial.episode_references_checked, 1);
    assert_eq!(initial.active_references, 1);
    assert!(initial.affected.is_empty());

    hub.retract_episode(&source_id, "the test was rerun", 20)
        .unwrap();
    let before_audit = hub.workspace_usage().unwrap().total_bytes;
    let audit = hub.audit_derived_memory();
    assert_eq!(before_audit, hub.workspace_usage().unwrap().total_bytes);
    assert_eq!(audit.scanned_documents, 2);
    assert_eq!(audit.episode_references_checked, 1);
    assert_eq!(audit.active_references, 0);
    assert_eq!(audit.affected.len(), 1);
    let impact = &audit.affected[0];
    assert_eq!(impact.doc_id, "derived");
    assert_eq!(impact.status, LifecycleStatus::Active);
    assert_eq!(impact.evidence.len(), 1);
    assert_eq!(impact.evidence[0].episode_id, source_id);
    assert_eq!(impact.evidence[0].state, DerivedEvidenceState::Retracted);
    assert_eq!(impact.evidence[0].superseded_by, None);

    // 审计只是报告，不自动隔离；宿主仍能读到原状态。
    let still_active = hub.get_knowledge("derived").unwrap();
    assert_eq!(still_active.status, LifecycleStatus::Active);
    assert_eq!(still_active.revision, derived.revision);
    let hits = hub
        .search("alpha", &agfm_core::SearchOptions::default().top_k(10))
        .unwrap();
    assert!(hits.iter().any(|hit| hit.doc_id == "derived"));

    let report = hub.quarantine_invalid_derived_memory().unwrap();
    assert_eq!(report.quarantined, vec!["derived"]);
    assert_eq!(report.already_archived, 0);
    assert_eq!(report.audit.affected[0].status, LifecycleStatus::Active);
    let doc = hub.get_knowledge("derived").unwrap();
    assert_eq!(doc.status, LifecycleStatus::Archived);
    assert_eq!(doc.revision, derived.revision + 1);
    assert_eq!(doc.text, derived.text);
    assert_eq!(doc.evidence, derived.evidence);
    assert_eq!(doc.verified, derived.verified);
    assert_eq!(doc.confidence, derived.confidence);
    assert_eq!(doc.provenance, derived.provenance);
    assert_eq!(doc.importance, derived.importance);
    let change = doc.changes.last().unwrap();
    assert_eq!(change.reason, "derived_evidence_invalidated");
    assert_eq!(change.previous_text, None);

    let visible: Vec<String> = hub
        .search("alpha", &Default::default())
        .unwrap()
        .into_iter()
        .map(|hit| hit.doc_id)
        .collect();
    assert_eq!(visible, vec!["manual"]);
    let archived: Vec<String> = hub
        .search(
            "alpha",
            &agfm_core::SearchOptions::default().include_archived(true),
        )
        .unwrap()
        .into_iter()
        .map(|hit| hit.doc_id)
        .collect();
    assert!(archived.contains(&"derived".to_string()));
    let pack = hub
        .recall_evidence(
            "alpha",
            &agfm_core::EvidenceOptions::new(1000)
                .include_passages(false)
                .include_episodes(false)
                .include_graph(false),
        )
        .unwrap();
    assert!(pack
        .items
        .iter()
        .all(|item| item.citation.document_id.as_deref() != Some("derived")));

    // 隔离是软归档，可以显式恢复；恢复不会修补失效证据，所以审计仍会命中。
    let restored = hub
        .update_knowledge_metadata("derived", KnowledgeUpdate::new().activate())
        .unwrap();
    assert_eq!(restored.status, LifecycleStatus::Active);
    assert_eq!(restored.text, derived.text);
    assert_eq!(restored.evidence, derived.evidence);
    assert_eq!(
        hub.audit_derived_memory().affected[0].status,
        LifecycleStatus::Active
    );

    // 再次隔离，然后幂等重试。
    assert_eq!(
        hub.quarantine_invalid_derived_memory().unwrap().quarantined,
        vec!["derived"]
    );
    let after_first = hub.get_knowledge("derived").unwrap().revision;
    let second = hub.quarantine_invalid_derived_memory().unwrap();
    assert!(second.quarantined.is_empty());
    assert_eq!(second.already_archived, 1);
    assert_eq!(second.audit.affected[0].status, LifecycleStatus::Archived);
    let after_second = hub.get_knowledge("derived").unwrap().revision;
    assert_eq!(after_first, after_second);
}

#[test]
fn corrected_source_reports_superseded_replacement_and_only_quarantines_affected_docs() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.record_episode(
        EpisodeRequest::new(10, "beta deployment window is friday")
            .episode_id("old-window")
            .importance(5),
    )
    .unwrap();
    hub.remember_from_episode(
        "old-window",
        RememberRequest::new("beta deployment window is friday", "ops").doc_id("old-derived"),
    )
    .unwrap();
    let correction = hub
        .correct_episode(
            "old-window",
            EpisodeRequest::new(20, "beta deployment window is saturday").episode_id("new-window"),
            "calendar corrected",
            30,
        )
        .unwrap();
    assert_eq!(correction.superseded_by.as_deref(), Some("new-window"));

    let audit = hub.audit_derived_memory();
    assert_eq!(audit.scanned_documents, 1);
    assert_eq!(audit.episode_references_checked, 1);
    assert_eq!(audit.active_references, 0);
    let issue = &audit.affected[0].evidence[0];
    assert_eq!(issue.episode_id, "old-window");
    assert_eq!(issue.state, DerivedEvidenceState::Superseded);
    assert_eq!(issue.superseded_by.as_deref(), Some("new-window"));
    assert_eq!(
        hub.get_knowledge("old-derived").unwrap().status,
        LifecycleStatus::Active
    );

    // 新事件是 Active，可独立巩固；新知识不会因为旧事件曾出错而被连带隔离。
    hub.remember_from_episode(
        "new-window",
        RememberRequest::new("beta deployment window is saturday", "ops")
            .doc_id("new-derived")
            .confirm(true),
    )
    .unwrap();
    let report = hub.quarantine_invalid_derived_memory().unwrap();
    assert_eq!(report.quarantined, vec!["old-derived"]);
    assert_eq!(report.already_archived, 0);
    assert_eq!(
        hub.get_knowledge("old-derived").unwrap().status,
        LifecycleStatus::Archived
    );
    assert_eq!(
        hub.get_knowledge("new-derived").unwrap().status,
        LifecycleStatus::Active
    );
    let fresh = hub.audit_derived_memory();
    assert_eq!(fresh.scanned_documents, 2);
    assert_eq!(fresh.episode_references_checked, 2);
    assert_eq!(fresh.active_references, 1);
    assert_eq!(fresh.affected.len(), 1);
    assert_eq!(fresh.affected[0].doc_id, "old-derived");
    assert_eq!(fresh.affected[0].status, LifecycleStatus::Archived);
    assert!(!fresh
        .affected
        .iter()
        .any(|impact| impact.doc_id == "new-derived"));
    // 被更正的旧事件保持审计性非 Active；新事件正常 Active。
    assert_eq!(
        hub.get_episode("old-window").unwrap().status,
        EpisodeStatus::Superseded
    );
    assert_eq!(
        hub.get_episode("new-window").unwrap().status,
        EpisodeStatus::Active
    );
}

#[test]
fn audit_detects_missing_and_mixed_evidence_but_ignores_non_episode_evidence() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.record_episode(EpisodeRequest::new(5, "valid source").episode_id("valid"))
        .unwrap();
    hub.remember(
        RememberRequest::new("derived with mixed evidence", "ops")
            .doc_id("mixed")
            .evidence(Evidence::new("episode", "valid"))
            .evidence(Evidence::new("episode", " ghost "))
            .evidence(Evidence::new("episode", "ghost"))
            .evidence(Evidence::new(
                "web",
                "https://missing.example/not-an-episode",
            )),
    )
    .unwrap();
    hub.remember(RememberRequest::new("ordinary fact", "ops").doc_id("plain"))
        .unwrap();
    let audit = hub.audit_derived_memory();
    assert_eq!(audit.scanned_documents, 2);
    assert_eq!(audit.episode_references_checked, 3);
    assert_eq!(audit.active_references, 1);
    assert_eq!(audit.affected.len(), 1);
    let impact = &audit.affected[0];
    assert_eq!(impact.doc_id, "mixed");
    assert_eq!(impact.status, LifecycleStatus::Active);
    assert_eq!(impact.evidence.len(), 1);
    assert_eq!(impact.evidence[0].episode_id, "ghost");
    assert_eq!(impact.evidence[0].state, DerivedEvidenceState::Missing);
    assert_eq!(impact.evidence[0].superseded_by, None);
    assert_eq!(audit.episode_references_checked, 3);

    let report = hub.quarantine_invalid_derived_memory().unwrap();
    assert_eq!(report.quarantined, vec!["mixed"]);
    assert_eq!(
        hub.get_knowledge("plain").unwrap().status,
        LifecycleStatus::Active
    );
    // 隔离保留全部证据链，包含那条有效的 Episode 引用与非 Episode 引用。
    let archived = hub.get_knowledge("mixed").unwrap();
    assert_eq!(archived.status, LifecycleStatus::Archived);
    assert_eq!(archived.evidence.len(), 4);
}
