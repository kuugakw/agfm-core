//! 访问控制（OS 方向保护域）：命名空间、能力令牌、受限会话与审计。

mod common;

use std::fs;

use agfm_core::{
    AccessAuditKind, AccessRight, BatchWrite, ConceptRequest, EpisodeRequest, EvidenceOptions,
    GrantRequest, MemoryError, RelationRequest, RememberRequest, RememberStatus, SearchMode,
    SearchOptions, SearchOutcome, DEFAULT_NAMESPACE, SCHEMA_VERSION,
};
use serde_json::{json, Value};

use common::{open_hub, temp_workspace};

fn remember_in(
    hub: &mut agfm_core::MemoryHub,
    namespace: &str,
    text: &str,
) -> agfm_core::KnowledgeDoc {
    hub.remember(
        RememberRequest::new(text, "facts")
            .namespace(namespace)
            .source("test")
            .verified(true),
    )
    .expect("remember")
    .doc
    .expect("written doc")
}

#[test]
fn default_namespace_exists_and_legacy_docs_belong_to_it() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);

    let namespaces = hub.list_namespaces();
    assert_eq!(namespaces.len(), 1);
    assert_eq!(namespaces[0].name, DEFAULT_NAMESPACE);
    assert_eq!(namespaces[0].docs, 0);

    let doc = hub
        .remember(RememberRequest::new("默认端口是 8080", "facts"))
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(doc.namespace, DEFAULT_NAMESPACE);

    let hits = hub.search("默认端口", &SearchOptions::default()).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].namespace, DEFAULT_NAMESPACE);

    let namespaces = hub.list_namespaces();
    assert_eq!(namespaces[0].docs, 1);
    // default 不可重复创建。
    assert!(matches!(
        hub.create_namespace(DEFAULT_NAMESPACE),
        Err(MemoryError::InvalidInput(_))
    ));
}

#[test]
fn namespace_creation_validates_names_and_persists() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);

    let alpha = hub.create_namespace("project_alpha").unwrap();
    assert_eq!(alpha.name, "project_alpha");
    assert_eq!(alpha.docs, 0);
    assert!(!alpha.created_at.is_empty());
    let dotted = hub.create_namespace("a.b-c_d").unwrap();
    assert_eq!(dotted.name, "a.b-c_d");

    assert!(matches!(
        hub.create_namespace("project_alpha"),
        Err(MemoryError::InvalidInput(_))
    ));

    for bad in [
        "",
        "Upper",
        "has space",
        "-lead",
        "a/b",
        "中文",
        &"x".repeat(65),
    ] {
        assert!(
            matches!(hub.create_namespace(bad), Err(MemoryError::InvalidInput(_))),
            "应拒绝非法命名空间名: {bad:?}"
        );
    }

    // 未注册的命名空间不能写入。
    assert!(matches!(
        hub.remember(RememberRequest::new("ghost", "facts").namespace("ghost")),
        Err(MemoryError::InvalidInput(_))
    ));
    // 已注册的可以写入，且不污染 default。
    let doc = remember_in(&mut hub, "project_alpha", "alpha 的端口是 7000");
    assert_eq!(doc.namespace, "project_alpha");
    assert_eq!(hub.list_knowledge(None).len(), 1);
    assert_eq!(
        hub.list_knowledge(Some("facts"))[0].namespace,
        "project_alpha"
    );

    drop(hub);
    let hub = open_hub(&dir);
    let names: Vec<String> = hub
        .list_namespaces()
        .into_iter()
        .map(|info| format!("{}:{}", info.name, info.docs))
        .collect();
    assert_eq!(
        names,
        vec![
            "a.b-c_d:0".to_string(),
            "default:0".to_string(),
            "project_alpha:1".to_string()
        ]
    );
}

#[test]
fn conflict_gate_is_scoped_to_namespace() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.create_namespace("beta").unwrap();

    let base = hub
        .remember(RememberRequest::new("项目默认端口是 8080", "facts"))
        .unwrap();
    assert_eq!(base.status, RememberStatus::Created);

    // 同样的正文在另一个命名空间里是独立条目，不返回 unchanged、不触发确认。
    let alpha = hub
        .remember(RememberRequest::new("项目默认端口是 8080", "facts").namespace("alpha"))
        .unwrap();
    assert_eq!(alpha.status, RememberStatus::Created);
    assert_eq!(alpha.doc.unwrap().namespace, "alpha");

    // 同一命名空间里的相似文本仍要确认。
    let blocked = hub
        .remember(RememberRequest::new("项目默认端口是 9090", "facts"))
        .unwrap();
    assert_eq!(blocked.status, RememberStatus::NeedsConfirmation);
    assert_eq!(
        blocked.conflict_reason,
        Some(agfm_core::ConflictReason::SimilarText)
    );

    // alpha 里没有相似条目，所以同样的文本在 alpha 里直接新建。
    let beta = hub
        .remember(RememberRequest::new("项目默认端口是 9090", "facts").namespace("beta"))
        .unwrap();
    assert_eq!(beta.status, RememberStatus::Created);

    // 再次相似写入 alpha（现在 alpha 里已有 8080 那条）需要确认。
    let blocked_alpha = hub
        .remember(RememberRequest::new("项目默认端口是 9090", "facts").namespace("alpha"))
        .unwrap();
    assert_eq!(blocked_alpha.status, RememberStatus::NeedsConfirmation);

    // doc_id 在整个 workspace 内唯一：跨命名空间复用必须报错，且不泄露正文。
    let explicit = hub
        .remember(
            RememberRequest::new("共享 ID 的 alpha 条目", "facts")
                .namespace("alpha")
                .doc_id("shared_id"),
        )
        .unwrap();
    assert_eq!(explicit.status, RememberStatus::Created);
    let collision = hub.remember(
        RememberRequest::new("尝试在 beta 复用同一个 ID", "facts")
            .namespace("beta")
            .doc_id("shared_id"),
    );
    match collision {
        Err(MemoryError::InvalidInput(message)) => {
            assert!(message.contains("其它命名空间"), "message={message}");
            assert!(!message.contains("共享 ID 的 alpha 条目"), "不能泄露正文");
        }
        other => panic!("expected InvalidInput, got {other:?}"),
    }
    // 同命名空间同 doc_id 不同正文仍是可确认的冲突。
    let same_scope = hub
        .remember(
            RememberRequest::new("改写 alpha 条目", "facts")
                .namespace("alpha")
                .doc_id("shared_id"),
        )
        .unwrap();
    assert_eq!(same_scope.status, RememberStatus::NeedsConfirmation);
    assert_eq!(same_scope.doc.unwrap().text, "共享 ID 的 alpha 条目");
}

#[test]
fn capabilities_are_scoped_by_namespace_and_right() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.create_namespace("beta").unwrap();

    let alpha_doc = remember_in(&mut hub, "alpha", "项目默认端口是 8080");
    let beta_doc = remember_in(&mut hub, "beta", "项目默认端口是 9090");

    let granted = hub
        .grant_capability(
            GrantRequest::new("agent:reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    assert_eq!(granted.capability.label, "agent:reader");
    assert!(granted.capability.active);
    assert_eq!(granted.capability.rights, vec![AccessRight::Read]);
    assert_eq!(granted.capability.namespaces, vec!["alpha".to_string()]);
    assert!(granted.token.starts_with("cap_"));
    assert!(granted.token.contains('.'));

    {
        let mut session = hub.session(&granted.token).unwrap();
        assert_eq!(session.label(), "agent:reader");
        assert_eq!(session.namespaces(), vec!["alpha".to_string()]);

        let outcome: SearchOutcome = session
            .search("默认端口", &SearchOptions::default().top_k(10))
            .unwrap();
        assert!(!outcome.hits.is_empty());
        assert!(outcome.hits.iter().all(|hit| hit.namespace == "alpha"));
        assert_eq!(
            outcome.hidden, 1,
            "beta 里本应命中的那条应只计入 hidden 数量"
        );
        let passages = session
            .search_passages(
                "默认端口",
                &SearchOptions::default().mode(SearchMode::Bm25),
                50,
                10,
            )
            .unwrap();
        assert!(!passages.is_empty());
        assert!(passages.iter().all(|hit| hit.namespace == "alpha"));
    }
    // host 全权检索能看到两个命名空间，且 hidden 恒为 0。
    let all = hub
        .search("默认端口", &SearchOptions::default().top_k(10))
        .unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().any(|hit| hit.namespace == "beta"));
    let filtered = hub
        .search("默认端口", &SearchOptions::default().namespace("beta"))
        .unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].namespace, "beta");

    let mut session = hub.session(&granted.token).unwrap();
    // 读得到 alpha，读不到 beta；不存在的 doc 仍是 None。
    let got = session.get(&alpha_doc.doc_id).unwrap().unwrap();
    assert_eq!(got.namespace, "alpha");
    assert!(matches!(
        session.get(&beta_doc.doc_id),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(session.get("no_such_doc").unwrap().is_none());

    let listed = session.list(None);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].doc_id, alpha_doc.doc_id);

    // 只读令牌不能写、不能改、不能删、不能确认。
    assert!(matches!(
        session.remember(RememberRequest::new("越权写入", "facts").namespace("alpha")),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.confirm(&alpha_doc.doc_id),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.remove(&alpha_doc.doc_id),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.update_metadata(
            &alpha_doc.doc_id,
            agfm_core::KnowledgeUpdate::new().tags(["x"]),
        ),
        Err(MemoryError::PermissionDenied(_))
    ));
    // 令牌未授权的命名空间即使传 namespace 过滤也拒绝。
    assert!(matches!(
        session.search("端口", &SearchOptions::default().namespace("beta")),
        Err(MemoryError::PermissionDenied(_))
    ));
    assert!(matches!(
        session.search_passages(
            "端口",
            &SearchOptions::default()
                .mode(SearchMode::Bm25)
                .namespace("beta"),
            50,
            10,
        ),
        Err(MemoryError::PermissionDenied(_))
    ));
    drop(session);
    // 越权后的磁盘状态没有变化。
    assert_eq!(hub.list_knowledge(None).len(), 2);
    assert!(!hub.list_knowledge(Some("facts")).is_empty());
    assert!(!hub
        .get_knowledge(&alpha_doc.doc_id)
        .unwrap()
        .tags
        .contains(&"x".to_string()));
}

#[test]
fn write_and_confirm_rights_are_separate_and_imply_read() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();

    let writer = hub
        .grant_capability(
            GrantRequest::new("agent:writer")
                .right(AccessRight::Write)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&writer.token).unwrap();
        // write 蕴含 read
        assert_eq!(session.list(None).len(), 0);
        let written = session
            .remember(RememberRequest::new("writer 写入的条目", "facts").namespace("alpha"))
            .unwrap();
        assert_eq!(written.status, RememberStatus::Created);
        let doc = written.doc.unwrap();
        assert_eq!(doc.namespace, "alpha");
        assert!(session
            .search("writer", &SearchOptions::default())
            .unwrap()
            .hits
            .iter()
            .any(|hit| hit.doc_id == doc.doc_id));
        // 没有 confirm 权利
        assert!(matches!(
            session.confirm(&doc.doc_id),
            Err(MemoryError::PermissionDenied(_))
        ));
        // 可以更新元数据与删除
        let updated = session
            .update_metadata(
                &doc.doc_id,
                agfm_core::KnowledgeUpdate::new().tags(["edited"]),
            )
            .unwrap();
        assert!(updated.tags.contains(&"edited".to_string()));
        assert!(session.remove(&doc.doc_id).unwrap());
    }

    // confirm-only：可以读、可以确认，但不能写。
    let second = hub
        .remember(RememberRequest::new("待确认的模型自述", "facts").namespace("alpha"))
        .unwrap()
        .doc
        .unwrap();
    let confirmer = hub
        .grant_capability(
            GrantRequest::new("agent:confirmer")
                .right(AccessRight::Confirm)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&confirmer.token).unwrap();
        assert_eq!(session.list(None).len(), 1);
        let confirmed = session.confirm(&second.doc_id).unwrap();
        assert!(confirmed.verified);
        assert!(matches!(
            session.remember(RememberRequest::new("越权", "facts").namespace("alpha")),
            Err(MemoryError::PermissionDenied(_))
        ));
    }
    let hit = &hub.search("待确认", &SearchOptions::default()).unwrap()[0];
    assert!(hit.verified);
}

#[test]
fn capability_grant_validation_and_dedup() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();

    assert!(matches!(
        hub.grant_capability(
            GrantRequest::new("  ")
                .right(AccessRight::Read)
                .namespace("alpha")
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.grant_capability(GrantRequest::new("x").namespace("alpha")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.grant_capability(GrantRequest::new("x").right(AccessRight::Read)),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.grant_capability(
            GrantRequest::new("x")
                .right(AccessRight::Read)
                .namespace("missing")
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.grant_capability(
            GrantRequest::new("x")
                .right(AccessRight::Read)
                .namespace("alpha")
                .expires_at("not-a-time")
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.grant_capability(
            GrantRequest::new("x")
                .right(AccessRight::Read)
                .namespace("alpha")
                .expires_at("2000-01-01T00:00:00Z")
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(hub.list_capabilities().is_empty());

    let granted = hub
        .grant_capability(
            GrantRequest::new("dedup")
                .rights([AccessRight::Read, AccessRight::Read])
                .namespaces(["alpha", "alpha"])
                .expires_at("2999-01-01T00:00:00Z"),
        )
        .unwrap();
    assert_eq!(granted.capability.rights, vec![AccessRight::Read]);
    assert_eq!(granted.capability.namespaces, vec!["alpha".to_string()]);
    assert_eq!(
        granted.capability.expires_at.as_deref(),
        Some("2999-01-01T00:00:00Z")
    );
    assert!(granted.capability.active);
}

#[test]
fn revoked_tokens_are_rejected_and_revoke_is_idempotent() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let granted = hub
        .grant_capability(
            GrantRequest::new("revocable")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    let token_id = granted.capability.token_id.clone();

    // 可用
    {
        let _session = hub.session(&granted.token).unwrap();
    }
    assert!(hub.revoke_capability(&token_id).unwrap());
    assert!(matches!(
        hub.session(&granted.token),
        Err(MemoryError::PermissionDenied(_))
    ));
    // 幂等
    assert!(hub.revoke_capability(&token_id).unwrap());
    assert!(!hub.revoke_capability("cap_doesnotexist").unwrap());

    let info = hub
        .list_capabilities()
        .into_iter()
        .find(|item| item.token_id == token_id)
        .unwrap();
    assert!(!info.active);
    assert!(info.revoked_at.is_some());
}

#[test]
fn invalid_expired_and_tampered_tokens_are_rejected() {
    let dir = temp_workspace();
    {
        let mut hub = open_hub(&dir);
        hub.create_namespace("alpha").unwrap();
        let granted = hub
            .grant_capability(
                GrantRequest::new("expiring")
                    .right(AccessRight::Read)
                    .namespace("alpha"),
            )
            .unwrap();
        // 无效格式 / 不存在的 ID / 错误的 secret
        assert!(matches!(
            hub.session("garbage"),
            Err(MemoryError::PermissionDenied(_))
        ));
        assert!(matches!(
            hub.session("cap_doesnotexist.0000"),
            Err(MemoryError::PermissionDenied(_))
        ));
        let tampered = format!("{}.{}", granted.capability.token_id, "0".repeat(64));
        assert!(matches!(
            hub.session(&tampered),
            Err(MemoryError::PermissionDenied(_))
        ));

        // 过期：把持久化的 expires_at 改成过去时间后重开。
        drop(hub);
        let path = dir.path().join("access").join("capabilities.json");
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["capabilities"][&granted.capability.token_id]["expires_at"] =
            json!("2000-01-01T00:00:00Z");
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

        let mut reopened = open_hub(&dir);
        assert!(matches!(
            reopened.session(&granted.token),
            Err(MemoryError::PermissionDenied(_))
        ));
        let info = &reopened.list_capabilities()[0];
        assert!(!info.active);
        let events = reopened.access_audit().unwrap();
        assert!(events.iter().any(|event| {
            event.kind == AccessAuditKind::Denied
                && event.token_id.as_deref() == Some(granted.capability.token_id.as_str())
                && event.detail.as_deref() == Some("expired")
        }));
    }
}

#[test]
fn tokens_survive_reopen_and_secret_is_never_persisted() {
    let dir = temp_workspace();
    let (token, token_id, secret) = {
        let mut hub = open_hub(&dir);
        hub.create_namespace("alpha").unwrap();
        remember_in(&mut hub, "alpha", "持久化的 alpha 知识");
        let granted = hub
            .grant_capability(
                GrantRequest::new("persistent")
                    .right(AccessRight::Read)
                    .namespace("alpha"),
            )
            .unwrap();
        let (id, secret) = granted.token.split_once('.').unwrap();
        assert_eq!(id, granted.capability.token_id);
        (granted.token.clone(), id.to_string(), secret.to_string())
    };

    let caps_path = dir.path().join("access").join("capabilities.json");
    let raw = fs::read_to_string(&caps_path).unwrap();
    assert!(
        !raw.contains(&secret),
        "capabilities.json 不能包含 secret 明文"
    );
    assert!(raw.contains("secret_hash"));
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert!(parsed["capabilities"][&token_id]["secret_hash"]
        .as_str()
        .is_some_and(|hash| hash.len() == 64));

    let mut hub = open_hub(&dir);
    // 公开元数据里没有 secret 字段。
    let listed = serde_json::to_string(&hub.list_capabilities()).unwrap();
    assert!(!listed.contains(&secret));
    assert!(!listed.contains("secret"));
    let mut session = hub.session(&token).unwrap();
    let outcome = session
        .search("alpha 知识", &SearchOptions::default())
        .unwrap();
    assert_eq!(outcome.hits.len(), 1);
    assert_eq!(outcome.hidden, 0);

    // 审计里也不出现 secret 明文。
    let audit = serde_json::to_string(&hub.access_audit().unwrap()).unwrap();
    assert!(!audit.contains(&secret));
}

#[test]
fn audit_records_grants_revocations_and_denials() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let _doc = remember_in(&mut hub, "alpha", "审计目标条目");

    let granted = hub
        .grant_capability(
            GrantRequest::new("audited")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&granted.token).unwrap();
        assert!(matches!(
            session.remember(RememberRequest::new("越权", "facts").namespace("alpha")),
            Err(MemoryError::PermissionDenied(_))
        ));
    }
    hub.revoke_capability(&granted.capability.token_id).unwrap();

    let events = hub.access_audit().unwrap();
    let kinds: Vec<AccessAuditKind> = events.iter().map(|event| event.kind).collect();
    assert!(kinds.contains(&AccessAuditKind::NamespaceCreated));
    assert!(kinds.contains(&AccessAuditKind::CapabilityGranted));
    assert!(kinds.contains(&AccessAuditKind::CapabilityRevoked));
    assert!(kinds.contains(&AccessAuditKind::Denied));
    let granted_event = events
        .iter()
        .find(|event| event.kind == AccessAuditKind::CapabilityGranted)
        .unwrap();
    assert_eq!(
        granted_event.token_id.as_deref(),
        Some(granted.capability.token_id.as_str())
    );
    assert_eq!(granted_event.rights, vec![AccessRight::Read]);
    assert_eq!(granted_event.namespaces, vec!["alpha".to_string()]);
    let denied = events
        .iter()
        .find(|event| event.kind == AccessAuditKind::Denied)
        .unwrap();
    assert_eq!(denied.rights, vec![AccessRight::Write]);
    assert_eq!(denied.namespace.as_deref(), Some("alpha"));
    assert_eq!(denied.detail.as_deref(), Some("right_not_granted"));
    assert_eq!(denied.doc_id, None);
    assert!(events
        .iter()
        .any(|event| event.kind == AccessAuditKind::NamespaceCreated
            && event.namespace.as_deref() == Some("alpha")));
    // 审计文件落在 access/audit.log，逐行 JSON。
    let audit_raw = fs::read_to_string(dir.path().join("access").join("audit.log")).unwrap();
    assert!(audit_raw.lines().count() >= 4);
    assert!(audit_raw
        .lines()
        .all(|line| serde_json::from_str::<Value>(line).is_ok()));
    assert!(!audit_raw.contains("审计目标条目"), "审计不能记录知识正文");
}

#[test]
fn clear_all_keeps_protection_state() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let doc = remember_in(&mut hub, "alpha", "会被清空的 alpha 知识");
    let granted = hub
        .grant_capability(
            GrantRequest::new("keeper")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();

    let removed = hub.clear_all().unwrap();
    assert!(removed > 0);
    let namespaces = hub.list_namespaces();
    assert!(namespaces
        .iter()
        .any(|info| info.name == "alpha" && info.docs == 0));
    assert_eq!(hub.list_capabilities().len(), 1);
    assert!(hub.list_capabilities()[0].active);
    {
        let mut session = hub.session(&granted.token).unwrap();
        assert_eq!(session.list(None).len(), 0);
        let outcome = session
            .search("alpha 知识", &SearchOptions::default())
            .unwrap();
        assert!(outcome.hits.is_empty());
        assert_eq!(outcome.hidden, 0);
        assert!(session.get(&doc.doc_id).unwrap().is_none());
    }
    drop(hub);

    let mut reopened = open_hub(&dir);
    assert!(reopened
        .list_namespaces()
        .iter()
        .any(|info| info.name == "alpha"));
    let mut session = reopened.session(&granted.token).unwrap();
    let written = session
        .remember(RememberRequest::new("只读令牌不能在清空后写回", "facts").namespace("alpha"))
        .unwrap_err();
    assert!(matches!(written, MemoryError::PermissionDenied(_)));
}

#[test]
fn access_state_is_doctor_checked_and_corrupt_state_fails_closed() {
    let dir = temp_workspace();
    {
        let mut hub = open_hub(&dir);
        hub.create_namespace("alpha").unwrap();
        hub.grant_capability(
            GrantRequest::new("reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    }
    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(report.healthy, "{:?}", report.issues);

    // 损坏 capabilities.json：doctor 报 access 层问题，重新打开 fail-closed。
    let caps_path = dir.path().join("access").join("capabilities.json");
    let good = fs::read(&caps_path).unwrap();
    fs::write(&caps_path, b"{ not json").unwrap();
    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(!report.healthy);
    assert!(report.issues.iter().any(|issue| issue.layer == "access"));
    assert!(matches!(
        open_hub_result(&dir),
        Err(MemoryError::Corrupt(_))
    ));
    fs::write(&caps_path, &good).unwrap();

    // 审计日志坏行：doctor 报行号，但打开仍然成功（坏行跳过）。
    let audit_path = dir.path().join("access").join("audit.log");
    let audit = fs::read_to_string(&audit_path).unwrap_or_default();
    fs::write(&audit_path, format!("{audit}not-json\n")).unwrap();
    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(!report.healthy);
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "access" && issue.line.is_some()));
    let hub = open_hub(&dir);
    assert!(!hub.access_audit().unwrap().is_empty());

    // 损坏 namespaces.json 同样 fail-closed。
    drop(hub);
    fs::write(dir.path().join("access").join("namespaces.json"), b"[]").unwrap();
    assert!(matches!(
        open_hub_result(&dir),
        Err(MemoryError::Corrupt(_))
    ));
}

fn open_hub_result(dir: &tempfile::TempDir) -> agfm_core::Result<agfm_core::MemoryHub> {
    agfm_core::MemoryHub::open(dir.path())
}

#[test]
fn legacy_schema_v1_workspace_is_migrated_to_default_namespace() {
    let dir = temp_workspace();
    let doc_id;
    {
        let mut hub = open_hub(&dir);
        let doc = hub
            .remember(RememberRequest::new("旧版本写入的知识", "facts"))
            .unwrap()
            .doc
            .unwrap();
        doc_id = doc.doc_id;
    }
    // 模拟 0.1.0 的 workspace：schema_version=1、没有 access/、知识 JSON 没有 namespace 字段。
    let meta_path = dir.path().join("meta.json");
    let mut meta: Value = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();
    meta["schema_version"] = json!(1);
    fs::write(&meta_path, serde_json::to_vec(&meta).unwrap()).unwrap();
    for entry in fs::read_dir(dir.path().join("knowledge")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            value.as_object_mut().unwrap().remove("namespace");
            fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        }
    }
    fs::remove_dir_all(dir.path().join("access")).unwrap();

    let mut hub = open_hub(&dir);
    // 旧文档归入 default，仍可检索。
    let doc = hub.get_knowledge(&doc_id).unwrap();
    assert_eq!(doc.namespace, DEFAULT_NAMESPACE);
    let hits = hub.search("旧版本", &SearchOptions::default()).unwrap();
    assert_eq!(hits[0].namespace, DEFAULT_NAMESPACE);
    // meta 升级到当前 schema，并补齐 access/ 状态。
    let meta: Value = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();
    assert_eq!(meta["schema_version"], json!(SCHEMA_VERSION));
    assert!(dir.path().join("access").join("namespaces.json").exists());
    assert!(hub
        .list_namespaces()
        .iter()
        .any(|info| info.name == DEFAULT_NAMESPACE && info.docs == 1));
    // 打开后仍可正常写入 default。
    hub.remember(RememberRequest::new("升级后继续写入", "facts"))
        .unwrap();
    drop(hub);
    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(report.healthy, "{:?}", report.issues);
}

#[test]
fn session_write_batch_preflights_every_operation_before_committing() {
    let dir = temp_workspace();
    let token = {
        let mut hub = open_hub(&dir);
        hub.create_namespace("alpha").unwrap();
        hub.create_namespace("beta").unwrap();
        hub.remember(
            RememberRequest::new("alpha 原有知识", "facts")
                .doc_id("alpha_old")
                .namespace("alpha"),
        )
        .unwrap();
        hub.remember(
            RememberRequest::new("beta 保护知识", "facts")
                .doc_id("beta_old")
                .namespace("beta"),
        )
        .unwrap();
        hub.grant_capability(
            GrantRequest::new("batch-writer")
                .right(AccessRight::Write)
                .namespace("alpha"),
        )
        .unwrap()
        .token
    };
    let mut hub = open_hub(&dir);
    let mut session = hub.session(&token).unwrap();
    let report = session
        .write_batch(vec![
            BatchWrite::Remember(
                RememberRequest::new("权限内批写", "facts")
                    .doc_id("alpha_new")
                    .namespace("alpha"),
            ),
            BatchWrite::RecordEpisode(
                EpisodeRequest::new(10, "权限内事件")
                    .episode_id("alpha_event")
                    .namespace("alpha"),
            ),
            BatchWrite::RemoveKnowledge {
                doc_id: "alpha_old".to_string(),
            },
            BatchWrite::RemoveKnowledge {
                doc_id: "missing_k".to_string(),
            },
            BatchWrite::RemoveEpisode {
                episode_id: "missing_e".to_string(),
            },
        ])
        .unwrap();
    assert_eq!(report.outcomes.len(), 5);
    assert!(matches!(
        &report.outcomes[0],
        agfm_core::BatchOutcome::Remembered { .. }
    ));
    assert!(matches!(
        &report.outcomes[1],
        agfm_core::BatchOutcome::EpisodeRecorded { .. }
    ));
    assert!(matches!(
        &report.outcomes[2],
        agfm_core::BatchOutcome::KnowledgeRemoved { removed: true, .. }
    ));
    assert!(matches!(
        &report.outcomes[3],
        agfm_core::BatchOutcome::KnowledgeRemoved { removed: false, .. }
    ));
    assert!(matches!(
        &report.outcomes[4],
        agfm_core::BatchOutcome::EpisodeRemoved { removed: false, .. }
    ));

    // 第一项允许、第二项删除 beta 被拒绝：预检在任何写盘前失败，第一项不得落盘。
    let denied = session.write_batch(vec![
        BatchWrite::Remember(
            RememberRequest::new("不应落盘", "facts")
                .doc_id("alpha_rollback")
                .namespace("alpha"),
        ),
        BatchWrite::RemoveKnowledge {
            doc_id: "beta_old".to_string(),
        },
    ]);
    assert!(matches!(denied, Err(MemoryError::PermissionDenied(_))));
    drop(session);
    assert!(hub.get_knowledge("alpha_rollback").is_none());
    assert!(hub.get_knowledge("beta_old").is_some());
    assert!(hub.get_knowledge("alpha_new").is_some());
    assert!(hub.get_knowledge("alpha_old").is_none());
    assert!(hub.get_episode("alpha_event").is_some());

    // alpha 的写令牌也不能向 beta 批写。
    let mut session = hub.session(&token).unwrap();
    let denied_beta = session.write_batch(vec![BatchWrite::Remember(
        RememberRequest::new("越权批写", "facts")
            .doc_id("beta_new")
            .namespace("beta"),
    )]);
    assert!(matches!(denied_beta, Err(MemoryError::PermissionDenied(_))));
    drop(session);
    assert!(hub.get_knowledge("beta_new").is_none());
}

#[test]
fn scoped_model_render_never_resolves_graph_metadata_from_hidden_namespaces() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.create_namespace("beta").unwrap();
    remember_in(&mut hub, "alpha", "visible alpha evidence");
    for (id, name, namespace) in [
        ("visible_a", "ALLOWED-NAME-A", "alpha"),
        ("visible_b", "ALLOWED-NAME-B", "alpha"),
        ("hidden_a", "HIDDEN-NAME-A", "beta"),
        ("hidden_b", "HIDDEN-NAME-B", "beta"),
    ] {
        hub.upsert_concept(ConceptRequest::new(id, name).namespace(namespace))
            .unwrap();
    }
    hub.relate(
        RelationRequest::new("visible_a", "visible_b", "allowed_relation")
            .weight(0.8)
            .note("ALLOWED-NOTE"),
    )
    .unwrap();
    hub.relate(
        RelationRequest::new("hidden_a", "hidden_b", "HIDDEN-RELATION")
            .weight(0.9)
            .note("HIDDEN-NOTE"),
    )
    .unwrap();
    let granted = hub
        .grant_capability(
            GrantRequest::new("alpha-render-reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    let mut session = hub.session(&granted.token).unwrap();
    assert_eq!(session.namespaces(), vec!["alpha".to_string()]);
    assert!(session
        .list_relations()
        .iter()
        .all(|relation| relation.namespace == "alpha"));
    let mut pack = session
        .recall_evidence("visible", &EvidenceOptions::new(1_000))
        .unwrap();
    assert_eq!(pack.items.len(), 1);

    pack.items[0].graph_path = vec!["visible_a".into(), "visible_b".into()];
    let visible = session.render_evidence_for_model(&pack).unwrap();
    assert!(visible.contains("ALLOWED-NAME-A"));
    assert!(visible.contains("ALLOWED-NAME-B"));
    assert!(visible.contains("allowed_relation"));
    assert!(visible.contains("ALLOWED-NOTE"));

    pack.items[0].graph_path = vec!["hidden_a".into(), "hidden_b".into()];
    let hidden = session.render_evidence_for_model(&pack).unwrap();
    assert!(!hidden.contains("HIDDEN-NAME-A"), "{hidden}");
    assert!(!hidden.contains("HIDDEN-NAME-B"), "{hidden}");
    assert!(!hidden.contains("HIDDEN-RELATION"), "{hidden}");
    assert!(!hidden.contains("HIDDEN-NOTE"), "{hidden}");
}

#[test]
fn audit_tail_keeps_only_the_last_valid_events() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.create_namespace("beta").unwrap();
    let granted = hub
        .grant_capability(
            GrantRequest::new("tail-reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    hub.revoke_capability(&granted.capability.token_id).unwrap();
    let full = hub.access_audit().unwrap();
    assert!(full.len() >= 4);
    assert!(hub.access_audit_tail(0).unwrap().is_empty());
    for limit in 0..=full.len() + 1 {
        let expected = if limit == 0 {
            &[][..]
        } else {
            &full[full.len().saturating_sub(limit)..]
        };
        assert_eq!(hub.access_audit_tail(limit).unwrap(), expected);
    }
}
