use std::fs;
use std::path::Path;

use agfm_core::{
    EpisodeRequest, MemoryError, MemoryHub, QuotaPolicy, RememberRequest, RememberStatus,
};

fn store_bytes(workspace: &Path, dir: &str) -> u64 {
    fs::read_dir(workspace.join(dir))
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .map(|entry| entry.metadata().unwrap().len())
        .sum()
}

#[test]
fn runtime_quota_policy_updates_limits_and_usage_without_rewriting_records() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    assert_eq!(hub.quota_policy(), &QuotaPolicy::default());
    hub.remember(RememberRequest::new("初始知识", "lore").doc_id("k1"))
        .unwrap();
    hub.record_episode(EpisodeRequest::new(1, "初始事件").episode_id("e1"))
        .unwrap();

    let usage = hub.quota_usage().unwrap();
    assert_eq!(usage.knowledge_docs_by_namespace.get("default"), Some(&1));
    assert_eq!(usage.episodes_by_namespace.get("default"), Some(&1));
    assert_eq!(usage.knowledge_bytes, store_bytes(dir.path(), "knowledge"));
    assert_eq!(usage.episode_bytes, store_bytes(dir.path(), "episodes"));
    assert_eq!(
        usage.total_record_bytes,
        usage.knowledge_bytes + usage.episode_bytes
    );
    let before = usage.total_record_bytes;

    let limited = QuotaPolicy::new()
        .with_max_knowledge_docs_per_namespace(1)
        .with_max_episodes_per_namespace(1)
        .with_max_record_bytes(64 * 1024)
        .with_max_total_record_bytes(before + 4096)
        .with_max_batch_operations(1);
    hub.set_quota_policy(limited.clone()).unwrap();
    assert_eq!(hub.quota_policy(), &limited);
    let after_set = hub.quota_usage().unwrap();
    assert_eq!(after_set.total_record_bytes, before);
    assert_eq!(
        after_set.knowledge_docs_by_namespace.get("default"),
        Some(&1)
    );
    assert_eq!(after_set.episodes_by_namespace.get("default"), Some(&1));
    // 写侧修改配置不重写记录文件。
    assert_eq!(store_bytes(dir.path(), "knowledge"), usage.knowledge_bytes);
    assert_eq!(store_bytes(dir.path(), "episodes"), usage.episode_bytes);

    let blocked_k = hub
        .remember(RememberRequest::new("第二知识", "lore").doc_id("k2"))
        .unwrap_err();
    assert!(
        matches!(blocked_k, MemoryError::QuotaExceeded(_)),
        "{blocked_k:?}"
    );
    let blocked_e = hub
        .record_episode(EpisodeRequest::new(2, "第二事件").episode_id("e2"))
        .unwrap_err();
    assert!(
        matches!(blocked_e, MemoryError::QuotaExceeded(_)),
        "{blocked_e:?}"
    );
    assert!(hub.get_knowledge("k2").is_none());
    assert!(hub.get_episode("e2").is_none());
    assert_eq!(hub.quota_usage().unwrap().total_record_bytes, before);

    // 更新已有记录不增加知识计数；放宽更新后的字节上限后可以原地更新。
    let updated = hub
        .remember(
            RememberRequest::new("更新后的初始知识", "lore")
                .doc_id("k1")
                .confirm(true),
        )
        .unwrap();
    assert_eq!(updated.status, RememberStatus::Updated);
    assert!(hub.quota_usage().unwrap().total_record_bytes <= before + 4096);

    // 运行中取消所有配额后，同一 hub 立即恢复可写，账本仍基于当前记录。
    hub.set_quota_policy(QuotaPolicy::new()).unwrap();
    assert_eq!(hub.quota_policy(), &QuotaPolicy::default());
    let current = hub.quota_usage().unwrap().total_record_bytes;
    hub.remember(RememberRequest::new("第二知识", "lore").doc_id("k2"))
        .unwrap();
    hub.record_episode(EpisodeRequest::new(2, "第二事件").episode_id("e2"))
        .unwrap();
    let expanded = hub.quota_usage().unwrap();
    assert!(expanded.total_record_bytes > current);
    assert_eq!(
        expanded.knowledge_docs_by_namespace.get("default"),
        Some(&2)
    );
    assert_eq!(expanded.episodes_by_namespace.get("default"), Some(&2));

    // 再次收紧到当前合计：不迁移、不删除已有记录，但拒绝继续增长。
    let exact = expanded.total_record_bytes;
    hub.set_quota_policy(QuotaPolicy::new().with_max_total_record_bytes(exact))
        .unwrap();
    let blocked = hub
        .remember(RememberRequest::new("第三知识", "lore").doc_id("k3"))
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
    assert_eq!(hub.quota_usage().unwrap().total_record_bytes, exact);
    assert!(hub.get_knowledge("k1").is_some());
    assert!(hub.get_episode("e1").is_some());
}

#[test]
fn runtime_quota_policy_rejects_zero_limits_without_changing_current_policy() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    hub.remember(RememberRequest::new("保留知识", "lore").doc_id("k1"))
        .unwrap();
    let valid = QuotaPolicy::new()
        .with_max_knowledge_docs_per_namespace(10)
        .with_max_total_record_bytes(1024 * 1024);
    hub.set_quota_policy(valid.clone()).unwrap();
    let usage_before = hub.quota_usage().unwrap();

    let invalid_policies = [
        QuotaPolicy::new().with_max_knowledge_docs_per_namespace(0),
        QuotaPolicy::new().with_max_episodes_per_namespace(0),
        QuotaPolicy::new().with_max_record_bytes(0),
        QuotaPolicy::new().with_max_total_record_bytes(0),
        QuotaPolicy::new().with_max_batch_operations(0),
    ];
    for invalid in invalid_policies {
        let error = hub.set_quota_policy(invalid).unwrap_err();
        assert!(matches!(error, MemoryError::Config(_)), "{error:?}");
        assert_eq!(hub.quota_policy(), &valid);
        assert_eq!(hub.quota_usage().unwrap(), usage_before);
        assert_eq!(hub.get_knowledge("k1").unwrap().text, "保留知识");
    }
}
