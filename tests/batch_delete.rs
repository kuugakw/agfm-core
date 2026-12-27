use agfm_core::{
    BatchOutcome, BatchWrite, EpisodeRequest, MemoryError, MemoryHub, RememberRequest,
};

#[test]
fn batch_delete_removes_knowledge_and_episodes_and_reports_missing_as_false() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("待删除知识", "lore").doc_id("k_del"))
        .unwrap();
    hub.remember(RememberRequest::new("保留知识", "lore").doc_id("k_keep"))
        .unwrap();
    hub.record_episode(EpisodeRequest::new(1, "待删除事件").episode_id("e_del"))
        .unwrap();
    hub.record_episode(EpisodeRequest::new(2, "保留事件").episode_id("e_keep"))
        .unwrap();

    let report = hub
        .write_batch(vec![
            BatchWrite::RemoveKnowledge {
                doc_id: "k_del".to_string(),
            },
            BatchWrite::RemoveEpisode {
                episode_id: "e_del".to_string(),
            },
            BatchWrite::RemoveKnowledge {
                doc_id: "missing_k".to_string(),
            },
            BatchWrite::RemoveEpisode {
                episode_id: "missing_e".to_string(),
            },
        ])
        .unwrap();
    assert_eq!(report.outcomes.len(), 4);
    match &report.outcomes[0] {
        BatchOutcome::KnowledgeRemoved { doc_id, removed } => {
            assert_eq!(doc_id, "k_del");
            assert!(*removed);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    match &report.outcomes[1] {
        BatchOutcome::EpisodeRemoved {
            episode_id,
            removed,
        } => {
            assert_eq!(episode_id, "e_del");
            assert!(*removed);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    for (outcome, expected_id) in [
        (&report.outcomes[2], "missing_k"),
        (&report.outcomes[3], "missing_e"),
    ] {
        match outcome {
            BatchOutcome::KnowledgeRemoved { doc_id, removed }
            | BatchOutcome::EpisodeRemoved {
                episode_id: doc_id,
                removed,
            } => {
                assert_eq!(doc_id, expected_id);
                assert!(!*removed);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
    }
    assert!(hub.get_knowledge("k_del").is_none());
    assert!(hub.get_episode("e_del").is_none());
    assert!(hub.get_knowledge("k_keep").is_some());
    assert!(hub.get_episode("e_keep").is_some());
    drop(hub);

    let reopened = MemoryHub::open(dir.path()).unwrap();
    assert!(reopened.get_knowledge("k_del").is_none());
    assert!(reopened.get_episode("e_del").is_none());
    assert!(reopened.get_knowledge("k_keep").is_some());
    assert!(reopened.get_episode("e_keep").is_some());
}

#[test]
fn batch_delete_rolls_back_earlier_deletes_when_a_later_item_fails() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("回滚知识", "lore").doc_id("k_back"))
        .unwrap();
    hub.record_episode(EpisodeRequest::new(1, "回滚事件").episode_id("e_back"))
        .unwrap();

    let error = hub
        .write_batch(vec![
            BatchWrite::RemoveKnowledge {
                doc_id: "k_back".to_string(),
            },
            BatchWrite::RemoveEpisode {
                episode_id: "e_back".to_string(),
            },
            BatchWrite::Remember(RememberRequest::new("", "lore").doc_id("invalid")),
            BatchWrite::Remember(RememberRequest::new("不应执行", "lore").doc_id("after_failure")),
        ])
        .unwrap_err();
    assert!(matches!(error, MemoryError::InvalidInput(_)), "{error:?}");
    assert!(hub.get_knowledge("k_back").is_some());
    assert!(hub.get_episode("e_back").is_some());
    assert!(hub.get_knowledge("invalid").is_none());
    assert!(hub.get_knowledge("after_failure").is_none());
    assert!(hub.poisoned_reason().is_none());

    // 回滚重建的 Store 仍可继续正常删除，且不是只在内存里“复活”。
    assert!(hub.remove_knowledge("k_back").unwrap());
    drop(hub);
    let reopened = MemoryHub::open(dir.path()).unwrap();
    assert!(reopened.get_knowledge("k_back").is_none());
    assert!(reopened.get_episode("e_back").is_some());
}
