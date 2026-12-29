mod common;

use agfm_core::{
    ConsolidationPolicy, EpisodeRequest, KnowledgeUpdate, LifecyclePolicy, MaintenancePolicy,
    RememberRequest,
};
use common::{open_hub, temp_workspace};

#[test]
fn explicit_maintenance_consolidates_forgets_and_quarantines_with_reports() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    // High-importance active episode eligible for explicit deterministic consolidation.
    hub.record_episode(
        EpisodeRequest::new(1, "maintenance durable lesson")
            .episode_id("lesson")
            .importance(5),
    )
    .unwrap();
    // Expired low-value knowledge eligible for soft forgetting under the supplied logical clock.
    hub.remember(
        RememberRequest::new("maintenance expired note", "notes")
            .doc_id("expired")
            .last_reinforced_at(0)
            .ttl(10)
            .importance(1),
    )
    .unwrap();
    // Derived knowledge whose source is withdrawn, eligible for quarantine.
    hub.record_episode(
        EpisodeRequest::new(1, "maintenance retracted source")
            .episode_id("withdrawn")
            .importance(5),
    )
    .unwrap();
    hub.remember_from_episode(
        "withdrawn",
        RememberRequest::new("maintenance retracted source", "ops").doc_id("stale-derived"),
    )
    .unwrap();
    hub.retract_episode("withdrawn", "bad source", 2).unwrap();

    let policy = MaintenancePolicy::new(100)
        .quarantine_invalid_derived(true)
        .consolidation(
            ConsolidationPolicy::new("lessons")
                .min_importance(4)
                .max_items(10),
        )
        .lifecycle(LifecyclePolicy::new(10));
    let report = hub.run_maintenance(&policy).unwrap();
    assert_eq!(report.now, 100);
    assert_eq!(
        report.derived.as_ref().unwrap().quarantined,
        vec!["stale-derived"]
    );
    let consolidation = report.consolidation.as_ref().unwrap();
    assert_eq!(consolidation.scanned_episodes, 2);
    assert_eq!(consolidation.skipped_withdrawn, 1);
    assert_eq!(consolidation.created, 1);
    assert_eq!(
        hub.get_knowledge("stale-derived").unwrap().status,
        agfm_core::LifecycleStatus::Archived
    );
    let lifecycle = report.lifecycle.as_ref().unwrap();
    assert!(lifecycle.applied);
    assert!(lifecycle
        .archived
        .iter()
        .any(|item| item.doc_id == "expired"));
    assert_eq!(
        hub.get_knowledge("expired").unwrap().status,
        agfm_core::LifecycleStatus::Archived
    );
    let lesson = hub
        .list_knowledge(Some("lessons"))
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(lesson.text, "maintenance durable lesson");
    assert_eq!(lesson.status, agfm_core::LifecycleStatus::Active);
    assert!(lesson
        .evidence
        .iter()
        .any(|e| e.kind == "episode" && e.reference == "lesson"));

    // Repeat is stable: no duplicate consolidated knowledge, no extra quarantine/revision.
    let revision = hub.get_knowledge("stale-derived").unwrap().revision;
    let again = hub.run_maintenance(&policy).unwrap();
    assert_eq!(again.consolidation.as_ref().unwrap().created, 0);
    assert!(again.derived.as_ref().unwrap().quarantined.is_empty());
    assert_eq!(
        hub.get_knowledge("stale-derived").unwrap().revision,
        revision
    );
    assert_eq!(hub.list_knowledge(Some("lessons")).len(), 1);
}

#[test]
fn maintenance_policy_can_disable_steps_and_reject_invalid_lifecycle() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(RememberRequest::new("maintenance kept note", "ops").doc_id("kept"))
        .unwrap();
    let report = hub.run_maintenance(&MaintenancePolicy::new(10)).unwrap();
    assert!(report.derived.is_none());
    assert!(report.consolidation.is_none());
    assert!(report.lifecycle.is_none());
    assert_eq!(
        hub.get_knowledge("kept").unwrap().status,
        agfm_core::LifecycleStatus::Active
    );
    // Validation happens before any enabled step mutates.
    let invalid = MaintenancePolicy::new(10)
        .quarantine_invalid_derived(true)
        .lifecycle(LifecyclePolicy::new(0));
    assert!(hub.run_maintenance(&invalid).is_err());
    assert_eq!(
        hub.get_knowledge("kept").unwrap().status,
        agfm_core::LifecycleStatus::Active
    );
}

#[test]
fn manual_knowledge_update_keeps_claim_metadata_until_explicit_overwrite() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let doc = hub
        .remember(
            RememberRequest::new("maintenance claim value old", "ops")
                .doc_id("claim")
                .claim_key("maint.claim")
                .valid_from(1)
                .valid_until(50),
        )
        .unwrap()
        .doc
        .unwrap();
    let updated = hub
        .update_knowledge_metadata("claim", KnowledgeUpdate::new().importance(5))
        .unwrap();
    assert_eq!(updated.claim_key, doc.claim_key);
    assert_eq!(updated.valid_from, doc.valid_from);
    assert_eq!(updated.valid_until, doc.valid_until);
}
