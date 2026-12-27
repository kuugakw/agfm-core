use std::fs;
use std::path::Path;

use agfm_core::{Config, MemoryError, MemoryHub, QuotaPolicy, RememberRequest};

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

#[test]
fn quota_policy_persists_when_opted_in_and_overrides_config_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let policy_path = dir.path().join("quota_policy.json");
    let persistent = |quotas: QuotaPolicy| {
        Config::new(dir.path())
            .with_quota_policy(quotas)
            .with_quota_policy_persistence(true)
    };

    let mut hub = MemoryHub::with_config(persistent(QuotaPolicy::new())).unwrap();
    hub.remember(RememberRequest::new("持久化知识", "lore").doc_id("persist_k"))
        .unwrap();
    let record_bytes = hub.quota_usage().unwrap().total_record_bytes;
    let limited = QuotaPolicy::new()
        .with_max_knowledge_docs_per_namespace(1)
        .with_max_record_bytes(64 * 1024)
        .with_max_total_record_bytes(record_bytes + 4096)
        .with_max_batch_operations(1);
    hub.set_quota_policy(limited.clone()).unwrap();
    assert_eq!(hub.quota_policy(), &limited);
    assert!(policy_path.exists());
    let written: QuotaPolicy = serde_json::from_slice(&fs::read(&policy_path).unwrap()).unwrap();
    assert_eq!(written, limited);
    let usage = hub.workspace_usage().unwrap();
    assert_eq!(
        usage.by_area["metadata"],
        file_len(&dir.path().join("meta.json"))
            + file_len(&dir.path().join(".agfm.lock"))
            + file_len(&policy_path)
    );
    assert_eq!(usage.by_area["other"], 0);

    // 以相同选项重开：文件里的策略优先于新的 Config.quotas。
    drop(hub);
    let mut hub =
        MemoryHub::with_config(persistent(QuotaPolicy::new().with_max_batch_operations(99)))
            .unwrap();
    assert_eq!(hub.quota_policy(), &limited);
    let blocked = hub
        .remember(RememberRequest::new("第二知识", "lore").doc_id("persist_k2"))
        .unwrap_err();
    assert!(
        matches!(blocked, MemoryError::QuotaExceeded(_)),
        "{blocked:?}"
    );
    assert!(hub.get_knowledge("persist_k2").is_none());
    drop(hub);

    // 未启用持久化的句柄忽略策略文件，仍按自己的 Config 打开；运行时修改也不碰文件。
    let mut hub = MemoryHub::with_config(Config::new(dir.path())).unwrap();
    assert_eq!(hub.quota_policy(), &QuotaPolicy::default());
    hub.remember(RememberRequest::new("忽略文件的第二知识", "lore").doc_id("persist_k2"))
        .unwrap();
    hub.set_quota_policy(QuotaPolicy::new().with_max_batch_operations(3))
        .unwrap();
    let kept: QuotaPolicy = serde_json::from_slice(&fs::read(&policy_path).unwrap()).unwrap();
    assert_eq!(kept, limited);
}

#[test]
fn persisted_quota_file_is_validated_and_runtime_changes_are_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let policy_path = dir.path().join("quota_policy.json");

    // 默认关闭持久化：运行时 set 不创建文件。
    let plain = tempfile::tempdir().unwrap();
    let mut plain_hub = MemoryHub::with_config(Config::new(plain.path())).unwrap();
    plain_hub
        .set_quota_policy(QuotaPolicy::new().with_max_batch_operations(3))
        .unwrap();
    assert!(!plain.path().join("quota_policy.json").exists());

    // 损坏的策略文件：启用持久化时拒绝打开；未启用时忽略。
    fs::write(&policy_path, b"{broken").unwrap();
    let with_persist = |quotas| {
        Config::new(dir.path())
            .with_quota_policy(quotas)
            .with_quota_policy_persistence(true)
    };
    let corrupted = match MemoryHub::with_config(with_persist(QuotaPolicy::new())) {
        Ok(_) => panic!("corrupt quota_policy.json must not open when persistence is enabled"),
        Err(error) => error,
    };
    assert!(
        matches!(corrupted, MemoryError::Corrupt(_)),
        "{corrupted:?}"
    );
    let hub = MemoryHub::with_config(
        Config::new(dir.path()).with_quota_policy(QuotaPolicy::new().with_max_batch_operations(7)),
    )
    .unwrap();
    assert_eq!(hub.quota_policy().max_batch_operations, Some(7));
    drop(hub);

    // 语法合法但零限额的策略文件被拒绝（Config），不静默当作不限制。
    fs::write(
        &policy_path,
        serde_json::to_vec_pretty(&QuotaPolicy::new().with_max_record_bytes(0)).unwrap(),
    )
    .unwrap();
    let invalid = match MemoryHub::with_config(with_persist(QuotaPolicy::new())) {
        Ok(_) => panic!("zero limits in quota_policy.json must be rejected"),
        Err(error) => error,
    };
    assert!(matches!(invalid, MemoryError::Config(_)), "{invalid:?}");

    // 没有文件时使用 Config.quotas；合法 set 原子写盘，之后非法 set 不改内存也不改文件。
    fs::remove_file(&policy_path).unwrap();
    let configured = QuotaPolicy::new().with_max_batch_operations(7);
    let mut hub = MemoryHub::with_config(with_persist(configured.clone())).unwrap();
    assert_eq!(hub.quota_policy(), &configured);
    let valid = QuotaPolicy::new()
        .with_max_episodes_per_namespace(2)
        .with_max_batch_operations(4);
    hub.set_quota_policy(valid.clone()).unwrap();
    let file_before = fs::read(&policy_path).unwrap();
    let bad = hub
        .set_quota_policy(QuotaPolicy::new().with_max_episodes_per_namespace(0))
        .unwrap_err();
    assert!(matches!(bad, MemoryError::Config(_)), "{bad:?}");
    assert_eq!(hub.quota_policy(), &valid);
    assert_eq!(fs::read(&policy_path).unwrap(), file_before);
    let parsed: QuotaPolicy = serde_json::from_slice(&file_before).unwrap();
    assert_eq!(parsed, valid);
}
