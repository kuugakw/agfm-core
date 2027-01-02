//! 失败边界回归：确认权字段、会话过期/门禁与 Episode 更正的配额原子性。

mod common;

use std::fs;
use std::path::Path;
use std::time::Duration;

use agfm_core::{
    AccessRight, ArchiveCategory, BatchWrite, ConceptRequest, EpisodeRequest, EpisodeStatus,
    GrantRequest, KnowledgeUpdate, MemoryError, Provenance, QuotaPolicy, RelationRequest,
    RememberRequest, RememberStatus, SearchMode, SearchOptions, StageOptions,
};
use chrono::{SecondsFormat, Utc};
use serde_json::Value;

use common::{open_hub, temp_workspace};

fn quota_exceeded<T: std::fmt::Debug>(result: Result<T, MemoryError>) -> bool {
    matches!(result, Err(MemoryError::QuotaExceeded(_)))
}

#[track_caller]
fn hidden_namespace_denied<T: std::fmt::Debug>(result: Result<T, MemoryError>) {
    match result {
        Err(MemoryError::PermissionDenied(message)) => {
            assert!(
                !message.contains("beta"),
                "denial leaked namespace: {message}"
            );
        }
        other => panic!("expected a redacted PermissionDenied, got {other:?}"),
    }
}

#[test]
fn write_only_session_cannot_claim_confirmed_fields() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let writer = hub
        .grant_capability(
            GrantRequest::new("writer")
                .right(AccessRight::Write)
                .namespace("alpha"),
        )
        .unwrap();
    let writer_and_confirmer = hub
        .grant_capability(
            GrantRequest::new("writer-and-confirmer")
                .rights([AccessRight::Write, AccessRight::Confirm])
                .namespace("alpha"),
        )
        .unwrap();

    let doc_id;
    {
        let mut session = hub.session(&writer.token).unwrap();
        let written = session
            .remember(RememberRequest::new("normal write", "facts").namespace("alpha"))
            .unwrap();
        assert_eq!(written.status, RememberStatus::Created);
        doc_id = written.doc.unwrap().doc_id;

        // write 可以改普通元数据，但不能借请求字段写入任何确认 / 用户来源声明。
        session
            .update_metadata(&doc_id, KnowledgeUpdate::new().tags(["edited"]))
            .unwrap();
        for request in [
            RememberRequest::new("forged verified", "facts")
                .namespace("alpha")
                .doc_id("forged_verified")
                .verified(true),
            RememberRequest::new("forged provenance", "facts")
                .namespace("alpha")
                .doc_id("forged_provenance")
                .provenance(Provenance::User),
            RememberRequest::new("forged source", "facts")
                .namespace("alpha")
                .doc_id("forged_source")
                .source("user-confirmed"),
        ] {
            assert!(matches!(
                session.remember(request),
                Err(MemoryError::PermissionDenied(_))
            ));
        }
        for update in [
            KnowledgeUpdate::new().verified(true),
            KnowledgeUpdate::new().provenance(Provenance::User),
            KnowledgeUpdate::new().source("user-confirmed"),
        ] {
            assert!(matches!(
                session.update_metadata(&doc_id, update),
                Err(MemoryError::PermissionDenied(_))
            ));
        }
        // 批次预检同样不能绕过；第一项合法也不能留下部分写入。
        let denied = session
            .write_batch(vec![
                BatchWrite::Remember(
                    RememberRequest::new("batch ordinary", "facts")
                        .namespace("alpha")
                        .doc_id("batch_ordinary"),
                ),
                BatchWrite::Remember(
                    RememberRequest::new("batch forged", "facts")
                        .namespace("alpha")
                        .doc_id("batch_forged")
                        .verified(true),
                ),
            ])
            .unwrap_err();
        assert!(matches!(denied, MemoryError::PermissionDenied(_)));
        assert!(session.get("batch_ordinary").unwrap().is_none());
        assert!(session.get("batch_forged").unwrap().is_none());
        let unchanged = session.get(&doc_id).unwrap().unwrap();
        assert!(!unchanged.verified);
        assert_eq!(unchanged.provenance, Provenance::Model);
        assert_eq!(unchanged.tags, ["edited"]);
        assert_eq!(unchanged.revision, 2);
    }
    assert_eq!(hub.list_knowledge(None).len(), 1);
    assert_eq!(hub.get_knowledge(&doc_id).unwrap().revision, 2);
    // 缺 confirm 的拒绝应进入审计，且尝试的权利是 Confirm。
    assert!(hub.access_audit().unwrap().iter().any(|event| {
        event.kind == agfm_core::AccessAuditKind::Denied
            && event.detail.as_deref() == Some("right_not_granted")
            && event.rights == [AccessRight::Confirm]
    }));

    // 同时持有 write + confirm 才可用请求字段显式声明已验证与用户来源。
    {
        let mut session = hub.session(&writer_and_confirmer.token).unwrap();
        let doc = session
            .remember(
                RememberRequest::new("explicitly confirmed", "facts")
                    .namespace("alpha")
                    .verified(true)
                    .provenance(Provenance::User)
                    .source("user-confirmed"),
            )
            .unwrap()
            .doc
            .unwrap();
        assert!(doc.verified);
        assert_eq!(doc.provenance, Provenance::User);
        let updated = session
            .update_metadata(
                &doc_id,
                KnowledgeUpdate::new()
                    .verified(true)
                    .provenance(Provenance::User)
                    .source("user-confirmed"),
            )
            .unwrap();
        assert!(updated.verified);
        assert_eq!(updated.provenance, Provenance::User);
    }
}

#[test]
fn existing_session_is_revalidated_after_expiry() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let doc = hub
        .remember(
            RememberRequest::new("expiry target", "facts")
                .namespace("alpha")
                .doc_id("expiry_target"),
        )
        .unwrap()
        .doc
        .unwrap();
    // 留足建立会话的余量；之后同一个原生 MemorySession 必须自己发现过期。
    let expires_at =
        (Utc::now() + chrono::Duration::seconds(2)).to_rfc3339_opts(SecondsFormat::Secs, true);
    let grant = hub
        .grant_capability(
            GrantRequest::new("expiring-session")
                .rights([AccessRight::Read, AccessRight::Write])
                .namespace("alpha")
                .expires_at(expires_at),
        )
        .unwrap();
    let mut session = hub.session(&grant.token).unwrap();
    assert_eq!(
        session
            .search("expiry target", &SearchOptions::default())
            .unwrap()
            .hits
            .len(),
        1
    );
    std::thread::sleep(Duration::from_millis(2200));

    assert!(matches!(
        session.search("expiry target", &SearchOptions::default()),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.get(&doc.doc_id),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(session.list(None).is_empty());
    assert!(matches!(
        session.try_list(None),
        Err(agfm_core::MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.try_list_episodes(),
        Err(agfm_core::MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.try_list_concepts(),
        Err(agfm_core::MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.try_list_relations(),
        Err(agfm_core::MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.remember(
            RememberRequest::new("after expiry", "facts")
                .namespace("alpha")
                .doc_id("after_expiry")
        ),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.update_metadata(&doc.doc_id, KnowledgeUpdate::new().tags(["late"])),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.write_batch(Vec::new()),
        Err(MemoryError::PermissionDenied(_))
    ));
    drop(session);
    assert!(matches!(
        hub.session(&grant.token),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(hub.get_knowledge("after_expiry").is_none());
    assert_eq!(hub.get_knowledge(&doc.doc_id).unwrap().revision, 1);
    assert!(hub.access_audit().unwrap().iter().any(|event| {
        event.kind == agfm_core::AccessAuditKind::Denied
            && event.detail.as_deref() == Some("expired")
    }));
}

#[test]
fn memory_session_single_writes_respect_admission_while_reads_and_deletes_continue() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let grant = hub
        .grant_capability(
            GrantRequest::new("gated-writer")
                .rights([AccessRight::Read, AccessRight::Write, AccessRight::Confirm])
                .namespace("alpha"),
        )
        .unwrap();
    hub.remember(
        RememberRequest::new("seed doc", "facts")
            .namespace("alpha")
            .doc_id("seed_doc")
            .last_reinforced_at(0),
    )
    .unwrap();
    hub.record_episode(
        EpisodeRequest::new(1, "seed event")
            .namespace("alpha")
            .episode_id("seed_event"),
    )
    .unwrap();
    hub.upsert_concept(ConceptRequest::new("seed_a", "Seed A").namespace("alpha"))
        .unwrap();
    hub.upsert_concept(ConceptRequest::new("seed_b", "Seed B").namespace("alpha"))
        .unwrap();
    let used = hub.workspace_usage().unwrap().total_bytes;
    hub.set_workspace_admission_bytes(Some(used)).unwrap();

    {
        let mut session = hub.session(&grant.token).unwrap();
        assert!(quota_exceeded(
            session.remember(
                RememberRequest::new("blocked doc", "facts")
                    .namespace("alpha")
                    .doc_id("blocked_doc")
            )
        ));
        assert!(quota_exceeded(session.confirm("seed_doc")));
        assert!(quota_exceeded(session.update_metadata(
            "seed_doc",
            KnowledgeUpdate::new().tags(["blocked"])
        )));
        assert!(quota_exceeded(session.reinforce("seed_doc", 10)));
        assert!(quota_exceeded(
            session.record_episode(
                EpisodeRequest::new(2, "blocked event")
                    .namespace("alpha")
                    .episode_id("blocked_event")
            )
        ));
        assert!(quota_exceeded(session.retract_episode(
            "seed_event",
            "test retract",
            3
        )));
        assert!(quota_exceeded(session.correct_episode(
            "seed_event",
            EpisodeRequest::new(4, "replacement event").episode_id("replacement_event"),
            "test correction",
            5
        )));
        assert!(quota_exceeded(session.upsert_concept(
            ConceptRequest::new("blocked_c", "Blocked").namespace("alpha")
        )));
        assert!(quota_exceeded(
            session.relate(RelationRequest::new("seed_a", "seed_b", "uses"))
        ));
        assert!(quota_exceeded(session.write_batch(vec![
            BatchWrite::Remember(RememberRequest::new("blocked batch", "facts").namespace("alpha"))
        ])));
        // 门槛只阻止增长；可读与可诊断能力保留。
        assert_eq!(
            session
                .search("seed doc", &SearchOptions::default())
                .unwrap()
                .hits
                .len(),
            1
        );
    }

    let doc = hub.get_knowledge("seed_doc").unwrap();
    assert!(!doc.verified);
    assert!(doc.tags.is_empty());
    assert_eq!(doc.revision, 1);
    assert_eq!(doc.reinforcement_count, 0);
    assert_eq!(
        hub.get_episode("seed_event").unwrap().status,
        EpisodeStatus::Active
    );
    assert!(hub.get_episode("replacement_event").is_none());
    assert!(hub.get_knowledge("blocked_doc").is_none());
    assert_eq!(hub.concept_count(), 2);
    assert!(hub.list_relations(None).is_empty());
    assert_eq!(hub.episode_count(), 1);
    assert_eq!(hub.list_knowledge(None).len(), 1);

    // 超限删除继续可用，且从下一入口起能降低占用。
    {
        let mut session = hub.session(&grant.token).unwrap();
        assert!(session.remove("seed_doc").unwrap());
        assert!(session.get("seed_doc").unwrap().is_none());
    }
    assert!(hub.get_knowledge("seed_doc").is_none());
    assert!(hub.workspace_usage().unwrap().total_bytes < used);
}

#[test]
fn scoped_errors_do_not_reveal_hidden_namespace_ownership() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.create_namespace("beta").unwrap();
    hub.create_namespace("visible").unwrap();
    hub.remember(
        RememberRequest::new("hidden doc", "facts")
            .namespace("beta")
            .doc_id("hidden_doc")
            .vector(vec![0.1, 0.2]),
    )
    .unwrap();
    hub.remember(
        RememberRequest::new("readable other namespace", "facts")
            .namespace("visible")
            .doc_id("shared_doc"),
    )
    .unwrap();
    hub.record_episode(
        EpisodeRequest::new(1, "hidden cause")
            .namespace("beta")
            .episode_id("hidden_cause"),
    )
    .unwrap();
    hub.record_episode(
        EpisodeRequest::new(2, "hidden event")
            .namespace("beta")
            .episode_id("hidden_event"),
    )
    .unwrap();
    hub.record_episode(
        EpisodeRequest::new(3, "visible event")
            .namespace("alpha")
            .episode_id("visible_event"),
    )
    .unwrap();
    hub.upsert_concept(ConceptRequest::new("hidden_concept", "Hidden").namespace("beta"))
        .unwrap();
    hub.upsert_concept(ConceptRequest::new("hidden_to", "Hidden To").namespace("beta"))
        .unwrap();
    hub.upsert_concept(ConceptRequest::new("visible_from", "Visible From").namespace("alpha"))
        .unwrap();
    hub.upsert_concept(ConceptRequest::new("visible_concept", "Visible").namespace("visible"))
        .unwrap();
    let grant = hub
        .grant_capability(
            GrantRequest::new("scoped-alpha")
                .rights([AccessRight::Read, AccessRight::Write, AccessRight::Confirm])
                .namespaces(["alpha", "visible"]),
        )
        .unwrap();
    let mut session = hub.session(&grant.token).unwrap();

    // 直接按 ID 访问隐藏对象：只给权限错误，不把真实 namespace 拼入正文。
    hidden_namespace_denied(session.get("hidden_doc"));
    hidden_namespace_denied(session.get_episode("hidden_event"));
    hidden_namespace_denied(session.get_concept("hidden_concept"));
    hidden_namespace_denied(session.remove("hidden_doc"));

    // 全局唯一 ID 的占用探测也不能转成会泄露归属的 InvalidInput。
    hidden_namespace_denied(
        session.remember(
            RememberRequest::new("forged collision", "facts")
                .namespace("alpha")
                .doc_id("hidden_doc"),
        ),
    );
    hidden_namespace_denied(
        session.record_episode(
            EpisodeRequest::new(4, "forged collision")
                .namespace("alpha")
                .episode_id("hidden_event"),
        ),
    );
    hidden_namespace_denied(
        session.record_episode(
            EpisodeRequest::new(5, "hidden causality")
                .namespace("alpha")
                .episode_id("new_alpha_event")
                .caused_by("hidden_cause"),
        ),
    );
    // 核心会 trim Episode ID / caused_by；隐藏归属预检必须使用同一个规范化值。
    hidden_namespace_denied(
        session.record_episode(
            EpisodeRequest::new(51, "padded collision")
                .namespace("alpha")
                .episode_id("  hidden_event  "),
        ),
    );
    hidden_namespace_denied(
        session.record_episode(
            EpisodeRequest::new(52, "padded causality")
                .namespace("alpha")
                .episode_id("new_alpha_event_2")
                .caused_by("  hidden_cause  "),
        ),
    );
    hidden_namespace_denied(session.correct_episode(
        "visible_event",
        EpisodeRequest::new(6, "hidden causality").caused_by("hidden_cause"),
        "probe",
        7,
    ));
    hidden_namespace_denied(
        session.correct_episode(
            "visible_event",
            EpisodeRequest::new(61, "padded replacement")
                .episode_id("  hidden_event  ")
                .caused_by("  hidden_cause  "),
            "padded probe",
            8,
        ),
    );
    hidden_namespace_denied(
        session
            .upsert_concept(ConceptRequest::new("hidden_concept", "Overwrite").namespace("alpha")),
    );
    hidden_namespace_denied(session.relate(RelationRequest::new(
        "visible_from",
        "hidden_to",
        "uses",
    )));

    // 全局向量空间限制仍在，但维度不匹配不能借错误文本暴露隐藏文档的 ID 或维度。
    let vector_search = session
        .search(
            "hidden",
            &SearchOptions::default()
                .mode(SearchMode::Vector)
                .query_vector(vec![0.1]),
        )
        .unwrap_err();
    assert!(matches!(&vector_search, MemoryError::InvalidInput(_)));
    let vector_search = vector_search.to_string();
    assert!(!vector_search.contains("hidden_doc"), "{vector_search}");
    assert!(!vector_search.contains("维度 2"), "{vector_search}");
    let vector_write = session
        .remember(
            RememberRequest::new("vector probe", "facts")
                .namespace("alpha")
                .doc_id("vector_probe")
                .vector(vec![0.1]),
        )
        .unwrap_err();
    assert!(matches!(&vector_write, MemoryError::InvalidInput(_)));
    let vector_write = vector_write.to_string();
    assert!(!vector_write.contains("hidden_doc"), "{vector_write}");
    assert!(!vector_write.contains("维度 2"), "{vector_write}");
    let vector_update = session
        .update_metadata("shared_doc", KnowledgeUpdate::new().vector(vec![0.1]))
        .unwrap_err();
    assert!(matches!(&vector_update, MemoryError::InvalidInput(_)));
    let vector_update = vector_update.to_string();
    assert!(!vector_update.contains("hidden_doc"), "{vector_update}");
    assert!(!vector_update.contains("维度 2"), "{vector_update}");

    // 批次预检也必须拒绝，且不能留下第一项合法写入。
    hidden_namespace_denied(session.write_batch(vec![
        BatchWrite::Remember(
            RememberRequest::new("must roll back", "facts")
                .namespace("alpha")
                .doc_id("batch_must_not_exist"),
        ),
        BatchWrite::Remember(
            RememberRequest::new("hidden occupancy", "facts")
                .namespace("alpha")
                .doc_id("hidden_doc"),
        ),
    ]));
    hidden_namespace_denied(session.write_batch(vec![
            BatchWrite::Remember(
                RememberRequest::new("must roll back too", "facts")
                    .namespace("alpha")
                    .doc_id("batch_must_not_exist_2"),
            ),
            BatchWrite::UpsertConcept(
                ConceptRequest::new("hidden_concept", "Overwrite").namespace("alpha"),
            ),
        ]));
    hidden_namespace_denied(session.write_batch(vec![
        BatchWrite::Remember(
            RememberRequest::new("must roll back three", "facts")
                .namespace("alpha")
                .doc_id("batch_must_not_exist_3"),
        ),
        BatchWrite::Relate(RelationRequest::new("visible_from", "hidden_to", "uses")),
    ]));
    hidden_namespace_denied(session.write_batch(vec![
        BatchWrite::Remember(
            RememberRequest::new("must roll back four", "facts")
                .namespace("alpha")
                .doc_id("batch_must_not_exist_4"),
        ),
        BatchWrite::RecordEpisode(
            EpisodeRequest::new(8, "padded hidden collision")
                .namespace("alpha")
                .episode_id("  hidden_event  "),
        ),
    ]));

    // 已授权的另一命名空间仍保持正常可见；隐藏对象和拒绝前的批内写入都未改变。
    assert_eq!(
        session
            .get_concept("visible_concept")
            .unwrap()
            .unwrap()
            .namespace,
        "visible"
    );
    assert!(session.get("batch_must_not_exist").unwrap().is_none());
    assert!(session.get("batch_must_not_exist_2").unwrap().is_none());
    assert!(session.get("batch_must_not_exist_3").unwrap().is_none());
    assert!(session.get("batch_must_not_exist_4").unwrap().is_none());
    assert!(session.get("vector_probe").unwrap().is_none());
    assert!(session.get_episode("new_alpha_event").unwrap().is_none());
    assert!(session.get_episode("new_alpha_event_2").unwrap().is_none());
    assert_eq!(
        session.get("shared_doc").unwrap().unwrap().namespace,
        "visible"
    );
    drop(session);
    assert_eq!(hub.get_knowledge("hidden_doc").unwrap().namespace, "beta");
    assert_eq!(hub.get_concept("hidden_concept").unwrap().name, "Hidden");
    assert_eq!(
        hub.get_episode("visible_event").unwrap().status,
        EpisodeStatus::Active
    );
    assert_eq!(hub.list_relations(None).len(), 0);
}

#[test]
fn clear_context_auto_snapshot_and_archival_growth_respect_admission() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let staged = hub
        .stage_action("archive-growth", StageOptions::default())
        .unwrap();
    hub.add_to_context("keep-context", "test").unwrap();
    let used = hub.workspace_usage().unwrap().total_bytes;
    hub.set_workspace_admission_bytes(Some(used)).unwrap();
    let context_before = hub.context_text();
    let snapshots_before = hub.list_snapshots().unwrap().len();

    assert!(quota_exceeded(hub.process_archival(None)));
    assert!(quota_exceeded(hub.full_cleanup()));
    assert!(quota_exceeded(
        hub.archive_to_category(ArchiveCategory::ActionLogs, &staged)
    ));
    assert!(quota_exceeded(hub.clear_context(None)));
    assert!(quota_exceeded(hub.clear_context(Some(true))));

    assert_eq!(hub.context_text(), context_before);
    assert_eq!(hub.list_snapshots().unwrap().len(), snapshots_before);
    assert!(hub.list_archival_categories().unwrap().is_empty());
    assert_eq!(hub.read_all_staging().unwrap().len(), 1);

    // 明确关闭自动快照时不增长，因此仍可清空上下文。
    assert!(hub.clear_context(Some(false)).unwrap() > 0);
    assert!(hub.context_text().is_empty());
}

#[test]
fn write_batch_admission_is_checked_once_across_its_own_backup() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(RememberRequest::new("seed before batch", "facts").doc_id("seed_before_batch"))
        .unwrap();
    let before = hub.workspace_usage().unwrap().total_bytes;
    // 入口时低于门槛；只要为批事务复制目录备份，占用就会跨线。
    hub.set_workspace_admission_bytes(Some(before + 1)).unwrap();

    let report = hub
        .write_batch(vec![
            BatchWrite::Remember(RememberRequest::new("zebra comet", "facts").doc_id("batch_one")),
            BatchWrite::Remember(
                RememberRequest::new("quartz harbor", "facts").doc_id("batch_two"),
            ),
        ])
        .unwrap();
    assert_eq!(report.outcomes.len(), 2);
    assert!(hub.get_knowledge("batch_one").is_some());
    assert!(hub.get_knowledge("batch_two").is_some());
    assert!(hub.workspace_usage().unwrap().total_bytes > before + 1);

    // 批内的备份副本不触发二次准入；批结束后，下一次独立增长写仍被拒绝。
    assert!(quota_exceeded(hub.remember(
        RememberRequest::new("must wait after batch", "facts").doc_id("after_batch")
    )));
    assert!(hub.get_knowledge("after_batch").is_none());
}

fn episode_file_len(dir: &Path, episode_id: &str) -> u64 {
    for entry in fs::read_dir(dir.join("episodes")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let bytes = fs::read(&path).unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        if value["episode_id"] == episode_id {
            return bytes.len() as u64;
        }
    }
    panic!("episode file not found: {episode_id}");
}

#[test]
fn correct_episode_quota_preflight_leaves_neither_record_changed() {
    let original = EpisodeRequest::new(1, "original event").episode_id("old_event");
    let replacement = EpisodeRequest::new(2, "fixed event").episode_id("new_event");

    // 在无配额的同构 workspace 取得两份最终记录的规范文件大小。
    let probe_dir = temp_workspace();
    {
        let mut probe = open_hub(&probe_dir);
        probe.record_episode(original.clone()).unwrap();
        probe
            .correct_episode("old_event", replacement.clone(), "fix typo", 3)
            .unwrap();
    }
    let replacement_len = episode_file_len(probe_dir.path(), "new_event");
    let updated_old_len = episode_file_len(probe_dir.path(), "old_event");
    assert!(replacement_len <= updated_old_len);
    let final_pair_len = replacement_len + updated_old_len;

    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.record_episode(original).unwrap();

    // 第一条替代事件本身在单条上限内，第二条旧的更正后记录才超限。
    hub.set_quota_policy(QuotaPolicy::new().with_max_record_bytes((updated_old_len - 1) as usize))
        .unwrap();
    assert!(quota_exceeded(hub.correct_episode(
        "old_event",
        replacement.clone(),
        "fix typo",
        3
    )));
    let old = hub.get_episode("old_event").unwrap();
    assert_eq!(old.status, EpisodeStatus::Active);
    assert!(old.superseded_by.is_none());
    assert_eq!(old.revision, 1);
    assert!(hub.get_episode("new_event").is_none());
    assert!(hub.poisoned_reason().is_none());
    assert_eq!(
        fs::read_dir(dir.path().join("episodes")).unwrap().count(),
        1
    );

    // 合计字节也必须在第一次写盘前按两份最终记录一起预检。
    hub.set_quota_policy(QuotaPolicy::new().with_max_total_record_bytes(final_pair_len - 1))
        .unwrap();
    assert!(quota_exceeded(hub.correct_episode(
        "old_event",
        replacement.clone(),
        "fix typo",
        3
    )));
    assert_eq!(hub.get_episode("old_event").unwrap().revision, 1);
    assert!(hub.get_episode("new_event").is_none());
    assert_eq!(
        fs::read_dir(dir.path().join("episodes")).unwrap().count(),
        1
    );

    // 合计上限恰好等于两份最终记录时可以完整提交，证明预检没有多算或漏算。
    hub.set_quota_policy(QuotaPolicy::new().with_max_total_record_bytes(final_pair_len))
        .unwrap();
    let corrected = hub
        .correct_episode("old_event", replacement, "fix typo", 3)
        .unwrap();
    assert_eq!(corrected.superseded_by.as_deref(), Some("new_event"));
    let old = hub.get_episode("old_event").unwrap();
    assert_eq!(old.status, EpisodeStatus::Superseded);
    assert_eq!(old.superseded_by.as_deref(), Some("new_event"));
    assert_eq!(
        hub.get_episode("new_event").unwrap().status,
        EpisodeStatus::Active
    );
}
