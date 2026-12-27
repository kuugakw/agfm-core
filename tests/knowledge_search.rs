mod common;

use agfm_core::{
    ConflictReason, Evidence, KnowledgeUpdate, MemoryError, Provenance, RememberRequest,
    RememberStatus, SearchMode, SearchOptions, StructuredConflict, StructuredConflictKind,
};

use common::{open_hub, open_hub_with, temp_workspace};

#[test]
fn remember_creates_document_and_identical_text_is_unchanged() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);

    let request = RememberRequest::new("用户的存储上限是 100", "project_facts")
        .source("dialogue")
        .tag("user");
    let result = hub.remember(request).unwrap();
    assert_eq!(result.status, RememberStatus::Created);
    assert!(result.is_written());
    let doc = result.doc.clone().unwrap();
    assert!(doc.doc_id.starts_with("k_"));
    assert_eq!(doc.revision, 1);
    assert_eq!(doc.provenance, Provenance::Model);
    assert!(!doc.verified);
    assert_eq!(doc.source, "dialogue");
    assert_eq!(doc.tags, vec!["user".to_string()]);
    assert_eq!(doc.text, "用户的存储上限是 100");
    assert!(doc.changes.is_empty());
    assert_eq!(doc.trust_weight(), 0.7);

    // 文本规范化后相同（NFKC / 大小写 / 空白 / 全角）→ Unchanged，不新增条目
    let again = hub
        .remember(RememberRequest::new(
            "用户的存储上限是 １００",
            "project_facts",
        ))
        .unwrap();
    assert_eq!(again.status, RememberStatus::Unchanged);
    assert_eq!(again.doc.unwrap().doc_id, doc.doc_id);
    assert_eq!(hub.list_knowledge(None).len(), 1);

    let persisted = hub.get_knowledge(&doc.doc_id).unwrap();
    assert_eq!(persisted.revision, 1);

    // 删除后同文不应再命中旧索引；显式覆盖改成新正文后，旧正文也不再被误判为同文。
    assert!(hub.remove_knowledge(&doc.doc_id).unwrap());
    let recreated = hub
        .remember(RememberRequest::new(
            "用户的存储上限是 １００",
            "project_facts",
        ))
        .unwrap();
    assert_eq!(recreated.status, RememberStatus::Created);
    assert_eq!(recreated.doc.as_ref().unwrap().doc_id, doc.doc_id);
    let replaced = hub
        .remember(
            RememberRequest::new("用户的存储上限是 200", "project_facts")
                .doc_id(doc.doc_id.as_str())
                .confirm(true),
        )
        .unwrap();
    assert_eq!(replaced.status, RememberStatus::Updated);
    let old_text = hub
        .remember(
            RememberRequest::new("用户的存储上限是 100", "project_facts")
                .doc_id("old_fact_again")
                .confirm(true),
        )
        .unwrap();
    assert_eq!(old_text.status, RememberStatus::Created);
    assert_eq!(old_text.doc.unwrap().text, "用户的存储上限是 100");

    // LRU 容量 1 也会命中/淘汰；任何 replace / remove 都必须立刻清空旧结果。
    let cache_dir = temp_workspace();
    let mut cache_hub = open_hub_with(&cache_dir, |config| config.with_search_cache_entries(1));
    let cache_doc = cache_hub
        .remember(RememberRequest::new(
            "cachetokenold nebula",
            "cache_invalidation",
        ))
        .unwrap()
        .doc
        .unwrap();
    let options = SearchOptions::default().mode(SearchMode::Bm25).top_k(5);
    for _ in 0..2 {
        let hits = cache_hub.search("cachetokenold", &options).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_id, cache_doc.doc_id);
    }
    let updated = cache_hub
        .remember(
            RememberRequest::new("cachetokennew nebula", "cache_invalidation")
                .doc_id(cache_doc.doc_id.as_str())
                .confirm(true),
        )
        .unwrap();
    assert_eq!(updated.status, RememberStatus::Updated);
    let stale = cache_hub.search("cachetokenold", &options).unwrap();
    assert!(stale.iter().all(|hit| hit.doc_id != cache_doc.doc_id));
    let fresh = cache_hub.search("cachetokennew", &options).unwrap();
    assert!(fresh.iter().any(|hit| hit.doc_id == cache_doc.doc_id));
    assert!(cache_hub.remove_knowledge(&cache_doc.doc_id).unwrap());
    let removed = cache_hub.search("cachetokennew", &options).unwrap();
    assert!(removed.is_empty());
}

#[test]
fn similar_text_requires_confirmation_and_confirm_updates_with_history() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let original = "项目负责人的名字叫老约翰";
    let updated = "项目负责人的名字叫小约翰";
    let first = hub
        .remember(RememberRequest::new(original, "project_facts"))
        .unwrap();
    assert_eq!(first.status, RememberStatus::Created);
    let id = first.doc.unwrap().doc_id;

    // 不带 confirm：拦截
    let blocked = hub
        .remember(RememberRequest::new(updated, "project_facts"))
        .unwrap();
    assert_eq!(blocked.status, RememberStatus::NeedsConfirmation);
    assert_eq!(blocked.conflict_reason, Some(ConflictReason::SimilarText));
    assert!(blocked.similarity.unwrap() >= 0.6);
    assert_eq!(blocked.doc.as_ref().unwrap().doc_id, id);
    assert_eq!(hub.get_knowledge(&id).unwrap().text, original);
    assert_eq!(hub.list_knowledge(None).len(), 1);

    // 带 confirm：更新同一条，记录旧正文与 revision
    let confirmed = hub
        .remember(RememberRequest::new(updated, "project_facts").confirm(true))
        .unwrap();
    assert_eq!(confirmed.status, RememberStatus::Updated);
    assert_eq!(confirmed.conflict_reason, Some(ConflictReason::SimilarText));
    let doc = confirmed.doc.unwrap();
    assert_eq!(doc.doc_id, id);
    assert_eq!(doc.text, updated);
    assert_eq!(doc.revision, 2);
    assert_eq!(doc.changes.len(), 1);
    assert_eq!(doc.changes[0].reason, "similar_text_confirmed");
    assert_eq!(doc.changes[0].previous_text.as_deref(), Some(original));
    assert_eq!(hub.list_knowledge(None).len(), 1);

    // 新文本带一个语料中全新的 token（它会排在“最稀有前缀”内），同时仍有足够的旧 token 重叠：
    // 前缀候选仍必须找到这篇高相似旧文档，不能因为少数字频低的 token 没有 postings 而漏报。
    let baseline = hub
        .remember(RememberRequest::new(
            "alpha beta delta epsilon eta gamma theta zeta",
            "prefix_filter",
        ))
        .unwrap();
    assert_eq!(baseline.status, RememberStatus::Created);
    let blocked = hub
        .remember(RememberRequest::new(
            "alpha beta delta epsilon eta gamma theta zeta iota",
            "prefix_filter",
        ))
        .unwrap();
    assert_eq!(blocked.status, RememberStatus::NeedsConfirmation);
    assert_eq!(blocked.conflict_reason, Some(ConflictReason::SimilarText));
    assert!(blocked.similarity.unwrap() >= 0.6);

    // 相似冲突附带数值 / URL / 显式布尔开关的逐类差异；原有 reason / similarity 不变。
    let structured_before = "deployment service uses port 8080 endpoint https://example.com/alpha and feature flag auto_sync=true for production traffic";
    let structured_after = "deployment service uses port 8081 endpoint https://example.com/beta and feature flag auto_sync = false for production traffic";
    let structured_original = hub
        .remember(RememberRequest::new(
            structured_before,
            "structured_conflict",
        ))
        .unwrap();
    assert_eq!(structured_original.status, RememberStatus::Created);
    let structured_blocked = hub
        .remember(RememberRequest::new(
            structured_after,
            "structured_conflict",
        ))
        .unwrap();
    assert_eq!(structured_blocked.status, RememberStatus::NeedsConfirmation);
    assert_eq!(
        structured_blocked.conflict_reason,
        Some(ConflictReason::SimilarText)
    );
    assert_eq!(
        structured_blocked.structured_conflicts,
        vec![
            StructuredConflict {
                kind: StructuredConflictKind::Number,
                before: vec!["8080".to_string()],
                after: vec!["8081".to_string()],
            },
            StructuredConflict {
                kind: StructuredConflictKind::Url,
                before: vec!["https://example.com/alpha".to_string()],
                after: vec!["https://example.com/beta".to_string()],
            },
            StructuredConflict {
                kind: StructuredConflictKind::Switch,
                before: vec!["auto_sync=true".to_string()],
                after: vec!["auto_sync=false".to_string()],
            },
        ]
    );
    // 非布尔命名属性按 key=value 报告槽位级变化；数值类别仍独立保留，不改变相似 / 确认语义。
    let attribute_before = "deployment profile uses default_port = 8080 with daily backups and metrics enabled for production traffic";
    let attribute_after = "deployment profile uses default_port = 9090 with daily backups and metrics enabled for production traffic";
    assert_eq!(
        hub.remember(RememberRequest::new(
            attribute_before,
            "structured_attribute",
        ))
        .unwrap()
        .status,
        RememberStatus::Created
    );
    let attribute_blocked = hub
        .remember(RememberRequest::new(
            attribute_after,
            "structured_attribute",
        ))
        .unwrap();
    assert_eq!(attribute_blocked.status, RememberStatus::NeedsConfirmation);
    assert_eq!(
        attribute_blocked
            .structured_conflicts
            .iter()
            .find(|conflict| conflict.kind == StructuredConflictKind::Attribute)
            .unwrap(),
        &StructuredConflict {
            kind: StructuredConflictKind::Attribute,
            before: vec!["default_port=8080".to_string()],
            after: vec!["default_port=9090".to_string()],
        }
    );
    assert!(baseline.structured_conflicts.is_empty());
    assert!(blocked.structured_conflicts.is_empty());
}

#[test]
fn explicit_doc_id_overwrite_requires_confirmation() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let created = hub
        .remember(RememberRequest::new("服务等级 3", "general").doc_id("primary"))
        .unwrap();
    assert_eq!(created.status, RememberStatus::Created);
    assert_eq!(created.doc.unwrap().doc_id, "primary");

    let blocked = hub
        .remember(RememberRequest::new("服务等级 4", "general").doc_id("primary"))
        .unwrap();
    assert_eq!(blocked.status, RememberStatus::NeedsConfirmation);
    assert_eq!(blocked.conflict_reason, Some(ConflictReason::ExistingDocId));
    assert_eq!(hub.get_knowledge("primary").unwrap().text, "服务等级 3");

    // 即使请求声明为 verified，也必须先通过覆盖确认
    let confirmed = hub
        .remember(
            RememberRequest::new("服务等级 4", "general")
                .doc_id("primary")
                .verified(true)
                .provenance(Provenance::User)
                .source("user")
                .confirm(true),
        )
        .unwrap();
    assert_eq!(confirmed.status, RememberStatus::Updated);
    let doc = confirmed.doc.unwrap();
    assert_eq!(doc.doc_id, "primary");
    assert_eq!(doc.text, "服务等级 4");
    assert_eq!(doc.revision, 2);
    assert!(doc.verified);
    assert_eq!(doc.changes.len(), 1);
    assert_eq!(doc.changes[0].previous_text.as_deref(), Some("服务等级 3"));
    assert_eq!(hub.list_knowledge(None).len(), 1);
}

#[test]
fn explicit_new_doc_id_with_confirm_creates_separate_document() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let existing = hub
        .remember(RememberRequest::new("用户喜欢在早晨喝咖啡", "user_prefs"))
        .unwrap()
        .doc
        .unwrap();
    // 显式给出一个新的 doc_id，不带 confirm → 仍然被相似文本闸门拦住
    let blocked = hub
        .remember(RememberRequest::new("用户喜欢在早晨喝茶", "user_prefs").doc_id("fact_tea"))
        .unwrap();
    assert_eq!(blocked.status, RememberStatus::NeedsConfirmation);
    assert_eq!(blocked.conflict_reason, Some(ConflictReason::SimilarText));
    assert!(hub.get_knowledge("fact_tea").is_none());

    // 显式新 doc_id + confirm → 新建独立条目，不覆盖旧条目
    let created = hub
        .remember(
            RememberRequest::new("用户喜欢在早晨喝茶", "user_prefs")
                .doc_id("fact_tea")
                .confirm(true),
        )
        .unwrap();
    assert_eq!(created.status, RememberStatus::Created);
    assert_eq!(created.doc.unwrap().doc_id, "fact_tea");
    assert_eq!(
        hub.get_knowledge(&existing.doc_id).unwrap().text,
        "用户喜欢在早晨喝咖啡"
    );
    assert_eq!(hub.list_knowledge(None).len(), 2);
}

#[test]
fn same_text_in_another_category_is_not_a_conflict() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let text = "月亮在夜晚升起";
    let a = hub.remember(RememberRequest::new(text, "lore")).unwrap();
    let b = hub
        .remember(RememberRequest::new(text, "dialogue"))
        .unwrap();
    assert_eq!(a.status, RememberStatus::Created);
    assert_eq!(b.status, RememberStatus::Created);
    assert_ne!(a.doc.unwrap().doc_id, b.doc.unwrap().doc_id);
    assert_eq!(hub.list_knowledge(None).len(), 2);
}

#[test]
fn confirm_knowledge_upgrades_trust_and_persists() {
    let dir = temp_workspace();
    let doc_id = {
        let mut hub = open_hub(&dir);
        let doc = hub
            .remember(RememberRequest::new("备份目录位于园区西侧", "project_facts").source("agent"))
            .unwrap()
            .doc
            .unwrap();
        let id = doc.doc_id.clone();
        assert!(!doc.verified);

        let confirmed = hub.confirm_knowledge(&id).unwrap();
        assert!(confirmed.verified);
        assert_eq!(confirmed.provenance, Provenance::User);
        assert_eq!(confirmed.source, "user-confirmed");
        assert_eq!(confirmed.revision, 2);
        assert_eq!(confirmed.trust_weight(), 1.0);
        assert_eq!(confirmed.changes.last().unwrap().reason, "verified");

        // 再次确认是幂等的：不再升 revision
        let again = hub.confirm_knowledge(&id).unwrap();
        assert_eq!(again.revision, 2);
        id
    };
    let mut hub = open_hub(&dir);
    let reloaded = hub.get_knowledge(&doc_id).unwrap();
    assert!(reloaded.verified);
    assert_eq!(reloaded.provenance, Provenance::User);
    assert_eq!(reloaded.revision, 2);

    let err = hub.confirm_knowledge("does-not-exist").unwrap_err();
    assert!(matches!(err, MemoryError::NotFound(_)));
}

#[test]
fn search_finds_chinese_ascii_tags_categories_and_respects_filters() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let timeout = hub
        .remember(
            RememberRequest::new("超时后先重试 3 次，仍失败则通知用户", "errors_fixes")
                .tag("network")
                .tag("retry")
                .verified(true)
                .provenance(Provenance::Authored)
                .source("docs"),
        )
        .unwrap()
        .doc
        .unwrap();
    let shop = hub
        .remember(RememberRequest::new("发布服务器位于园区东侧", "project_facts").tag("shop"))
        .unwrap()
        .doc
        .unwrap();
    let gate = hub
        .remember(RememberRequest::new("The gate opens at dawn", "project_facts").tag("gate"))
        .unwrap()
        .doc
        .unwrap();

    for mode in [SearchMode::Hybrid, SearchMode::Bm25] {
        let hits = hub
            .search("超时重试", &SearchOptions::default().mode(mode))
            .unwrap();
        assert!(!hits.is_empty(), "mode={mode} 应命中");
        assert_eq!(hits[0].doc_id, timeout.doc_id);
        assert!(hits[0].score > 0.0);
        assert!(hits[0].bm25_score > 0.0);
        assert!(hits[0].verified);
    }

    // 标签也进入词面索引
    let tag_hits = hub
        .search("network", &SearchOptions::default().mode(SearchMode::Bm25))
        .unwrap();
    assert_eq!(tag_hits[0].doc_id, timeout.doc_id);

    // 英文查询
    let english = hub
        .search(
            "dawn gate",
            &SearchOptions::default().mode(SearchMode::Bm25),
        )
        .unwrap();
    assert_eq!(english[0].doc_id, gate.doc_id);

    // 分类过滤
    let filtered = hub
        .search(
            "园区",
            &SearchOptions::default()
                .mode(SearchMode::Hybrid)
                .category("project_facts"),
        )
        .unwrap();
    assert!(filtered.iter().all(|hit| hit.category == "project_facts"));
    assert_eq!(filtered[0].doc_id, shop.doc_id);
    let none = hub
        .search("园区", &SearchOptions::default().category("errors_fixes"))
        .unwrap();
    assert!(none.is_empty());

    // 标签过滤与其它键一起进入缓存键；多个标签是 AND，重复 / 空白规范化。
    let shop_only = hub
        .search("园区", &SearchOptions::default().require_tag("shop"))
        .unwrap();
    assert_eq!(shop_only.len(), 1);
    assert_eq!(shop_only[0].doc_id, shop.doc_id);
    let missing_tag = hub
        .search("园区", &SearchOptions::default().require_tag("gate"))
        .unwrap();
    assert!(
        missing_tag.is_empty(),
        "无标签命中的负结果也不能复用未过滤缓存"
    );
    let both_tags = hub
        .search(
            "超时 重试",
            &SearchOptions::default().require_tags(["network", "retry"]),
        )
        .unwrap();
    assert_eq!(both_tags[0].doc_id, timeout.doc_id);
    let one_tag_missing = hub
        .search(
            "超时 重试",
            &SearchOptions::default().require_tags(["network", "shop"]),
        )
        .unwrap();
    assert!(one_tag_missing.is_empty());
    let normalized_tags = hub
        .search(
            "园区",
            &SearchOptions::default().require_tags([" shop ", "shop"]),
        )
        .unwrap();
    let normalized_ids: Vec<&str> = normalized_tags
        .iter()
        .map(|hit| hit.doc_id.as_str())
        .collect();
    assert_eq!(normalized_ids, vec![shop.doc_id.as_str()]);
    assert!(matches!(
        hub.search("园区", &SearchOptions::default().require_tag("  ")),
        Err(MemoryError::InvalidInput(_))
    ));

    // 无共同词的查询不应返回任何结果
    for mode in [SearchMode::Hybrid, SearchMode::Bm25, SearchMode::Vector] {
        let hits = hub
            .search("quantum zebra", &SearchOptions::default().mode(mode))
            .unwrap();
        assert!(hits.is_empty(), "mode={mode} 不应命中无关文档: {hits:?}");
    }

    // top_k 限制
    let hits = hub
        .search("园区 服务器 超时", &SearchOptions::default().top_k(1))
        .unwrap();
    assert_eq!(hits.len(), 1);
}

#[test]
fn verified_document_outranks_unverified_model_for_same_text() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let text = "稀有词量子纠缠";
    let verified = hub
        .remember(
            RememberRequest::new(text, "confirmed_lore")
                .verified(true)
                .provenance(Provenance::User)
                .source("user"),
        )
        .unwrap()
        .doc
        .unwrap();
    let model = hub
        .remember(RememberRequest::new(text, "model_lore"))
        .unwrap()
        .doc
        .unwrap();
    assert_ne!(verified.doc_id, model.doc_id);

    let hits = hub.search("量子纠缠", &SearchOptions::default()).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].doc_id, verified.doc_id);
    assert!(hits[0].verified);
    assert_eq!(hits[0].trust_weight, 1.0);
    assert!(!hits[1].verified);
    assert!(hits[1].trust_weight < 1.0);
    assert!(hits[0].score > hits[1].score);
    assert!(hits[0].bm25_rank.is_some());
    assert!(hits[0].vector_rank.is_some());
}

#[test]
fn external_vectors_work_with_query_vector() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let apple = hub
        .remember(RememberRequest::new("苹果", "fruit").vector(vec![1.0, 0.0, 0.0]))
        .unwrap()
        .doc
        .unwrap();
    let banana = hub
        .remember(RememberRequest::new("香蕉", "fruit").vector(vec![0.0, 1.0, 0.0]))
        .unwrap()
        .doc
        .unwrap();
    let hashed = hub
        .remember(RememberRequest::new("苹果", "other"))
        .unwrap()
        .doc
        .unwrap();

    let hits = hub
        .search(
            "苹果",
            &SearchOptions::default()
                .mode(SearchMode::Vector)
                .query_vector(vec![1.0, 0.0, 0.0]),
        )
        .unwrap();
    // query_vector 只与带外部向量的文档比较；余弦为 0 的香蕉被过滤
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].doc_id, apple.doc_id);
    assert!((hits[0].vector_score - 1.0).abs() < 1e-6);
    assert_ne!(hits[0].doc_id, hashed.doc_id);

    let banana_hits = hub
        .search(
            "anything",
            &SearchOptions::default()
                .mode(SearchMode::Vector)
                .query_vector(vec![0.0, 1.0, 0.0]),
        )
        .unwrap();
    assert_eq!(banana_hits[0].doc_id, banana.doc_id);

    // 没有 query_vector 时，只有没有外部向量的哈希文档参与向量通道
    let hashed_hits = hub
        .search("苹果", &SearchOptions::default().mode(SearchMode::Vector))
        .unwrap();
    assert_eq!(hashed_hits.len(), 1);
    assert_eq!(hashed_hits[0].doc_id, hashed.doc_id);
}

#[test]
fn long_document_snippet_centers_on_match() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let text = format!("{}关键线索{}", "前".repeat(120), "后".repeat(120));
    let doc = hub
        .remember(RememberRequest::new(text, "lore"))
        .unwrap()
        .doc
        .unwrap();
    let hits = hub.search("关键线索", &SearchOptions::default()).unwrap();
    assert_eq!(hits[0].doc_id, doc.doc_id);
    let snippet = &hits[0].snippet;
    assert!(snippet.contains("关键线索"));
    assert!(snippet.chars().count() <= 162);
    assert!(snippet.starts_with('…') && snippet.ends_with('…'));
    // 完整正文仍在 text 字段里
    assert_eq!(hits[0].text.chars().count(), 244);

    // 长文档 passage：固定字符窗口独立 BM25 打分，返回的正是原文的字节区间，而不是整篇大文本。
    let passage_options = SearchOptions::default().mode(SearchMode::Bm25);
    let passages = hub
        .search_passages("关键线索", &passage_options, 100, 20)
        .unwrap();
    assert!(!passages.is_empty());
    let passage = &passages[0];
    assert_eq!(passage.doc_id, doc.doc_id);
    assert_eq!(passage.namespace, doc.namespace);
    assert_eq!(passage.category, doc.category);
    assert!(passage.passage.contains("关键线索"));
    assert!(passage.passage.chars().count() <= 100);
    assert_eq!(
        passage.passage,
        doc.text[passage.byte_start..passage.byte_end]
    );
    assert!(passage.byte_start > 0);
    assert!(passage.byte_end < doc.text.len());
    assert!((passage.score - passage.bm25_score * doc.trust_weight()).abs() < 1e-12);
    // 换窗口参数必须重建窗口索引，不能复用 100/20 的切窗或词频。
    let narrow = hub
        .search_passages("关键线索", &passage_options, 50, 10)
        .unwrap();
    assert!(!narrow.is_empty());
    assert!(narrow.iter().all(|hit| hit.passage.chars().count() <= 50));
    assert_ne!(narrow, passages);
    // 重复查询走 passage LRU；新写入 / 删除必须让旧窗口结果失效。
    assert_eq!(
        hub.search_passages("关键线索", &passage_options, 100, 20)
            .unwrap(),
        passages
    );
    let fresh = hub
        .remember(RememberRequest::new("关键线索", "other"))
        .unwrap()
        .doc
        .unwrap();
    let with_fresh = hub
        .search_passages("关键线索", &passage_options, 100, 20)
        .unwrap();
    assert!(with_fresh.iter().any(|hit| hit.doc_id == fresh.doc_id));
    assert_ne!(with_fresh, passages);
    assert!(hub.remove_knowledge(&fresh.doc_id).unwrap());
    assert!(hub
        .search_passages("关键线索", &passage_options, 100, 20)
        .unwrap()
        .iter()
        .all(|hit| hit.doc_id != fresh.doc_id));
    let rewritten = hub
        .remember(RememberRequest::new("部署端口改到周三", "fresh").doc_id(fresh.doc_id.clone()))
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(rewritten.doc_id, fresh.doc_id);
    assert!(hub
        .search_passages("关键线索", &passage_options, 100, 20)
        .unwrap()
        .iter()
        .all(|hit| hit.doc_id != rewritten.doc_id));
    assert!(hub
        .search_passages("部署端口", &passage_options, 100, 20)
        .unwrap()
        .iter()
        .any(|hit| hit.doc_id == rewritten.doc_id));
    assert!(hub
        .search_passages("不存在的词", &passage_options, 100, 20)
        .unwrap()
        .is_empty());
    assert!(matches!(
        hub.search_passages("关键线索", &passage_options, 0, 0),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_passages("关键线索", &passage_options, 100, 100),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_passages("关键线索", &SearchOptions::default(), 100, 20),
        Err(MemoryError::InvalidInput(_))
    ));
    // search_cache_entries=0 时既不保留结果 LRU，也不保留窗口分词索引，仍须得到相同结果。
    let uncached_dir = temp_workspace();
    let mut uncached = open_hub_with(&uncached_dir, |config| config.with_search_cache_entries(0));
    uncached
        .remember(RememberRequest::new("前关键线索后", "uncached"))
        .unwrap();
    let first = uncached
        .search_passages("关键线索", &passage_options, 100, 20)
        .unwrap();
    assert!(!first.is_empty());
    assert_eq!(
        uncached
            .search_passages("关键线索", &passage_options, 100, 20)
            .unwrap(),
        first
    );
}

#[test]
fn search_input_validation_and_remove_clear() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let doc = hub
        .remember(RememberRequest::new("可以被删除的知识", "lore"))
        .unwrap()
        .doc
        .unwrap();
    assert_eq!(
        hub.search("  ", &SearchOptions::default()).unwrap().len(),
        0
    );
    let err = hub
        .search("知识", &SearchOptions::default().top_k(0))
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));

    assert_eq!(hub.knowledge_stats().get("lore"), Some(&1));
    assert!(hub.remove_knowledge(&doc.doc_id).unwrap());
    assert!(!hub.remove_knowledge(&doc.doc_id).unwrap());
    assert!(hub.get_knowledge(&doc.doc_id).is_none());
    assert!(hub
        .search("知识", &SearchOptions::default())
        .unwrap()
        .is_empty());
    assert!(hub.knowledge_stats().is_empty());
    // 旧的检索不应在内存索引里留下“幽灵命中”
    assert_eq!(hub.list_knowledge(None).len(), 0);
}

#[test]
fn invalid_remember_requests_are_rejected() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let cases = vec![
        RememberRequest::new("", "lore"),
        RememberRequest::new("   ", "lore"),
        RememberRequest::new("text", "  "),
        RememberRequest::new("text", "lore").confidence(1.5),
        RememberRequest::new("text", "lore").confidence(-0.1),
        RememberRequest::new("text", "lore").vector(vec![]),
        RememberRequest::new("text", "lore").vector(vec![f32::NAN]),
        RememberRequest::new("text", "lore").doc_id("  "),
    ];
    for request in cases {
        match hub.remember(request) {
            Err(MemoryError::InvalidInput(_)) => {}
            other => panic!("expected InvalidInput, got {other:?}"),
        }
    }
    assert!(hub.list_knowledge(None).is_empty());
}

#[test]
fn knowledge_survives_reopen_and_update_reloads_index() {
    let dir = temp_workspace();
    let id = {
        let mut hub = open_hub(&dir);
        let doc = hub
            .remember(RememberRequest::new("数据保留在本地磁盘", "project_facts"))
            .unwrap()
            .doc
            .unwrap();
        let id = doc.doc_id.clone();
        hub.remember(
            RememberRequest::new("数据保留在远端对象存储", "project_facts")
                .doc_id(&id)
                .confirm(true)
                .verified(true)
                .provenance(Provenance::User),
        )
        .unwrap();
        id
    };
    let hub = open_hub(&dir);
    let doc = hub.get_knowledge(&id).unwrap();
    assert_eq!(doc.text, "数据保留在远端对象存储");
    assert_eq!(doc.revision, 2);
    assert!(doc.verified);
    let old_hits = hub.search("磁盘", &SearchOptions::default()).unwrap();
    assert!(old_hits.is_empty(), "更新后旧词不应残留命中");
    let hits = hub.search("对象存储", &SearchOptions::default()).unwrap();
    assert_eq!(hits[0].doc_id, id);
}

#[test]
fn metadata_update_reindexes_audits_and_persists() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let original = hub
        .remember(
            RememberRequest::new("总部位于园区北侧", "old_category")
                .source("old-source")
                .tag("oldtag"),
        )
        .unwrap()
        .doc
        .unwrap();
    let updated = hub
        .update_knowledge_metadata(
            &original.doc_id,
            KnowledgeUpdate::new()
                .category("project_facts")
                .source("  project_docs  ")
                .provenance(Provenance::User)
                .verified(true)
                .confidence(0.92)
                .tags(["newtag", " newtag ", " "])
                .evidence(vec![Evidence::new("file", "notes.md")])
                .vector(vec![1.0, 0.0]),
        )
        .unwrap();
    assert_eq!(updated.doc_id, original.doc_id);
    assert_eq!(updated.text, original.text);
    assert_eq!(updated.created_at, original.created_at);
    assert_eq!(updated.category, "project_facts");
    assert_eq!(updated.source, "project_docs");
    assert_eq!(updated.provenance, Provenance::User);
    assert!(updated.verified);
    assert_eq!(updated.confidence, Some(0.92));
    assert_eq!(updated.tags, vec!["newtag"]);
    assert_eq!(updated.evidence, vec![Evidence::new("file", "notes.md")]);
    assert_eq!(updated.vector, Some(vec![1.0, 0.0]));
    assert_eq!(updated.revision, 2);
    assert_eq!(updated.changes.last().unwrap().reason, "metadata_updated");

    // 旧标签、旧分类索引应被替换，新标签、新分类可检索。
    assert!(hub
        .search("oldtag", &SearchOptions::default().mode(SearchMode::Bm25))
        .unwrap()
        .is_empty());
    let by_tag = hub
        .search("newtag", &SearchOptions::default().mode(SearchMode::Bm25))
        .unwrap();
    assert_eq!(by_tag[0].doc_id, original.doc_id);
    let by_category = hub
        .search(
            "总部",
            &SearchOptions::default()
                .mode(SearchMode::Bm25)
                .category("project_facts"),
        )
        .unwrap();
    assert_eq!(by_category[0].doc_id, original.doc_id);
    assert!(hub
        .search(
            "总部",
            &SearchOptions::default()
                .mode(SearchMode::Bm25)
                .category("old_category"),
        )
        .unwrap()
        .is_empty());
    let by_vector = hub
        .search(
            "unrelated",
            &SearchOptions::default()
                .mode(SearchMode::Vector)
                .query_vector(vec![1.0, 0.0]),
        )
        .unwrap();
    assert_eq!(by_vector[0].doc_id, original.doc_id);
    assert!((by_vector[0].vector_score - 1.0).abs() < 1e-6);

    hub.close().unwrap();
    drop(hub);
    let reopened = open_hub(&dir);
    assert_eq!(reopened.get_knowledge(&original.doc_id), Some(&updated));
}

#[test]
fn metadata_update_can_clear_optional_fields_and_noop_keeps_revision() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let original = hub
        .remember(
            RememberRequest::new("A dormant checkpoint", "project_facts")
                .confidence(0.5)
                .tag("unique_old_tag")
                .vector(vec![1.0, 0.0]),
        )
        .unwrap()
        .doc
        .unwrap();

    let unchanged = hub
        .update_knowledge_metadata(
            &original.doc_id,
            KnowledgeUpdate::new()
                .category("project_facts")
                .source("unknown")
                .confidence(0.5)
                .tags(["unique_old_tag"])
                .vector(vec![1.0, 0.0]),
        )
        .unwrap();
    assert_eq!(unchanged.revision, 1);
    assert!(unchanged.changes.is_empty());

    let cleared = hub
        .update_knowledge_metadata(
            &original.doc_id,
            KnowledgeUpdate::new()
                .clear_confidence()
                .tags(Vec::<String>::new())
                .clear_vector(),
        )
        .unwrap();
    assert_eq!(cleared.revision, 2);
    assert_eq!(cleared.confidence, None);
    assert!(cleared.tags.is_empty());
    assert_eq!(cleared.vector, None);
    assert!(hub
        .search(
            "unique_old_tag",
            &SearchOptions::default().mode(SearchMode::Bm25)
        )
        .unwrap()
        .is_empty());
    // 清空外部向量后回到本地哈希向量通道。
    let hashed = hub
        .search(
            "dormant",
            &SearchOptions::default().mode(SearchMode::Vector),
        )
        .unwrap();
    assert_eq!(hashed[0].doc_id, original.doc_id);
    assert!(!hashed[0].snippet.is_empty());
}

#[test]
fn invalid_metadata_updates_leave_memory_unchanged() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let original = hub
        .remember(
            RememberRequest::new("The moon is silver", "sky")
                .vector(vec![1.0, 0.0])
                .source("original"),
        )
        .unwrap()
        .doc
        .unwrap();
    hub.remember(RememberRequest::new("The sun is gold", "sky").vector(vec![0.0, 1.0]))
        .unwrap();
    let duplicate = hub
        .remember(RememberRequest::new("The moon is silver", "other_category"))
        .unwrap()
        .doc
        .unwrap();

    for update in [
        KnowledgeUpdate::new().category(" "),
        KnowledgeUpdate::new().confidence(f64::NAN),
        KnowledgeUpdate::new().confidence(1.1),
        KnowledgeUpdate::new().vector(vec![]),
        KnowledgeUpdate::new().vector(vec![1.0, f32::NAN]),
        KnowledgeUpdate::new().vector(vec![1.0, 0.0, 0.0]),
        KnowledgeUpdate::new().category("other_category"),
    ] {
        let err = hub
            .update_knowledge_metadata(&original.doc_id, update)
            .unwrap_err();
        assert!(matches!(err, MemoryError::InvalidInput(_)), "{err:?}");
        assert_eq!(hub.get_knowledge(&original.doc_id), Some(&original));
    }
    assert_eq!(hub.get_knowledge(&duplicate.doc_id), Some(&duplicate));
    let err = hub
        .update_knowledge_metadata("missing", KnowledgeUpdate::new().verified(true))
        .unwrap_err();
    assert!(matches!(err, MemoryError::NotFound(_)));
}
