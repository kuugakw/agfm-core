//! 共同底座回归（从游戏线的通用引擎修复回灌，去掉游戏语义后适配 agfm-core）。
//!
//! 覆盖：损坏 / 碰撞文件名不被覆盖、外部向量维度、检索参数校验、超限上下文规范化、
//! 确认覆盖保留证据、重复文件名绑定、doctor 事务目录、只读锁文件、长文件名与快照时间排序。

mod common;

use std::fs;

use agfm_core::{
    BehaviorStatus, Config, Evidence, MemoryError, MemoryHub, RememberRequest, RememberStatus,
    SearchMode, SearchOptions, SnapshotMeta,
};
use serde_json::{json, Value};

use common::{open_hub, temp_workspace};

#[test]
fn corrupt_knowledge_file_is_never_silently_overwritten() {
    let dir = temp_workspace();
    let path;
    {
        let mut hub = open_hub(&dir);
        let doc = hub
            .remember(
                RememberRequest::new("原始知识点", "lore")
                    .doc_id("fragile")
                    .verified(true),
            )
            .unwrap()
            .doc
            .unwrap();
        path = hub.workspace().join("knowledge").join(format!(
            "{}.json",
            agfm_core::util::hashed_stem(&doc.doc_id, "doc")
        ));
        hub.close().unwrap();
    }
    let damaged = b"{not valid knowledge json".to_vec();
    fs::write(&path, &damaged).unwrap();

    let mut hub = open_hub(&dir);
    assert!(hub.get_knowledge("fragile").is_none());
    let report = hub.doctor().unwrap();
    assert!(!report.healthy);
    assert!(report.issues.iter().any(|issue| issue.layer == "knowledge"));

    let error = hub
        .remember(
            RememberRequest::new("试图覆盖损坏文件", "lore")
                .doc_id("fragile")
                .verified(true)
                .confirm(true),
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::Corrupt(_)), "{error:?}");
    assert_eq!(
        fs::read(&path).unwrap(),
        damaged,
        "拒绝覆盖时损坏文件必须原样保留供取证"
    );
    assert!(hub.list_knowledge(None).is_empty());

    // 一个损坏文件不应阻塞其它新知识。
    let healthy = hub
        .remember(RememberRequest::new("不相关的新知识", "lore").doc_id("healthy"))
        .unwrap();
    assert_eq!(healthy.status, RememberStatus::Created);
    assert!(hub.get_knowledge("healthy").is_some());

    // 显式 clear_all 才清掉损坏文件并解除写保护；随后同 ID 可以重新建立正常文档。
    let removed = hub.clear_all().unwrap();
    assert!(removed >= 2, "应计入损坏文件与正常知识文件");
    assert!(!path.exists());
    let rebuilt = hub
        .remember(RememberRequest::new("重建后的正常知识点", "lore").doc_id("fragile"))
        .unwrap();
    assert_eq!(rebuilt.status, RememberStatus::Created);
    assert_eq!(
        hub.get_knowledge("fragile").unwrap().text,
        "重建后的正常知识点"
    );
    assert!(hub.doctor().unwrap().healthy);
}

const COLLIDING_ID_A: &str = "p___///__/_////_/////////////////q";
const COLLIDING_ID_B: &str = "p__//_/___//_///_////////////////q";

#[test]
fn hash_collisions_are_rejected_instead_of_overwriting_knowledge_or_behavior() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let first = hub
        .remember(RememberRequest::new("first document", "one").doc_id(COLLIDING_ID_A))
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(first.doc_id, COLLIDING_ID_A);
    let collision = hub
        .remember(RememberRequest::new("second document", "two").doc_id(COLLIDING_ID_B))
        .unwrap_err();
    assert!(matches!(collision, MemoryError::Corrupt(_)));
    assert!(hub.get_knowledge(COLLIDING_ID_B).is_none());
    assert_eq!(hub.get_knowledge(COLLIDING_ID_A).unwrap().text, first.text);

    hub.register_behavior(
        COLLIDING_ID_A,
        "first pattern",
        "ok",
        BehaviorStatus::InProgress,
    )
    .unwrap();
    let collision = hub
        .register_behavior(
            COLLIDING_ID_B,
            "second pattern",
            "bad",
            BehaviorStatus::InProgress,
        )
        .unwrap_err();
    assert!(
        matches!(collision, MemoryError::Corrupt(_)),
        "{collision:?}"
    );
    assert!(hub.get_behavior(COLLIDING_ID_B).is_none());

    hub.close().unwrap();
    drop(hub);
    let reopened = open_hub(&dir);
    assert_eq!(reopened.list_knowledge(None).len(), 1);
    assert_eq!(
        reopened.get_knowledge(COLLIDING_ID_A).unwrap().text,
        first.text
    );
    assert_eq!(
        reopened.get_behavior(COLLIDING_ID_A).unwrap().pattern,
        "first pattern"
    );
    assert_eq!(reopened.get_behavior(COLLIDING_ID_B), None);
    assert!(reopened.doctor().unwrap().healthy);
}

#[test]
fn confirmed_overwrite_can_replace_its_own_external_vector_dimension() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(
        RememberRequest::new("A vector fact", "lore")
            .doc_id("v")
            .vector(vec![1.0, 0.0]),
    )
    .unwrap();
    let updated = hub
        .remember(
            RememberRequest::new("A vector fact, revised", "lore")
                .doc_id("v")
                .vector(vec![1.0, 0.0, 0.0])
                .confirm(true),
        )
        .unwrap();
    assert_eq!(updated.status, RememberStatus::Updated);
    assert_eq!(updated.doc.unwrap().vector.unwrap().len(), 3);
    assert!(matches!(
        hub.remember(RememberRequest::new("A different fact", "lore").vector(vec![1.0, 0.0])),
        Err(MemoryError::InvalidInput(_))
    ));
}

#[test]
fn search_validates_all_options_even_for_empty_queries_and_bm25() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(RememberRequest::new("alpha semantic fact", "facts").vector(vec![1.0, 0.0]))
        .unwrap();
    for options in [
        SearchOptions::default().top_k(0),
        SearchOptions::default().query_vector(vec![]),
    ] {
        assert!(
            matches!(
                hub.search("   ", &options),
                Err(MemoryError::InvalidInput(_))
            ),
            "空查询也必须先校验选项"
        );
    }
    assert!(matches!(
        hub.search(
            "alpha",
            &SearchOptions::default()
                .mode(SearchMode::Bm25)
                .query_vector(vec![1.0, 0.0, 0.0]),
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    // 空查询 + 合法选项仍返回空。
    assert!(hub
        .search("   ", &SearchOptions::default())
        .unwrap()
        .is_empty());
}

#[test]
fn oversized_restored_context_is_trimmed_on_next_add_and_invariants_hold() {
    let dir = temp_workspace();
    {
        let mut hub =
            MemoryHub::with_config(Config::new(dir.path()).with_context_max_tokens(2000)).unwrap();
        assert!(hub
            .add_to_context(&"oversized critical detail ".repeat(200), "test")
            .unwrap());
    }
    let mut hub =
        MemoryHub::with_config(Config::new(dir.path()).with_context_max_tokens(10)).unwrap();
    assert!(hub.context_info().current_tokens > hub.context_info().max_tokens);
    // 下一次 add 先按当前上限规范化旧窗口，再写入；最终严格守住上界。
    let _admitted = hub.add_to_context("tiny low item", "new").unwrap();
    let info = hub.context_info();
    assert!(info.current_tokens <= info.max_tokens, "{info:?}");
    assert_eq!(info.entry_count, 1);
    assert!(info.current_tokens > 0);
    hub.close().unwrap();
    drop(hub);
    let reopened =
        MemoryHub::with_config(Config::new(dir.path()).with_context_max_tokens(10)).unwrap();
    assert!(reopened.context_info().current_tokens <= reopened.context_info().max_tokens);
}

#[test]
fn confirmed_overwrite_preserves_and_merges_evidence() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let first = hub
        .remember(
            RememberRequest::new("初始事实", "facts")
                .doc_id("ev")
                .evidence(Evidence::new("episode", "ep_one")),
        )
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(first.evidence.len(), 1);

    let updated = hub
        .remember(
            RememberRequest::new("改写后的事实", "facts")
                .doc_id("ev")
                .evidence(Evidence::new("episode", "ep_two"))
                .confirm(true),
        )
        .unwrap();
    assert_eq!(updated.status, RememberStatus::Updated);
    let doc = updated.doc.unwrap();
    let refs: Vec<&str> = doc
        .evidence
        .iter()
        .filter(|evidence| evidence.kind == "episode")
        .map(|evidence| evidence.reference.as_str())
        .collect();
    assert_eq!(refs, vec!["ep_one", "ep_two"]);
    // 重复证据不重复追加。
    let updated_again = hub
        .remember(
            RememberRequest::new("再改写一次的事实", "facts")
                .doc_id("ev")
                .evidence(Evidence::new("episode", "ep_two"))
                .confirm(true),
        )
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(
        updated_again
            .evidence
            .iter()
            .filter(|evidence| evidence.reference == "ep_two")
            .count(),
        1
    );
    // 显式 metadata 更新仍然可以清空证据。
    let cleared = hub
        .update_knowledge_metadata("ev", agfm_core::KnowledgeUpdate::new().evidence(Vec::new()))
        .unwrap();
    assert!(cleared.evidence.is_empty());
}

#[test]
fn duplicate_knowledge_and_behavior_files_fail_closed_and_doctor_reports_binding_problems() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let knowledge = hub
        .remember(RememberRequest::new("bound knowledge", "lore").doc_id("bound"))
        .unwrap()
        .doc
        .unwrap();
    hub.register_behavior(
        "bound_behavior",
        "pattern",
        "description",
        BehaviorStatus::InProgress,
    )
    .unwrap();
    hub.close().unwrap();
    drop(hub);

    let knowledge_file = dir.path().join("knowledge").join(format!(
        "{}.json",
        agfm_core::util::hashed_stem(&knowledge.doc_id, "doc")
    ));
    fs::copy(
        &knowledge_file,
        dir.path().join("knowledge").join("backup.json"),
    )
    .unwrap();
    let behavior_file = dir.path().join("workflow").join("behaviors").join(format!(
        "{}.json",
        agfm_core::util::hashed_stem("bound_behavior", "behavior")
    ));
    fs::copy(
        &behavior_file,
        dir.path()
            .join("workflow")
            .join("behaviors")
            .join("zz_copy.json"),
    )
    .unwrap();

    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(!report.healthy);
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "knowledge" && issue.message.contains("不匹配")));
    assert!(report.issues.iter().any(|issue| {
        issue.layer == "behaviors"
            && (issue.message.contains("不匹配") || issue.message.contains("重复"))
    }));

    let mut hub = open_hub(&dir);
    // 知识保留先读到的那份绑定文件；副本受保护、不会被覆盖。
    assert_eq!(hub.get_knowledge(&knowledge.doc_id), Some(&knowledge));
    // 行为遇到重复 ID 整组失败关闭：不挑选某一份，也不允许覆盖写回。
    assert!(hub.get_behavior("bound_behavior").is_none());
    assert!(matches!(
        hub.register_behavior(
            "bound_behavior",
            "new pattern",
            "new description",
            BehaviorStatus::InProgress,
        ),
        Err(MemoryError::Corrupt(_))
    ));
    assert!(!hub.doctor().unwrap().healthy);
}

#[test]
fn doctor_reports_interrupted_transaction_directories_as_unhealthy() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(RememberRequest::new("healthy base", "lore"))
        .unwrap();
    hub.close().unwrap();
    drop(hub);
    let tx = dir.path().join(".agfm-clear-tx").join("tx_pending");
    fs::create_dir_all(&tx).unwrap();
    fs::write(
        tx.join("manifest.json"),
        br#"{"format":"agfm-clear-transaction","version":1,"state":"preparing","entries":[],"created_at":"2020-01-01T00:00:00Z"}"#,
    )
    .unwrap();
    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(!report.healthy);
    let issue = report
        .issues
        .iter()
        .find(|issue| issue.layer == "transactions")
        .unwrap();
    assert!(issue.message.contains("preparing"));
    assert!(issue.age_seconds.unwrap() >= 3600);
    assert!(issue.stale);
    let below_threshold =
        agfm_core::diagnose_workspace_with_transaction_alert_after(dir.path(), u64::MAX);
    let issue = below_threshold
        .issues
        .iter()
        .find(|issue| issue.layer == "transactions")
        .unwrap();
    assert!(!issue.stale);
    // 重新打开会完成恢复并清理事务目录；之后体检恢复健康。
    let reopened = open_hub(&dir);
    assert!(reopened.doctor().unwrap().healthy);
    assert!(!dir.path().join(".agfm-clear-tx").exists());
}

#[test]
fn read_only_lock_file_does_not_block_read_only_doctor() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(RememberRequest::new("readable knowledge", "lore"))
        .unwrap();
    hub.close().unwrap();
    drop(hub);
    let lock = dir.path().join(".agfm.lock");
    let original_permissions = fs::metadata(&lock).unwrap().permissions();
    let mut permissions = original_permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&lock, permissions).unwrap();
    let report = agfm_core::diagnose_workspace(dir.path());
    fs::set_permissions(&lock, original_permissions).unwrap();
    assert!(
        report.healthy,
        "read-only doctor unexpected issues: {:?}",
        report.issues
    );
}

#[test]
fn long_snapshot_names_and_explicit_ids_persist_with_bounded_file_names() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let long = "a".repeat(250);

    let snapshot = hub
        .create_snapshot(&long, Some(json!({"ok": true})), false, None)
        .unwrap();
    assert!(snapshot.file_path.exists());
    assert!(
        snapshot
            .file_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .len()
            <= 255
    );
    assert_eq!(
        hub.load_snapshot(&long).unwrap().unwrap().snapshot_id,
        snapshot.snapshot_id
    );

    let doc_id = "d".repeat(250);
    hub.remember(RememberRequest::new("long id knowledge", "lore").doc_id(&doc_id))
        .unwrap();
    assert!(hub.get_knowledge(&doc_id).is_some());

    let behavior_id = "b".repeat(250);
    hub.register_behavior(
        &behavior_id,
        "pattern",
        "description",
        BehaviorStatus::InProgress,
    )
    .unwrap();
    assert!(hub.get_behavior(&behavior_id).is_some());

    for layer in ["knowledge", "workflow/behaviors"] {
        for entry in fs::read_dir(hub.workspace().join(layer)).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(
                name.len() <= 255,
                "{} 的组件过长: {name}",
                entry.path().display()
            );
        }
    }
    hub.close().unwrap();
    drop(hub);
    let reopened = open_hub(&dir);
    assert!(reopened.get_knowledge(&doc_id).is_some());
    assert!(reopened.get_behavior(&behavior_id).is_some());
    assert!(reopened.load_snapshot(&long).unwrap().is_some());
}

fn rewrite_snapshot(meta: &SnapshotMeta, new_id: &str, timestamp: &str) {
    let mut value: Value = serde_json::from_slice(&fs::read(&meta.file_path).unwrap()).unwrap();
    value["snapshot_id"] = json!(new_id);
    value["timestamp"] = json!(timestamp);
    let next = meta
        .file_path
        .parent()
        .unwrap()
        .join(format!("{new_id}.json"));
    fs::write(&next, serde_json::to_vec(&value).unwrap()).unwrap();
    if next != meta.file_path {
        fs::remove_file(&meta.file_path).unwrap();
    }
}

#[test]
fn snapshot_prefix_and_list_rank_absolute_time_before_name_conflict_ordinal() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let a = hub
        .create_snapshot("snap-a", Some(json!({"which": "A"})), false, None)
        .unwrap();
    let b = hub
        .create_snapshot("snap-b", Some(json!({"which": "B"})), false, None)
        .unwrap();
    let a_id = "snap-a_20261219_120000";
    let b_id = "snap-b_20261219_120000_2";
    // A 的实际时刻更晚（.900 > .100），但 B 的 ID 带名称冲突序号 _2。
    rewrite_snapshot(&a, a_id, "2026-12-19T12:00:00.900+00:00");
    rewrite_snapshot(&b, b_id, "2026-12-19T12:00:00.100+00:00");

    let listed = hub.list_snapshots().unwrap();
    assert_eq!(
        listed
            .iter()
            .map(|meta| meta.snapshot_id.as_str())
            .collect::<Vec<_>>(),
        vec![b_id, a_id],
        "从旧到新必须按实际时刻：较早的 B 在前，较晚的 A 在后"
    );
    assert_eq!(
        hub.load_snapshot("snap-").unwrap().unwrap().state["which"],
        "A",
        "ID 前缀取最新必须选中毫秒更晚的 A，而不是带 _2 的 B"
    );
}

#[test]
fn moving_category_cannot_bypass_similarity_gate() {
    let dir = temp_workspace();
    let mut hub =
        MemoryHub::with_config(Config::new(dir.path()).with_conflict_threshold(0.5)).unwrap();
    hub.remember(
        RememberRequest::new("The key is in the east tower", "lore")
            .doc_id("east")
            .verified(true),
    )
    .unwrap();
    let west = hub
        .remember(
            RememberRequest::new("The key is in the west tower", "other")
                .doc_id("west")
                .verified(true),
        )
        .unwrap()
        .doc
        .unwrap();
    // 把 west 从 other 移进 lore：与 east 高度相似，不能绕过相似冲突闸门。
    let err = hub
        .update_knowledge_metadata("west", agfm_core::KnowledgeUpdate::new().category("lore"))
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)), "{err:?}");
    assert_eq!(hub.get_knowledge("west"), Some(&west));
    assert_eq!(west.category, "other");
    assert_eq!(west.revision, 1);

    // 没有相似的分类可以正常移动。
    hub.remember(RememberRequest::new("Totally unrelated note", "other"))
        .unwrap();
    let moved = hub
        .remember(RememberRequest::new("A fresh lore line", "misc").doc_id("misc1"))
        .unwrap()
        .doc
        .unwrap();
    let updated = hub
        .update_knowledge_metadata("misc1", agfm_core::KnowledgeUpdate::new().category("lore"))
        .unwrap();
    assert_eq!(updated.category, "lore");
    assert_eq!(updated.revision, 2);
    assert_eq!(hub.get_knowledge(&moved.doc_id).unwrap().category, "lore");

    // 跨命名空间的相似条目不影响分类移动：default 的 east 与 alpha 内的移动互不干扰。
    hub.create_namespace("alpha").unwrap();
    let west_alpha = hub
        .remember(
            RememberRequest::new("The key is in the west tower", "other")
                .namespace("alpha")
                .doc_id("west_alpha")
                .verified(true),
        )
        .unwrap()
        .doc
        .unwrap();
    let moved_alpha = hub
        .update_knowledge_metadata(
            "west_alpha",
            agfm_core::KnowledgeUpdate::new().category("lore"),
        )
        .unwrap();
    assert_eq!(moved_alpha.category, "lore");
    assert_ne!(west_alpha.category, "lore");
}
