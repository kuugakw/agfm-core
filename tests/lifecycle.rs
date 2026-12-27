//! 生命周期与回收（0.3）：重要度、锚点衰减、显式 TTL、软归档、强化 / 复活、命名空间记账。

mod common;

use std::fs;

use agfm_core::{
    AccessAuditKind, AccessRight, Evidence, GrantRequest, KnowledgeUpdate, LifecycleArchiveReason,
    LifecyclePolicy, LifecycleStatus, MemoryError, MemoryHub, RememberRequest, RememberStatus,
    SearchOptions,
};
use common::{open_hub, temp_workspace};
use serde_json::Value;

fn add(hub: &mut MemoryHub, doc_id: &str, text: &str) -> agfm_core::KnowledgeDoc {
    hub.remember(RememberRequest::new(text, "lore").doc_id(doc_id))
        .unwrap()
        .doc
        .unwrap()
}

#[test]
fn legacy_documents_and_schema_default_to_active_lifecycle() {
    let dir = temp_workspace();
    let path;
    {
        let mut hub = open_hub(&dir);
        let doc = hub
            .remember(RememberRequest::new("旧文档", "lore").doc_id("legacy"))
            .unwrap()
            .doc
            .unwrap();
        path = hub.workspace().join("knowledge").join(format!(
            "{}.json",
            agfm_core::util::hashed_stem(&doc.doc_id, "doc")
        ));
        hub.close().unwrap();
    }
    // 模拟 0.2.x 的磁盘载荷：没有生命周期字段，meta 是 schema 2。
    let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for key in [
        "importance",
        "pinned",
        "status",
        "reinforcement_count",
        "last_reinforced_at",
        "ttl",
    ] {
        value.as_object_mut().unwrap().remove(key);
    }
    fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let meta_path = dir.path().join("meta.json");
    let mut meta: Value = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();
    meta["schema_version"] = serde_json::json!(2);
    fs::write(&meta_path, serde_json::to_vec_pretty(&meta).unwrap()).unwrap();

    let mut hub = open_hub(&dir);
    assert_eq!(agfm_core::SCHEMA_VERSION, 5);
    let doc = hub.get_knowledge("legacy").unwrap();
    assert_eq!(doc.importance, 3);
    assert_eq!(doc.status, LifecycleStatus::Active);
    assert!(!doc.pinned);
    assert_eq!(doc.reinforcement_count, 0);
    assert_eq!(doc.last_reinforced_at, None);
    assert_eq!(doc.ttl, None);
    let meta: Value = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();
    assert_eq!(
        meta["schema_version"],
        serde_json::json!(agfm_core::SCHEMA_VERSION),
        "打开旧 workspace 后 meta 应升到当前 schema，阻止旧二进制写回丢字段"
    );
    // 没有锚点的旧文档不会因衰减被归档。
    let report = hub
        .sweep_lifecycle(i64::MAX, &LifecyclePolicy::new(1), false)
        .unwrap();
    assert!(report.archived.is_empty());
    assert_eq!(report.active, 1);
}

#[test]
fn remember_and_update_validate_lifecycle_fields() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    for request in [
        RememberRequest::new("bad importance low", "lore").importance(0),
        RememberRequest::new("bad importance high", "lore").importance(6),
        RememberRequest::new("bad ttl zero", "lore").ttl(0),
        RememberRequest::new("bad ttl negative", "lore").ttl(-5),
    ] {
        let err = hub.remember(request).unwrap_err();
        assert!(matches!(err, MemoryError::InvalidInput(_)), "{err:?}");
    }
    assert!(hub.list_knowledge(None).is_empty());

    let doc = hub
        .remember(
            RememberRequest::new("受保护的重要事实", "lore")
                .doc_id("life")
                .importance(5)
                .pinned(true)
                .ttl(100)
                .last_reinforced_at(10),
        )
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(doc.importance, 5);
    assert!(doc.pinned);
    assert_eq!(doc.status, LifecycleStatus::Active);
    assert_eq!(doc.reinforcement_count, 0);
    assert_eq!(doc.ttl, Some(100));
    assert_eq!(doc.last_reinforced_at, Some(10));

    for update in [
        KnowledgeUpdate::new().importance(0),
        KnowledgeUpdate::new().importance(6),
        KnowledgeUpdate::new().ttl(0),
        KnowledgeUpdate::new().ttl(-1),
    ] {
        let err = hub.update_knowledge_metadata("life", update).unwrap_err();
        assert!(matches!(err, MemoryError::InvalidInput(_)), "{err:?}");
    }
    let unchanged = hub.get_knowledge("life").unwrap();
    assert_eq!((unchanged.importance, unchanged.ttl), (5, Some(100)));
    assert_eq!(unchanged.revision, 1);

    for policy in [
        LifecyclePolicy::new(0),
        LifecyclePolicy::new(-1),
        LifecyclePolicy::new(1).archive_at_or_below(6),
    ] {
        let err = hub.sweep_lifecycle(0, &policy, true).unwrap_err();
        assert!(matches!(err, MemoryError::InvalidInput(_)), "{err:?}");
    }
    assert_eq!(hub.get_knowledge("life").unwrap().revision, 1);
}

#[test]
fn decay_sweep_previews_then_archives_without_deleting() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let doc = hub
        .remember(
            RememberRequest::new("待衰减的知识", "lore")
                .doc_id("decay")
                .importance(2)
                .last_reinforced_at(0),
        )
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(doc.effective_importance_at(0, 10), 2);
    assert_eq!(doc.effective_importance_at(9, 10), 2);
    assert_eq!(doc.effective_importance_at(10, 10), 1);
    assert_eq!(doc.effective_importance_at(50, 10), 1);

    let policy = LifecyclePolicy::new(10); // 默认 archive_at_or_below = 1
                                           // 阈值之前不归档。
    let early = hub.sweep_lifecycle(9, &policy, true).unwrap();
    assert!(early.archived.is_empty());
    assert_eq!(early.active, 1);
    assert_eq!(early.archived_total, 0);

    // 预览：只出报告，不改任何东西。
    let preview = hub.sweep_lifecycle(10, &policy, false).unwrap();
    assert!(!preview.applied);
    assert_eq!(preview.archived.len(), 1);
    let item = &preview.archived[0];
    assert_eq!(item.doc_id, "decay");
    assert_eq!(item.namespace, "default");
    assert_eq!(item.reason, LifecycleArchiveReason::Decayed);
    assert_eq!(item.effective_importance, 1);
    assert_eq!(item.decay_steps, 1);
    assert_eq!(preview.active, 0);
    assert_eq!(preview.archived_total, 1);
    let after_preview = hub.get_knowledge("decay").unwrap().clone();
    assert_eq!(after_preview.status, LifecycleStatus::Active);
    assert_eq!(after_preview.revision, 1);
    assert!(!hub
        .search("待衰减", &SearchOptions::default())
        .unwrap()
        .is_empty());

    // 应用：软归档，不删除文件、不改正文与原重要度。
    let applied = hub.sweep_lifecycle(10, &policy, true).unwrap();
    assert!(applied.applied);
    assert_eq!(applied.archived, preview.archived);
    assert_eq!(applied.active, 0);
    assert_eq!(applied.archived_total, 1);
    let archived = hub.get_knowledge("decay").unwrap();
    assert_eq!(archived.status, LifecycleStatus::Archived);
    assert_eq!(archived.revision, 2);
    assert_eq!(archived.importance, 2, "原始 importance 字段不被有效值覆盖");
    assert_eq!(archived.text, "待衰减的知识");
    let change = archived.changes.last().unwrap();
    assert_eq!(change.reason, "lifecycle_decayed");
    assert!(change.previous_text.is_none());
    let path = hub.workspace().join("knowledge").join(format!(
        "{}.json",
        agfm_core::util::hashed_stem("decay", "doc")
    ));
    let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["text"], "待衰减的知识");
    assert_eq!(raw["status"], "archived");

    // 默认检索跳过；include_archived(true) 可查；get / list 仍可查看全文。
    assert!(hub
        .search("待衰减", &SearchOptions::default())
        .unwrap()
        .is_empty());
    let hits = hub
        .search("待衰减", &SearchOptions::default().include_archived(true))
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].status, LifecycleStatus::Archived);
    assert_eq!(hits[0].importance, 2);
    assert_eq!(
        hub.get_knowledge("decay").unwrap().status,
        LifecycleStatus::Archived
    );
    assert_eq!(hub.list_knowledge(None).len(), 1);

    // 重复 apply 幂等：已归档的不再进入报告。
    let again = hub.sweep_lifecycle(100, &policy, true).unwrap();
    assert!(again.archived.is_empty());
    assert_eq!(again.active, 0);
    assert_eq!(again.archived_total, 1);
    assert_eq!(hub.get_knowledge("decay").unwrap().revision, 2);

    // 重开后状态与检索行为保持。
    hub.close().unwrap();
    drop(hub);
    let hub = open_hub(&dir);
    assert_eq!(
        hub.get_knowledge("decay").unwrap().status,
        LifecycleStatus::Archived
    );
    assert!(hub
        .search("待衰减", &SearchOptions::default())
        .unwrap()
        .is_empty());
    assert_eq!(
        hub.search("待衰减", &SearchOptions::default().include_archived(true))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn archive_threshold_is_configurable_and_zero_disables_decay_archiving() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    for (id, text, importance) in [
        ("high", "permanent mountain record", 5u8),
        ("low", "ephemeral valley rumor", 2u8),
    ] {
        let result = hub
            .remember(
                RememberRequest::new(text, "lore")
                    .doc_id(id)
                    .importance(importance)
                    .last_reinforced_at(0),
            )
            .unwrap();
        assert_eq!(result.status, RememberStatus::Created);
    }
    let threshold_two = LifecyclePolicy::new(10).archive_at_or_below(2);
    let preview = hub.sweep_lifecycle(20, &threshold_two, false).unwrap();
    let ids: Vec<&str> = preview.archived.iter().map(|i| i.doc_id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["low"],
        "steps=2：high 5→3 仍高于阈值；low 2→1 触达阈值"
    );
    assert_eq!(preview.archived[0].effective_importance, 1);
    assert_eq!(preview.archived[0].decay_steps, 2);
    assert_eq!(preview.active, 1);

    let disabled = LifecyclePolicy::new(10).archive_at_or_below(0);
    let none = hub.sweep_lifecycle(20, &disabled, true).unwrap();
    assert!(none.archived.is_empty());
    assert_eq!(none.active, 2);

    let applied = hub.sweep_lifecycle(20, &threshold_two, true).unwrap();
    assert_eq!(applied.archived.len(), 1);
    assert_eq!(
        hub.get_knowledge("high").unwrap().status,
        LifecycleStatus::Active
    );
    assert_eq!(
        hub.get_knowledge("low").unwrap().status,
        LifecycleStatus::Archived
    );
}

#[test]
fn pinned_skips_automatic_archive_but_allows_manual_archive_and_revive() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(
        RememberRequest::new("固定知识", "lore")
            .doc_id("pin")
            .importance(1)
            .pinned(true)
            .ttl(5)
            .last_reinforced_at(0),
    )
    .unwrap();
    let report = hub
        .sweep_lifecycle(10_000, &LifecyclePolicy::new(1), true)
        .unwrap();
    assert!(report.archived.is_empty());
    assert_eq!(report.skipped_pinned, 1);
    assert_eq!(report.active, 1);
    assert_eq!(report.archived_total, 0);
    assert_eq!(
        hub.get_knowledge("pin").unwrap().status,
        LifecycleStatus::Active
    );

    // 手动 archive 是显式操作，对 pinned 也生效。
    let manual = hub
        .update_knowledge_metadata("pin", KnowledgeUpdate::new().archive())
        .unwrap();
    assert_eq!(manual.status, LifecycleStatus::Archived);
    assert!(manual.pinned);
    assert_eq!(manual.changes.last().unwrap().reason, "metadata_updated");

    // 强化会复活、提升重要度并保留 pinned。
    let revived = hub.reinforce_knowledge("pin", 10_001).unwrap();
    assert_eq!(revived.status, LifecycleStatus::Active);
    assert_eq!(revived.importance, 2);
    assert!(revived.pinned);
    assert_eq!(revived.reinforcement_count, 1);
    assert_eq!(revived.last_reinforced_at, Some(10_001));

    // 仍然 pinned：自动 sweep 继续跳过。
    let report = hub
        .sweep_lifecycle(1_000_000, &LifecyclePolicy::new(1), true)
        .unwrap();
    assert!(report.archived.is_empty());
    assert_eq!(report.skipped_pinned, 1);
    assert_eq!(
        hub.get_knowledge("pin").unwrap().status,
        LifecycleStatus::Active
    );
}

#[test]
fn ttl_expires_soft_archives_and_reinforce_renews_it() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(
        RememberRequest::new("带 TTL 的缓存结论", "cache")
            .doc_id("ttl")
            .importance(5)
            .ttl(100)
            .last_reinforced_at(30),
    )
    .unwrap();
    // stale_after 很大：这个测试里只有 TTL 能触发归档。
    let policy = LifecyclePolicy::new(1_000_000);
    assert!(hub
        .sweep_lifecycle(129, &policy, true)
        .unwrap()
        .archived
        .is_empty());
    let preview = hub.sweep_lifecycle(130, &policy, false).unwrap();
    assert_eq!(preview.archived.len(), 1);
    assert_eq!(
        preview.archived[0].reason,
        LifecycleArchiveReason::TtlExpired
    );
    assert_eq!(preview.archived[0].effective_importance, 5);
    assert_eq!(preview.archived[0].decay_steps, 0);

    let applied = hub.sweep_lifecycle(130, &policy, true).unwrap();
    assert_eq!(applied.archived.len(), 1);
    {
        let doc = hub.get_knowledge("ttl").unwrap();
        assert_eq!(doc.status, LifecycleStatus::Archived);
        assert_eq!(doc.ttl, Some(100));
        assert_eq!(doc.last_reinforced_at, Some(30));
        assert_eq!(doc.changes.last().unwrap().reason, "lifecycle_expired");
    }

    // archive_expired(false) 时不因 TTL 归档。
    let revived = hub.reinforce_knowledge("ttl", 130).unwrap();
    assert_eq!(revived.status, LifecycleStatus::Active);
    assert_eq!(revived.last_reinforced_at, Some(130));
    assert_eq!(revived.importance, 5, "已是最高重要度，保持 5");
    let no_expire = LifecyclePolicy::new(1_000_000).archive_expired(false);
    assert!(hub
        .sweep_lifecycle(230, &no_expire, true)
        .unwrap()
        .archived
        .is_empty());
    assert_eq!(
        hub.get_knowledge("ttl").unwrap().status,
        LifecycleStatus::Active
    );

    // 强化刷新了锚点（续期）：从 130 起再过 100 才到期。
    let expired = hub.sweep_lifecycle(230, &policy, true).unwrap();
    assert_eq!(expired.archived.len(), 1);
    assert_eq!(
        expired.archived[0].reason,
        LifecycleArchiveReason::TtlExpired
    );

    // 只有 ttl、没有锚点的文档不计算到期；一次 reinforce 才建立锚点。
    hub.remember(
        RememberRequest::new("无锚点的 TTL", "cache")
            .doc_id("noanchor")
            .ttl(5),
    )
    .unwrap();
    let report = hub.sweep_lifecycle(1_000_000_000, &policy, true).unwrap();
    assert!(report.archived.iter().all(|item| item.doc_id != "noanchor"));
    let anchored = hub.reinforce_knowledge("noanchor", 100).unwrap();
    assert_eq!(anchored.last_reinforced_at, Some(100));
    assert_eq!(anchored.ttl, Some(5));
    assert_eq!(anchored.importance, 4);
    assert!(hub.get_knowledge("noanchor").unwrap().ttl_expired_at(105));
    assert!(!hub.get_knowledge("noanchor").unwrap().ttl_expired_at(104));
}

#[test]
fn reinforce_increments_caps_and_rejects_backwards_time() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let doc = hub
        .remember(
            RememberRequest::new("可强化知识", "lore")
                .doc_id("r")
                .importance(3),
        )
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(doc.last_reinforced_at, None);

    let first = hub.reinforce_knowledge("r", 100).unwrap();
    assert_eq!(first.importance, 4);
    assert_eq!(first.reinforcement_count, 1);
    assert_eq!(first.last_reinforced_at, Some(100));
    assert_eq!(first.status, LifecycleStatus::Active);
    assert_eq!(first.revision, 2);
    assert_eq!(first.changes.last().unwrap().reason, "reinforced");
    assert!(first.changes.last().unwrap().previous_text.is_none());

    let err = hub.reinforce_knowledge("r", 99).unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)), "{err:?}");
    assert_eq!(hub.get_knowledge("r").unwrap().revision, 2);

    let same_time = hub.reinforce_knowledge("r", 100).unwrap();
    assert_eq!(same_time.importance, 5);
    assert_eq!(same_time.reinforcement_count, 2);

    let capped = hub.reinforce_knowledge("r", 200).unwrap();
    assert_eq!(capped.importance, 5, "重要度封顶 5");
    assert_eq!(capped.reinforcement_count, 3);
    assert_eq!(capped.last_reinforced_at, Some(200));
    assert_eq!(capped.revision, 4);

    assert!(matches!(
        hub.reinforce_knowledge("missing", 1),
        Err(MemoryError::NotFound(_))
    ));

    // 重开后强化历史仍在。
    hub.close().unwrap();
    drop(hub);
    let hub = open_hub(&dir);
    let doc = hub.get_knowledge("r").unwrap();
    assert_eq!(doc.importance, 5);
    assert_eq!(doc.reinforcement_count, 3);
    assert_eq!(doc.last_reinforced_at, Some(200));
}

#[test]
fn update_metadata_manages_lifecycle_fields() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    add(&mut hub, "m", "更新元数据的知识");
    let updated = hub
        .update_knowledge_metadata(
            "m",
            KnowledgeUpdate::new().importance(4).pinned(true).ttl(50),
        )
        .unwrap();
    assert_eq!(updated.importance, 4);
    assert!(updated.pinned);
    assert_eq!(updated.ttl, Some(50));
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.changes.last().unwrap().reason, "metadata_updated");

    let archived = hub
        .update_knowledge_metadata("m", KnowledgeUpdate::new().archive())
        .unwrap();
    assert_eq!(archived.status, LifecycleStatus::Archived);
    assert_eq!(archived.revision, 3);
    // 无实际变化不增加 revision。
    let same = hub
        .update_knowledge_metadata("m", KnowledgeUpdate::new().archive())
        .unwrap();
    assert_eq!(same.revision, 3);

    let active = hub
        .update_knowledge_metadata("m", KnowledgeUpdate::new().activate().clear_ttl())
        .unwrap();
    assert_eq!(active.status, LifecycleStatus::Active);
    assert_eq!(active.ttl, None);
    assert_eq!(active.revision, 4);
    assert!(active.pinned);

    let cleared = hub
        .update_knowledge_metadata("m", KnowledgeUpdate::new().importance(1).pinned(false))
        .unwrap();
    assert_eq!((cleared.importance, cleared.pinned), (1, false));
    assert!(
        hub.search("更新元数据", &SearchOptions::default())
            .unwrap()
            .len()
            == 1
    );
}

#[test]
fn sweep_report_includes_document_namespace() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.remember(
        RememberRequest::new("alpha 可衰减事实", "lore")
            .namespace("alpha")
            .doc_id("a_decay")
            .importance(1)
            .last_reinforced_at(0),
    )
    .unwrap();
    hub.remember(
        RememberRequest::new("default 可衰减事实", "lore")
            .doc_id("d_decay")
            .importance(1)
            .last_reinforced_at(0),
    )
    .unwrap();
    hub.remember(
        RememberRequest::new("alpha 永久事实", "lore")
            .namespace("alpha")
            .doc_id("a_keep")
            .importance(5)
            .last_reinforced_at(0),
    )
    .unwrap();

    let preview = hub
        .sweep_lifecycle(10, &LifecyclePolicy::new(10), false)
        .unwrap();
    let ids: Vec<&str> = preview.archived.iter().map(|i| i.doc_id.as_str()).collect();
    assert_eq!(ids, vec!["a_decay", "d_decay"]);
    assert_eq!(preview.archived[0].namespace, "alpha");
    assert_eq!(preview.archived[1].namespace, "default");
    assert_eq!(preview.active, 1);
    assert_eq!(preview.archived_total, 2);

    let applied = hub
        .sweep_lifecycle(10, &LifecyclePolicy::new(10), true)
        .unwrap();
    assert_eq!(applied.archived, preview.archived);
    assert_eq!(applied.active, 1);
    assert_eq!(applied.archived_total, 2);
    assert_eq!(
        hub.get_knowledge("a_keep").unwrap().status,
        LifecycleStatus::Active
    );
    assert_eq!(hub.get_knowledge("a_decay").unwrap().namespace, "alpha");
    assert_eq!(
        hub.get_knowledge("a_decay").unwrap().status,
        LifecycleStatus::Archived
    );
}

#[test]
fn session_reinforce_requires_write_in_the_document_namespace() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.remember(
        RememberRequest::new("alpha 文档", "lore")
            .namespace("alpha")
            .doc_id("alpha_doc")
            .importance(2),
    )
    .unwrap();
    hub.remember(
        RememberRequest::new("default 文档", "lore")
            .doc_id("default_doc")
            .importance(2),
    )
    .unwrap();
    let writer = hub
        .grant_capability(
            GrantRequest::new("alpha-writer")
                .right(AccessRight::Write)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&writer.token).unwrap();
        let updated = session.reinforce("alpha_doc", 50).unwrap();
        assert_eq!(updated.importance, 3);
        assert_eq!(updated.reinforcement_count, 1);
        assert_eq!(updated.last_reinforced_at, Some(50));
        // 令牌只被授予 alpha：不能给 default 的文档记使用反馈。
        let err = session.reinforce("default_doc", 50).unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
    }
    // 反馈只落在文档自身所在的命名空间：default 的文档完全未动。
    let default_doc = hub.get_knowledge("default_doc").unwrap();
    assert_eq!(default_doc.importance, 2);
    assert_eq!(default_doc.reinforcement_count, 0);
    assert_eq!(default_doc.last_reinforced_at, None);
    assert_eq!(hub.get_knowledge("alpha_doc").unwrap().revision, 2);

    let events = hub.access_audit().unwrap();
    assert!(events.iter().any(|event| {
        event.kind == AccessAuditKind::Denied
            && event.namespace.as_deref() == Some("default")
            && event.doc_id.as_deref() == Some("default_doc")
    }));

    // 只读令牌即使能读 alpha_doc 也不能强化。
    let reader = hub
        .grant_capability(
            GrantRequest::new("alpha-reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&reader.token).unwrap();
        let err = session.reinforce("alpha_doc", 60).unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
    }
    assert_eq!(hub.get_knowledge("alpha_doc").unwrap().revision, 2);
    assert_eq!(
        hub.get_knowledge("alpha_doc").unwrap().reinforcement_count,
        1
    );
}

#[test]
fn confirmed_overwrite_applies_request_lifecycle_and_revives_archived() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(
        RememberRequest::new("第一版", "lore")
            .doc_id("o")
            .importance(5)
            .pinned(true)
            .ttl(50)
            .last_reinforced_at(10)
            .evidence(Evidence::new("note", "e1")),
    )
    .unwrap();
    hub.update_knowledge_metadata("o", KnowledgeUpdate::new().archive())
        .unwrap();

    // remember 是完整写入请求：确认覆盖按本次请求的生命周期字段写回，并复活为 Active。
    let overwritten = hub
        .remember(
            RememberRequest::new("第二版", "lore")
                .doc_id("o")
                .confirm(true),
        )
        .unwrap();
    assert_eq!(overwritten.status, RememberStatus::Updated);
    let doc = overwritten.doc.unwrap();
    assert_eq!(doc.text, "第二版");
    assert_eq!(doc.importance, 3);
    assert!(!doc.pinned);
    assert_eq!(doc.ttl, None);
    assert_eq!(doc.last_reinforced_at, None);
    assert_eq!(doc.reinforcement_count, 0);
    assert_eq!(doc.status, LifecycleStatus::Active);
    assert_eq!(
        doc.evidence,
        vec![Evidence::new("note", "e1")],
        "证据仍按 0.2.1 语义合并保留"
    );
    assert_eq!(
        hub.search("第二版", &SearchOptions::default())
            .unwrap()
            .len(),
        1
    );

    let explicit = hub
        .remember(
            RememberRequest::new("第三版", "lore")
                .doc_id("o")
                .confirm(true)
                .importance(4)
                .pinned(true)
                .ttl(20)
                .last_reinforced_at(7),
        )
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(explicit.importance, 4);
    assert!(explicit.pinned);
    assert_eq!(explicit.ttl, Some(20));
    assert_eq!(explicit.last_reinforced_at, Some(7));

    // 同文 remember 仍是 Unchanged：不应用元数据，也不复活已归档文档（复活请用 reinforce）。
    hub.update_knowledge_metadata("o", KnowledgeUpdate::new().archive())
        .unwrap();
    let unchanged = hub
        .remember(RememberRequest::new("第三版", "lore").doc_id("o"))
        .unwrap();
    assert_eq!(unchanged.status, RememberStatus::Unchanged);
    assert_eq!(
        hub.get_knowledge("o").unwrap().status,
        LifecycleStatus::Archived
    );
}

#[test]
fn doctor_reports_out_of_range_lifecycle_fields_without_hiding_the_document() {
    let dir = temp_workspace();
    let path;
    {
        let mut hub = open_hub(&dir);
        add(&mut hub, "manually_edited", "手工改坏生命周期字段的知识");
        path = hub.workspace().join("knowledge").join(format!(
            "{}.json",
            agfm_core::util::hashed_stem("manually_edited", "doc")
        ));
        hub.close().unwrap();
    }
    let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["importance"] = serde_json::json!(9);
    value["ttl"] = serde_json::json!(0);
    fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();

    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(!report.healthy);
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "knowledge" && issue.message.contains("importance=9")));
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "knowledge" && issue.message.contains("ttl=0")));
    // 诊断只读：文档仍可加载、可见，不被隐藏或自动改写。
    let hub = open_hub(&dir);
    assert!(hub.get_knowledge("manually_edited").is_some());
    let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw["importance"], 9);
}
