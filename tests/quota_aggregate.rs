use std::fs;
use std::path::Path;

use agfm_core::{
    BatchWrite, Config, EpisodeRequest, MemoryError, MemoryHub, MemoryRestoreOptions, QuotaPolicy,
    RememberRequest, RememberStatus,
};

fn record_bytes(workspace: &Path) -> u64 {
    let mut total = 0;
    for dir in ["knowledge", "episodes"] {
        let Ok(entries) = fs::read_dir(workspace.join(dir)) else {
            continue;
        };
        for entry in entries {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "json") {
                total += entry.metadata().unwrap().len();
            }
        }
    }
    total
}

fn knowledge_file_bytes(workspace: &Path, doc_id: &str) -> Option<u64> {
    let entries = fs::read_dir(workspace.join("knowledge")).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let bytes = fs::read(&path).ok()?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        if value["doc_id"] == doc_id {
            return Some(bytes.len() as u64);
        }
    }
    None
}

fn episode_file_bytes(workspace: &Path, episode_id: &str) -> Option<u64> {
    let entries = fs::read_dir(workspace.join("episodes")).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let bytes = fs::read(&path).ok()?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        if value["episode_id"] == episode_id {
            return Some(bytes.len() as u64);
        }
    }
    None
}

#[test]
fn aggregate_record_quota_counts_both_stores_and_releases_deleted_records() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.remember(RememberRequest::new("较长的初始化知识".repeat(20), "lore").doc_id("k1"))
            .unwrap();
        hub.record_episode(EpisodeRequest::new(1, "初始事件").episode_id("e1"))
            .unwrap();
    }
    let used = record_bytes(dir.path());
    let limit = used - 1;
    let quotas = QuotaPolicy::new().with_max_total_record_bytes(limit);
    let mut hub =
        MemoryHub::with_config(Config::new(dir.path()).with_quota_policy(quotas)).unwrap();

    // 旧状态已经超过新上限：仍可打开、读取与删除，但不能继续增长。
    assert!(hub.get_knowledge("k1").is_some());
    assert!(hub.get_episode("e1").is_some());
    assert_eq!(record_bytes(dir.path()), used);
    let blocked_knowledge = hub
        .remember(RememberRequest::new("新知识", "lore").doc_id("k2"))
        .unwrap_err();
    assert!(
        matches!(blocked_knowledge, MemoryError::QuotaExceeded(_)),
        "{blocked_knowledge:?}"
    );
    let blocked_episode = hub
        .record_episode(EpisodeRequest::new(2, "新事件").episode_id("e2"))
        .unwrap_err();
    assert!(
        matches!(blocked_episode, MemoryError::QuotaExceeded(_)),
        "{blocked_episode:?}"
    );
    assert_eq!(record_bytes(dir.path()), used);

    assert!(hub.remove_knowledge("k1").unwrap());
    assert!(record_bytes(dir.path()) < used);
    let k2 = hub
        .remember(RememberRequest::new("短", "lore").doc_id("k2"))
        .unwrap();
    assert_eq!(k2.status, RememberStatus::Created);
    assert!(record_bytes(dir.path()) <= limit);

    assert!(hub.remove_episode("e1").unwrap());
    hub.record_episode(EpisodeRequest::new(2, "短事件").episode_id("e2"))
        .unwrap();
    assert!(record_bytes(dir.path()) <= limit);
    assert!(hub.get_knowledge("k2").is_some());
    assert!(hub.get_episode("e2").is_some());
}

#[test]
fn aggregate_record_quota_applies_to_updates_after_space_is_freed() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.remember(RememberRequest::new("旧", "lore").doc_id("k1"))
            .unwrap();
        hub.record_episode(EpisodeRequest::new(1, "事件").episode_id("e1"))
            .unwrap();
        hub.remember(RememberRequest::new("p".repeat(4000), "padding").doc_id("pad"))
            .unwrap();
    }
    let used = record_bytes(dir.path());
    let quotas = QuotaPolicy::new().with_max_total_record_bytes(used);
    let mut hub =
        MemoryHub::with_config(Config::new(dir.path()).with_quota_policy(quotas)).unwrap();
    let original = hub.get_knowledge("k1").unwrap().clone();

    // 更新导致合计增长，但没有任何空间：拒绝且旧文档与文件都不变。
    let blocked = hub
        .remember(
            RememberRequest::new("新".repeat(1000), "lore")
                .doc_id("k1")
                .confirm(true),
        )
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
    let kept = hub.get_knowledge("k1").unwrap();
    assert_eq!(kept.text, "旧");
    assert_eq!(kept.revision, original.revision);
    assert_eq!(record_bytes(dir.path()), used);

    // 删除占位文档释放额度后，更新通过同一个聚合账本成功入库。
    assert!(hub.remove_knowledge("pad").unwrap());
    let updated = hub
        .remember(
            RememberRequest::new("中".repeat(100), "lore")
                .doc_id("k1")
                .confirm(true),
        )
        .unwrap();
    assert_eq!(updated.status, RememberStatus::Updated);
    assert_eq!(hub.get_knowledge("k1").unwrap().text, "中".repeat(100));
    assert!(record_bytes(dir.path()) <= used);
}

#[test]
fn aggregate_record_quota_is_rebuilt_after_checkpoint_restore_and_clear_all() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.remember(RememberRequest::new("基础知识".repeat(30), "lore").doc_id("k1"))
            .unwrap();
    }
    let used = record_bytes(dir.path());
    let quotas = QuotaPolicy::new().with_max_total_record_bytes(used);
    let mut hub =
        MemoryHub::with_config(Config::new(dir.path()).with_quota_policy(quotas)).unwrap();
    let checkpoint = hub.create_memory_checkpoint("base", None).unwrap();

    assert!(hub.remove_knowledge("k1").unwrap());
    hub.remember(RememberRequest::new("临时知识", "lore").doc_id("k2"))
        .unwrap();
    assert!(hub.get_knowledge("k2").is_some());
    hub.restore_memory_checkpoint(&checkpoint.checkpoint_id, MemoryRestoreOptions::default())
        .unwrap();
    assert!(hub.get_knowledge("k1").is_some());
    assert!(hub.get_knowledge("k2").is_none());
    // 恢复后的账本重新按 k1 的字节数计，满额时拒绝增长。
    let blocked = hub
        .remember(RememberRequest::new("恢复后不能新增", "lore").doc_id("k3"))
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );

    assert!(hub.clear_all().unwrap() >= 1);
    assert!(hub.get_knowledge("k1").is_none());
    let fresh = hub
        .remember(RememberRequest::new("清空后新增", "lore").doc_id("fresh"))
        .unwrap();
    assert_eq!(fresh.status, RememberStatus::Created);
    assert!(record_bytes(dir.path()) <= used);
}

#[test]
fn aggregate_record_quota_batch_failure_rolls_back_and_reloads_the_budget() {
    // 先在无配额 workspace 精确量出候选记录的文件大小，避免测试依赖字段布局的长度。
    let batch_k = RememberRequest::new("批量中的知识", "batch_lore").doc_id("batch_k");
    let batch_e = EpisodeRequest::new(7, "批量中的事件").episode_id("batch_e");
    let probe = tempfile::tempdir().unwrap();
    {
        let mut hub = MemoryHub::open(probe.path()).unwrap();
        hub.remember(RememberRequest::new("base", "lore").doc_id("base"))
            .unwrap();
        hub.remember(batch_k.clone()).unwrap();
        hub.record_episode(batch_e.clone()).unwrap();
    }
    let batch_k_bytes = knowledge_file_bytes(probe.path(), "batch_k").unwrap();
    let _batch_e_bytes = episode_file_bytes(probe.path(), "batch_e").unwrap();

    let dir = tempfile::tempdir().unwrap();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.remember(RememberRequest::new("base", "lore").doc_id("base"))
            .unwrap();
    }
    let base_bytes = record_bytes(dir.path());
    let limit = base_bytes + batch_k_bytes;
    let quotas = QuotaPolicy::new().with_max_total_record_bytes(limit);
    let mut hub =
        MemoryHub::with_config(Config::new(dir.path()).with_quota_policy(quotas)).unwrap();

    // 第一条 Remember 恰好用完额度，第二条 Episode 超限：整批回滚并重建聚合预算。
    let error = hub
        .write_batch(vec![
            BatchWrite::Remember(batch_k.clone()),
            BatchWrite::RecordEpisode(batch_e.clone()),
        ])
        .unwrap_err();
    assert!(matches!(error, MemoryError::QuotaExceeded(_)), "{error:?}");
    assert!(hub.get_knowledge("batch_k").is_none());
    assert!(hub.get_episode("batch_e").is_none());
    assert_eq!(record_bytes(dir.path()), base_bytes);
    assert!(hub.get_knowledge("base").is_some());
    assert!(!dir.path().join(".agfm-batch-tx").exists());

    let report = hub
        .write_batch(vec![BatchWrite::Remember(batch_k.clone())])
        .unwrap();
    assert_eq!(report.outcomes.len(), 1);
    assert!(hub.get_knowledge("batch_k").is_some());
    assert!(record_bytes(dir.path()) <= limit);
    // 成功批写也累计了第一条的字节：接着写 Episode 仍被聚合额度拦住。
    let blocked = hub.record_episode(batch_e).unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
}
