use agfm_core::{
    BatchOutcome, BatchWrite, Config, EpisodeRequest, MemoryError, MemoryHub, MemoryRestoreOptions,
    QuotaPolicy, RememberRequest, RememberStatus,
};

fn quota_config(dir: &std::path::Path, quotas: QuotaPolicy) -> Config {
    Config::new(dir).with_quota_policy(quotas)
}

#[test]
fn quota_policy_limits_knowledge_and_episode_counts_per_namespace() {
    let dir = tempfile::tempdir().unwrap();
    let quotas = QuotaPolicy::new()
        .with_max_knowledge_docs_per_namespace(1)
        .with_max_episodes_per_namespace(1);
    let mut hub = MemoryHub::with_config(quota_config(dir.path(), quotas.clone())).unwrap();
    hub.create_namespace("alpha").unwrap();

    let first = hub
        .remember(RememberRequest::new("知识一", "lore").doc_id("k1"))
        .unwrap();
    assert_eq!(first.status, RememberStatus::Created);
    let blocked = hub
        .remember(RememberRequest::new("知识二", "lore").doc_id("k2"))
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
    assert!(hub.get_knowledge("k2").is_none());
    assert_eq!(hub.list_knowledge(None).len(), 1);
    assert_eq!(hub.stats().unwrap().knowledge_docs, 1);

    // 配额按命名空间隔离；另一个命名空间仍有自己的额度。
    hub.remember(
        RememberRequest::new("alpha 知识", "lore")
            .doc_id("a1")
            .namespace("alpha"),
    )
    .unwrap();
    // 达到文档数上限不影响对已有文档的确认更新。
    let updated = hub
        .remember(
            RememberRequest::new("知识一（已更新）", "lore")
                .doc_id("k1")
                .confirm(true),
        )
        .unwrap();
    assert_eq!(updated.status, RememberStatus::Updated);
    assert_eq!(updated.doc.unwrap().text, "知识一（已更新）");

    hub.record_episode(EpisodeRequest::new(1, "事件一").episode_id("e1"))
        .unwrap();
    let blocked = hub
        .record_episode(EpisodeRequest::new(2, "事件二").episode_id("e2"))
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
    assert!(hub.get_episode("e2").is_none());
    assert_eq!(hub.episode_count(), 1);
    hub.record_episode(
        EpisodeRequest::new(2, "alpha 事件")
            .episode_id("a-e1")
            .namespace("alpha"),
    )
    .unwrap();

    drop(hub);
    let mut reopened = MemoryHub::with_config(quota_config(dir.path(), quotas)).unwrap();
    assert!(reopened.get_knowledge("k1").is_some());
    assert_eq!(
        reopened.get_knowledge("k1").unwrap().text,
        "知识一（已更新）"
    );
    assert!(matches!(
        reopened.remember(RememberRequest::new("重新打开后的新知识", "lore").doc_id("k3")),
        Err(MemoryError::QuotaExceeded(_))
    ));
    assert!(matches!(
        reopened.record_episode(EpisodeRequest::new(3, "重新打开后的新事件").episode_id("e3")),
        Err(MemoryError::QuotaExceeded(_))
    ));
    assert_eq!(reopened.episode_count(), 2);
}

#[test]
fn existing_state_above_a_new_quota_stays_readable_and_can_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut unlimited = MemoryHub::open(dir.path()).unwrap();
        unlimited
            .remember(RememberRequest::new("旧知识一", "lore").doc_id("old1"))
            .unwrap();
        unlimited
            .remember(RememberRequest::new("旧知识二", "lore").doc_id("old2"))
            .unwrap();
    }
    let quotas = QuotaPolicy::new().with_max_knowledge_docs_per_namespace(1);
    let mut hub = MemoryHub::with_config(quota_config(dir.path(), quotas)).unwrap();
    assert_eq!(hub.list_knowledge(None).len(), 2);
    assert!(matches!(
        hub.remember(RememberRequest::new("新增会被拒绝", "lore").doc_id("new")),
        Err(MemoryError::QuotaExceeded(_))
    ));
    assert!(hub.remove_knowledge("old1").unwrap());
    // 删除到只剩 1 条（恰好等于上限）时仍不能新增。
    assert!(matches!(
        hub.remember(RememberRequest::new("仍会被拒绝", "lore").doc_id("new")),
        Err(MemoryError::QuotaExceeded(_))
    ));
    assert!(hub.get_knowledge("old2").is_some());
    assert!(hub.remove_knowledge("old2").unwrap());
    hub.remember(RememberRequest::new("删除后可新增", "lore").doc_id("new"))
        .unwrap();
    assert!(hub.get_knowledge("new").is_some());
    assert!(hub.get_knowledge("old1").is_none());
    assert!(hub.get_knowledge("old2").is_none());

    // workspace 写入门槛：达到上限后拒绝增长性写入，但只读、删除型批与恢复写入路径继续可用。
    let limit = hub.workspace_usage().unwrap().total_bytes;
    drop(hub);
    let mut hub =
        MemoryHub::with_config(Config::new(dir.path()).with_workspace_admission_bytes(limit))
            .unwrap();
    let readable = hub.search("删除后可新增", &Default::default()).unwrap();
    assert_eq!(readable.len(), 1);
    assert_eq!(readable[0].doc_id, "new");
    assert!(matches!(
        hub.remember(RememberRequest::new("超线拒绝", "lore").doc_id("blocked")),
        Err(MemoryError::QuotaExceeded(_))
    ));
    assert!(hub.get_knowledge("blocked").is_none());
    assert!(!dir.path().join(".agfm-batch-tx").exists());
    let removed = hub
        .write_batch(vec![BatchWrite::RemoveKnowledge {
            doc_id: "new".to_string(),
        }])
        .unwrap();
    assert!(matches!(
        removed.outcomes.as_slice(),
        [BatchOutcome::KnowledgeRemoved { removed: true, .. }]
    ));
    assert!(hub.workspace_usage().unwrap().total_bytes < limit);
    hub.remember(RememberRequest::new("删除后可写", "lore").doc_id("after_cleanup"))
        .unwrap();
    assert!(hub.get_knowledge("after_cleanup").is_some());

    // 恢复不设入口门槛：先在线下创建检查点，再让门槛被跨越，随后默认保护式恢复仍可完成。
    let before_checkpoint = hub.workspace_usage().unwrap().total_bytes;
    drop(hub);
    let mut hub = MemoryHub::with_config(
        Config::new(dir.path()).with_workspace_admission_bytes(before_checkpoint + 1),
    )
    .unwrap();
    let checkpoint = hub
        .create_memory_checkpoint("admission-gate", None)
        .unwrap();
    assert!(hub.workspace_usage().unwrap().total_bytes > before_checkpoint + 1);
    let restored = hub
        .restore_memory_checkpoint(&checkpoint.checkpoint_id, MemoryRestoreOptions::default())
        .unwrap();
    assert_eq!(restored.checkpoint_id, checkpoint.checkpoint_id);
    assert!(hub.get_knowledge("after_cleanup").is_some());
    assert_eq!(
        hub.config().workspace_admission_bytes,
        Some(before_checkpoint + 1)
    );
    // 运行时调整：非法值不改现状；None 关闭后可写；重新设到当前占用后又拒绝增长。
    assert!(matches!(
        hub.set_workspace_admission_bytes(Some(0)),
        Err(MemoryError::Config(_))
    ));
    assert_eq!(
        hub.config().workspace_admission_bytes,
        Some(before_checkpoint + 1)
    );
    assert!(matches!(
        hub.remember(RememberRequest::new("超线仍拒绝", "lore").doc_id("still_blocked")),
        Err(MemoryError::QuotaExceeded(_))
    ));
    hub.set_workspace_admission_bytes(None).unwrap();
    assert_eq!(hub.config().workspace_admission_bytes, None);
    hub.remember(RememberRequest::new("运行时可写", "lore").doc_id("runtime"))
        .unwrap();
    assert!(hub.get_knowledge("runtime").is_some());
    let runtime_limit = hub.workspace_usage().unwrap().total_bytes;
    hub.set_workspace_admission_bytes(Some(runtime_limit))
        .unwrap();
    assert!(matches!(
        hub.remember(RememberRequest::new("重新启用", "lore").doc_id("reenabled")),
        Err(MemoryError::QuotaExceeded(_))
    ));
}

#[test]
fn record_byte_quota_rejects_new_and_grown_records_without_side_effects() {
    let dir = tempfile::tempdir().unwrap();
    let quotas = QuotaPolicy::new().with_max_record_bytes(4096);
    let mut hub = MemoryHub::with_config(quota_config(dir.path(), quotas)).unwrap();
    hub.remember(RememberRequest::new("small", "lore").doc_id("small_doc"))
        .unwrap();
    let revision = hub.get_knowledge("small_doc").unwrap().revision;

    let huge = "x".repeat(5000);
    let blocked = hub
        .remember(RememberRequest::new(huge.clone(), "lore").doc_id("huge_doc"))
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
    assert!(hub.get_knowledge("huge_doc").is_none());

    let blocked = hub
        .remember(
            RememberRequest::new(huge.clone(), "lore")
                .doc_id("small_doc")
                .confirm(true),
        )
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
    let kept = hub.get_knowledge("small_doc").unwrap();
    assert_eq!(kept.text, "small");
    assert_eq!(kept.revision, revision);

    hub.record_episode(EpisodeRequest::new(1, "small event").episode_id("small_ep"))
        .unwrap();
    let blocked = hub
        .record_episode(EpisodeRequest::new(2, huge).episode_id("huge_ep"))
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
    assert!(hub.get_episode("huge_ep").is_none());
    assert_eq!(hub.episode_count(), 1);
}

#[test]
fn write_batch_commits_all_results_and_rolls_back_a_failing_batch_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.create_namespace("alpha").unwrap();

    let report = hub
        .write_batch(vec![
            BatchWrite::Remember(
                RememberRequest::new("批一", "lore")
                    .doc_id("b1")
                    .namespace("alpha"),
            ),
            BatchWrite::RecordEpisode(
                EpisodeRequest::new(10, "批事件一")
                    .episode_id("be1")
                    .namespace("alpha"),
            ),
            BatchWrite::Remember(RememberRequest::new("批二", "lore").doc_id("b2")),
        ])
        .unwrap();
    assert_eq!(report.outcomes.len(), 3);
    match &report.outcomes[0] {
        BatchOutcome::Remembered { result } => {
            assert_eq!(result.status, RememberStatus::Created);
            assert_eq!(result.doc.as_ref().unwrap().doc_id, "b1");
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    match &report.outcomes[1] {
        BatchOutcome::EpisodeRecorded { episode } => assert_eq!(episode.episode_id, "be1"),
        other => panic!("unexpected outcome: {other:?}"),
    }
    match &report.outcomes[2] {
        BatchOutcome::Remembered { result } => {
            assert_eq!(result.status, RememberStatus::Created);
            assert_eq!(result.doc.as_ref().unwrap().doc_id, "b2");
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(hub.get_knowledge("b1").is_some());
    assert!(hub.get_knowledge("b2").is_some());
    assert!(hub.get_episode("be1").is_some());
    assert!(hub.poisoned_reason().is_none());

    let knowledge_before = hub.list_knowledge(None).len();
    let episodes_before = hub.episode_count();
    // 第一条执行成功，第二条因果前置缺失而失败：整批回滚，第三条也不执行。
    let error = hub
        .write_batch(vec![
            BatchWrite::Remember(RememberRequest::new("回滚一", "lore").doc_id("rolled_back")),
            BatchWrite::RecordEpisode(
                EpisodeRequest::new(20, "坏事件")
                    .episode_id("bad_ep")
                    .caused_by("missing_cause"),
            ),
            BatchWrite::Remember(RememberRequest::new("不应执行", "lore").doc_id("after_failure")),
        ])
        .unwrap_err();
    assert!(matches!(error, MemoryError::InvalidInput(_)), "{error:?}");
    assert!(hub.get_knowledge("rolled_back").is_none());
    assert!(hub.get_knowledge("after_failure").is_none());
    assert!(hub.get_episode("bad_ep").is_none());
    assert_eq!(hub.list_knowledge(None).len(), knowledge_before);
    assert_eq!(hub.episode_count(), episodes_before);
    assert!(hub.get_knowledge("b1").is_some());
    assert!(hub.get_episode("be1").is_some());
    assert!(hub.poisoned_reason().is_none());
    assert!(!dir.path().join(".agfm-batch-tx").exists());

    drop(hub);
    let reopened = MemoryHub::open(dir.path()).unwrap();
    assert!(reopened.get_knowledge("b1").is_some());
    assert!(reopened.get_knowledge("b2").is_some());
    assert!(reopened.get_episode("be1").is_some());
    assert!(reopened.get_knowledge("rolled_back").is_none());
    assert!(reopened.get_episode("bad_ep").is_none());
    assert_eq!(reopened.episode_count(), episodes_before);
}

#[test]
fn write_batch_length_and_document_quota_fail_before_exposing_partial_changes() {
    let dir = tempfile::tempdir().unwrap();
    let quotas = QuotaPolicy::new()
        .with_max_batch_operations(2)
        .with_max_knowledge_docs_per_namespace(1);
    let mut hub = MemoryHub::with_config(quota_config(dir.path(), quotas)).unwrap();

    assert!(hub.write_batch(Vec::new()).unwrap().outcomes.is_empty());
    let too_long = hub
        .write_batch(vec![
            BatchWrite::Remember(RememberRequest::new("1", "lore").doc_id("q1")),
            BatchWrite::Remember(RememberRequest::new("2", "lore").doc_id("q2")),
            BatchWrite::Remember(RememberRequest::new("3", "lore").doc_id("q3")),
        ])
        .unwrap_err();
    assert!(
        matches!(too_long, MemoryError::QuotaExceeded(_)),
        "{too_long:?}"
    );
    assert!(hub.list_knowledge(None).is_empty());
    assert!(!dir.path().join(".agfm-batch-tx").exists());

    // 第一条写成功，第二条会越过文档数上限；整批回滚，包括第一条。
    let quota_error = hub
        .write_batch(vec![
            BatchWrite::Remember(RememberRequest::new("批内一", "lore").doc_id("q1")),
            BatchWrite::Remember(RememberRequest::new("批内二", "lore").doc_id("q2")),
        ])
        .unwrap_err();
    assert!(
        matches!(quota_error, MemoryError::QuotaExceeded(_)),
        "{quota_error:?}"
    );
    assert!(hub.list_knowledge(None).is_empty());
    assert_eq!(hub.stats().unwrap().knowledge_docs, 0);
    assert!(hub.get_knowledge("q1").is_none());
    assert!(hub.poisoned_reason().is_none());
    assert!(!dir.path().join(".agfm-batch-tx").exists());

    // 回滚/重载后同一句柄仍可继续正常使用。
    let report = hub
        .write_batch(vec![BatchWrite::Remember(
            RememberRequest::new("批内一", "lore").doc_id("q1"),
        )])
        .unwrap();
    assert_eq!(report.outcomes.len(), 1);
    assert!(hub.get_knowledge("q1").is_some());
}

#[test]
fn doctor_reports_an_unfinished_batch_transaction() {
    let dir = tempfile::tempdir().unwrap();
    {
        let _hub = MemoryHub::open(dir.path()).unwrap();
    }
    let tx = dir.path().join(".agfm-batch-tx").join("pending");
    std::fs::create_dir_all(&tx).unwrap();
    std::fs::write(tx.join("manifest.json"), r#"{"state":"preparing"}"#).unwrap();
    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(!report.healthy);
    assert!(report
        .issues
        .iter()
        .any(|issue| { issue.layer == "transactions" && issue.path.contains(".agfm-batch-tx") }));
}
