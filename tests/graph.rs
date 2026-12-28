//! 概念关系图（0.5）：概念 / 关系、知识与概念引用、有界多跳联想、命名空间与生命周期过滤。

mod common;

use std::fs;

use agfm_core::{
    AccessAuditKind, AccessRight, AssociationOptions, ConceptRequest, GrantRequest,
    KnowledgeUpdate, LifecycleStatus, MemoryError, MemoryHub, RelationRequest, RememberRequest,
};
use common::{open_hub, temp_workspace};
use serde_json::{json, Value};

fn concept(
    hub: &mut MemoryHub,
    concept_id: &str,
    namespace: &str,
    name: &str,
) -> agfm_core::Concept {
    hub.upsert_concept(ConceptRequest::new(concept_id, name).namespace(namespace))
        .unwrap()
}

fn relate(hub: &mut MemoryHub, from: &str, to: &str, kind: &str, weight: f64) {
    hub.relate(RelationRequest::new(from, to, kind).weight(weight))
        .unwrap();
}

fn hit_ids(result: &agfm_core::AssociationResult) -> Vec<String> {
    result
        .knowledge
        .iter()
        .map(|item| item.doc.doc_id.clone())
        .collect()
}

#[test]
fn concept_crud_namespace_aliases_and_validation() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();

    let first = hub
        .upsert_concept(
            ConceptRequest::new(" c1 ", "  Memory Kernel  ")
                .alias("kernel")
                .aliases([" Kernel ", "", "memory", "MEMORY"])
                .description("  stores facts  "),
        )
        .unwrap();
    assert_eq!(first.concept_id, "c1");
    assert_eq!(first.namespace, "default");
    assert_eq!(first.name, "Memory Kernel");
    assert_eq!(first.aliases, vec!["kernel", "memory"]);
    assert_eq!(first.description.as_deref(), Some("stores facts"));
    assert!(!first.created_at.is_empty());
    assert!(!first.updated_at.is_empty());
    let created_at = first.created_at.clone();

    // 同 ID 再次提交是完整替换（保留 created_at），不是新增。
    let replaced = hub
        .upsert_concept(
            ConceptRequest::new("c1", "Memory Core")
                .alias("core")
                .description("   "),
        )
        .unwrap();
    assert_eq!(replaced.created_at, created_at);
    assert_eq!(replaced.name, "Memory Core");
    assert_eq!(replaced.aliases, vec!["core"]);
    assert!(replaced.description.is_none());
    assert_eq!(hub.list_concepts(None).len(), 1);

    // 不能把已有概念移到别的命名空间。
    let err = hub
        .upsert_concept(ConceptRequest::new("c1", "Moved").namespace("alpha"))
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)), "{err:?}");
    assert_eq!(hub.get_concept("c1").unwrap().namespace, "default");

    concept(&mut hub, "c2", "alpha", "Alpha One");
    let c3 = concept(&mut hub, "c3", "default", "Default Two");
    assert_eq!(c3.namespace, "default");
    concept(&mut hub, "c4", "alpha", "Alpha Two");

    // 列表：按 ID 排序 + 命名空间过滤；get 会 trim ID。
    let all: Vec<String> = hub
        .list_concepts(None)
        .into_iter()
        .map(|c| c.concept_id)
        .collect();
    assert_eq!(all, vec!["c1", "c2", "c3", "c4"]);
    let alpha: Vec<String> = hub
        .list_concepts(Some("alpha"))
        .into_iter()
        .map(|c| c.concept_id)
        .collect();
    assert_eq!(alpha, vec!["c2", "c4"]);
    assert_eq!(hub.list_concepts(Some("default")).len(), 2);
    assert_eq!(hub.get_concept(" c2 ").unwrap().name, "Alpha One");
    assert!(hub.get_concept("missing").is_none());
    assert_eq!(hub.concept_count(), 4);
    assert_eq!(hub.relation_count(), 0);
    let stats = hub.concept_stats();
    assert_eq!(stats.get("alpha"), Some(&2));
    assert_eq!(stats.get("default"), Some(&2));
    let hub_stats = hub.stats().unwrap();
    assert_eq!(hub_stats.concepts, 4);
    assert_eq!(hub_stats.relations, 0);
    assert_eq!(hub_stats.concepts_by_namespace.get("alpha"), Some(&2));

    // 参数校验。
    assert!(matches!(
        hub.upsert_concept(ConceptRequest::new(" ", "x")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.upsert_concept(ConceptRequest::new("x", "  ")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.upsert_concept(ConceptRequest::new("x", "Valid").namespace("Bad Name")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.upsert_concept(ConceptRequest::new("x", "Valid").namespace("ghost")),
        Err(MemoryError::InvalidInput(_))
    ));

    // 删除概念会级联删除关系；知识文档上的概念引用保持不变。
    let doc = hub
        .remember(RememberRequest::new("doc referencing c2", "notes").concept("c2"))
        .unwrap()
        .doc
        .unwrap();
    relate(&mut hub, "c2", "c4", "part_of", 0.8);
    relate(&mut hub, "c1", "c3", "related_to", 0.5);
    assert_eq!(hub.relation_count(), 2);
    assert!(hub.remove_concept(" c2 ").unwrap());
    assert!(!hub.remove_concept("c2").unwrap());
    assert!(hub.get_concept("c2").is_none());
    assert_eq!(hub.concept_count(), 3);
    assert_eq!(hub.relation_count(), 1, "引用被删概念的关系应被级联删除");
    assert_eq!(hub.list_relations(None).len(), 1);
    assert_eq!(
        hub.get_knowledge(&doc.doc_id).unwrap().concepts,
        vec!["c2"],
        "知识上的字符串引用保留（变为不可达）"
    );
}

#[test]
fn relation_validation_upsert_weight_and_removal() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    concept(&mut hub, "a", "default", "A");
    concept(&mut hub, "b", "default", "B");
    concept(&mut hub, "c", "default", "C");
    concept(&mut hub, "d", "alpha", "D");

    let relation = hub
        .relate(
            RelationRequest::new(" a ", "b", " depends_on ")
                .weight(0.8)
                .note("  important link  "),
        )
        .unwrap();
    assert_eq!(relation.from, "a");
    assert_eq!(relation.to, "b");
    assert_eq!(relation.kind, "depends_on");
    assert_eq!(relation.weight, 0.8);
    assert_eq!(relation.namespace, "default");
    assert_eq!(relation.note.as_deref(), Some("important link"));
    assert!(relation.relation_id.starts_with("rel_"));
    assert!(!relation.created_at.is_empty());
    let relation_id = relation.relation_id.clone();
    let created_at = relation.created_at.clone();

    // 同一 (from, kind, to) 再次提交是更新权重 / 备注，保留 relation_id 与 created_at。
    let updated = hub
        .relate(
            RelationRequest::new("a", "b", "depends_on")
                .weight(0.25)
                .note("  "),
        )
        .unwrap();
    assert_eq!(updated.relation_id, relation_id);
    assert_eq!(updated.created_at, created_at);
    assert_eq!(updated.weight, 0.25);
    assert!(updated.note.is_none());
    assert_eq!(hub.relation_count(), 1);

    // 同端点不同 kind 是另一条边；方向不同也是另一条边。
    let other_kind = hub
        .relate(RelationRequest::new("a", "b", "blocks"))
        .unwrap();
    assert_ne!(other_kind.relation_id, relation_id);
    assert_eq!(other_kind.weight, 1.0);
    let reverse = hub
        .relate(RelationRequest::new("b", "a", "depends_on"))
        .unwrap();
    assert_ne!(reverse.relation_id, relation_id);
    assert_eq!(hub.relation_count(), 3);
    assert_eq!(hub.list_relations(Some("default")).len(), 3);
    assert_eq!(hub.list_relations(Some("alpha")).len(), 0);
    assert_eq!(hub.get_relation(&relation_id).unwrap().weight, 0.25);
    assert!(hub.get_relation("missing").is_none());

    // 校验：自环、空字段、越界权重、不存在 / 跨命名空间端点。
    assert!(matches!(
        hub.relate(RelationRequest::new("a", "a", "self")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.relate(RelationRequest::new("a", "b", "  ")),
        Err(MemoryError::InvalidInput(_))
    ));
    for bad_weight in [0.0, -0.5, 1.0001, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            hub.relate(RelationRequest::new("a", "b", "k").weight(bad_weight)),
            Err(MemoryError::InvalidInput(_))
        ));
    }
    assert!(matches!(
        hub.relate(RelationRequest::new("a", "missing", "k")),
        Err(MemoryError::NotFound(_))
    ));
    assert!(matches!(
        hub.relate(RelationRequest::new("a", "d", "cross")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert_eq!(hub.relation_count(), 3);

    // 删除按精确 relation_id；不存在返回 false。
    assert!(hub.unrelate(&relation_id).unwrap());
    assert!(!hub.unrelate(&relation_id).unwrap());
    assert!(hub.get_relation(&relation_id).is_none());
    assert_eq!(hub.relation_count(), 2);
    assert!(!hub.unrelate(" ").unwrap());
}

#[test]
fn knowledge_concept_references_remember_update_and_confirm() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let result = hub
        .remember(
            RememberRequest::new("deploy runs on server", "ops")
                .concept(" c1 ")
                .concepts(["c2", "c2", ""]),
        )
        .unwrap();
    let doc = result.doc.unwrap();
    assert_eq!(doc.concepts, vec!["c1", "c2"]);
    assert_eq!(hub.search("deploy", &Default::default()).unwrap().len(), 1);

    // KnowledgeUpdate::concepts 完整替换；重复提交相同集合不涨 revision。
    let updated = hub
        .update_knowledge_metadata(
            &doc.doc_id,
            KnowledgeUpdate::new().concepts(["c3", " c3 ", "c4"]),
        )
        .unwrap();
    assert_eq!(updated.concepts, vec!["c3", "c4"]);
    let revision = updated.revision;
    let same = hub
        .update_knowledge_metadata(&doc.doc_id, KnowledgeUpdate::new().concepts(["c3", "c4"]))
        .unwrap();
    assert_eq!(same.revision, revision);
    let cleared = hub
        .update_knowledge_metadata(&doc.doc_id, KnowledgeUpdate::new().clear_concepts())
        .unwrap();
    assert!(cleared.concepts.is_empty());
    assert_eq!(cleared.revision, revision + 1);

    // 显式 doc_id 的确认覆盖按完整写入语义重置 concepts。
    let first = hub
        .remember(
            RememberRequest::new("the cache is warm", "ops")
                .doc_id("doc-1")
                .concept("old-concept"),
        )
        .unwrap();
    assert_eq!(first.status, agfm_core::RememberStatus::Created);
    assert_eq!(first.doc.unwrap().concepts, vec!["old-concept"]);
    let overwritten = hub
        .remember(
            RememberRequest::new("the cache is cold", "ops")
                .doc_id("doc-1")
                .confirm(true)
                .concepts(["new-concept", "another"]),
        )
        .unwrap();
    assert_eq!(overwritten.status, agfm_core::RememberStatus::Updated);
    let overwritten = overwritten.doc.unwrap();
    assert_eq!(overwritten.concepts, vec!["new-concept", "another"]);
    // 未传 concepts 的确认更新清空旧引用（与 tags 同为完整写入请求）。
    let overwritten = hub
        .remember(
            RememberRequest::new("the cache is frozen", "ops")
                .doc_id("doc-1")
                .confirm(true),
        )
        .unwrap()
        .doc
        .unwrap();
    assert!(overwritten.concepts.is_empty());
}

#[test]
fn associate_weighted_multi_hop_paths_seed_matching_and_bounds() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    concept(&mut hub, "a", "default", "Deployment");
    hub.upsert_concept(
        ConceptRequest::new("a", "Deployment")
            .alias("release")
            .description("ship"),
    )
    .unwrap();
    concept(&mut hub, "b", "default", "Server");
    concept(&mut hub, "c", "default", "Database");
    concept(&mut hub, "d", "default", "Backup");
    concept(&mut hub, "e", "default", "Unrelated");
    relate(&mut hub, "a", "b", "runs_on", 0.8);
    relate(&mut hub, "b", "c", "stores_in", 0.7);
    relate(&mut hub, "c", "d", "backed_up_by", 1.0);
    relate(&mut hub, "a", "e", "mentions", 0.1);

    let result = hub
        .associate("Deployment", &AssociationOptions::default())
        .unwrap();
    assert_eq!(result.query, "Deployment");
    assert_eq!(result.seed_concepts, vec!["a"]);
    let score = |id: &str| {
        result
            .concepts
            .iter()
            .find(|hit| hit.concept.concept_id == id)
            .map(|hit| (hit.score, hit.hops, hit.path.clone()))
    };
    assert_eq!(score("a"), Some((1.0, 0, vec!["a".to_string()])));
    assert_eq!(
        score("b"),
        Some((0.4, 1, vec!["a".to_string(), "b".to_string()]))
    );
    assert_eq!(
        score("c"),
        Some((
            0.14,
            2,
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        ))
    );
    assert_eq!(
        score("e"),
        Some((0.05, 1, vec!["a".to_string(), "e".to_string()]))
    );
    assert!(score("d").is_none(), "默认 max_hops=2，d 在第三跳不可达");
    assert_eq!(
        result
            .concepts
            .iter()
            .map(|hit| hit.score)
            .collect::<Vec<_>>(),
        vec![1.0, 0.4, 0.14, 0.05],
        "按分数降序、同分 ID 升序"
    );

    // 文本种子：别名精确命中 1.0；描述精确命中 1.0；包含只给 0.9。
    assert_eq!(
        hub.associate("release", &AssociationOptions::default())
            .unwrap()
            .seed_concepts,
        vec!["a"]
    );
    assert_eq!(
        hub.associate("ship", &AssociationOptions::default())
            .unwrap()
            .seed_concepts,
        vec!["a"]
    );
    let partial = hub
        .associate("Deployment window", &AssociationOptions::default())
        .unwrap();
    assert_eq!(partial.seed_concepts, vec!["a"]);
    assert_eq!(partial.concepts[0].score, 0.9);

    // max_hops=3 到达 d；min_score 剪枝；显式种子。
    let deeper = hub
        .associate("Deployment", &AssociationOptions::default().max_hops(3))
        .unwrap();
    let d_hit = deeper
        .concepts
        .iter()
        .find(|hit| hit.concept.concept_id == "d")
        .unwrap();
    assert_eq!(d_hit.hops, 3);
    assert_eq!(d_hit.path, vec!["a", "b", "c", "d"]);
    assert_eq!(d_hit.score, 0.07);
    let pruned = hub
        .associate("Deployment", &AssociationOptions::default().min_score(0.2))
        .unwrap();
    assert!(pruned.concepts.iter().all(|hit| hit.score >= 0.2));
    assert!(pruned
        .concepts
        .iter()
        .all(|hit| hit.concept.concept_id != "c"));

    let seeded = hub
        .associate("", &AssociationOptions::default().seed("b").max_hops(1))
        .unwrap();
    let seeded_score = |id: &str| {
        seeded
            .concepts
            .iter()
            .find(|hit| hit.concept.concept_id == id)
            .map(|hit| hit.score)
    };
    assert_eq!(seeded.seed_concepts, vec!["b"]);
    assert_eq!(seeded_score("b"), Some(1.0));
    assert_eq!(seeded_score("a"), Some(0.4));
    assert_eq!(seeded_score("c"), Some(0.35));

    // 关系类型过滤只影响遍历，不过滤种子本身。
    let filtered = hub
        .associate(
            "Deployment",
            &AssociationOptions::default().relation_kind("runs_on"),
        )
        .unwrap();
    let ids: Vec<&str> = filtered
        .concepts
        .iter()
        .map(|hit| hit.concept.concept_id.as_str())
        .collect();
    assert_eq!(ids, vec!["a", "b"]);

    // 没有种子 / 无匹配文本 → 空结果；显式种子不存在 → NotFound。
    assert!(hub
        .associate("zzzz", &AssociationOptions::default())
        .unwrap()
        .concepts
        .is_empty());
    assert!(hub
        .associate("", &AssociationOptions::default())
        .unwrap()
        .seed_concepts
        .is_empty());
    assert!(matches!(
        hub.associate("", &AssociationOptions::default().seed("missing")),
        Err(MemoryError::NotFound(_))
    ));

    // 参数校验。
    for options in [
        AssociationOptions::default().max_hops(0),
        AssociationOptions::default().max_hops(9),
        AssociationOptions::default().top_k(0),
        AssociationOptions::default().hop_decay(0.0),
        AssociationOptions::default().hop_decay(1.5),
        AssociationOptions::default().hop_decay(f64::NAN),
        AssociationOptions::default().min_score(-0.1),
        AssociationOptions::default().min_score(1.1),
        AssociationOptions::default().relation_kind("  "),
        AssociationOptions::default().seed(" "),
        AssociationOptions::default().namespace("Bad Name"),
    ] {
        assert!(matches!(
            hub.associate("Deployment", &options),
            Err(MemoryError::InvalidInput(_))
        ));
    }

    // 结果缓存按图 / 知识变更代次失效：图新增直达关系后，旧的两跳结果不能复用。
    let cache_options = AssociationOptions::default();
    let warm = hub.associate("Deployment", &cache_options).unwrap();
    assert!(warm
        .concepts
        .iter()
        .all(|hit| hit.concept.concept_id != "d"));
    assert_eq!(hub.associate("Deployment", &cache_options).unwrap(), warm);
    hub.relate(RelationRequest::new("a", "d", "shortcut").weight(0.9))
        .unwrap();
    let after_graph_change = hub.associate("Deployment", &cache_options).unwrap();
    assert!(after_graph_change
        .concepts
        .iter()
        .any(|hit| hit.concept.concept_id == "d"));
    assert_ne!(after_graph_change, warm);

    // 知识引用 / 删除也改变联查结果；负结果和已有命中都不能在变更后复用。
    let linked = hub
        .remember(RememberRequest::new("Deployment cache runbook", "ops").concepts(["a"]))
        .unwrap()
        .doc
        .unwrap();
    let with_knowledge = hub.associate("Deployment", &cache_options).unwrap();
    assert!(with_knowledge
        .knowledge
        .iter()
        .any(|item| item.doc.doc_id == linked.doc_id));
    assert_eq!(
        hub.associate("Deployment", &cache_options).unwrap(),
        with_knowledge
    );
    assert!(hub.remove_knowledge(&linked.doc_id).unwrap());
    let after_knowledge_change = hub.associate("Deployment", &cache_options).unwrap();
    assert!(after_knowledge_change
        .knowledge
        .iter()
        .all(|item| item.doc.doc_id != linked.doc_id));
    assert_ne!(after_knowledge_change, with_knowledge);
}

#[test]
fn associate_filters_knowledge_by_namespace_lifecycle_and_topk() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.create_namespace("beta").unwrap();
    concept(&mut hub, "deploy", "alpha", "Deploy");
    concept(&mut hub, "server", "alpha", "Server");
    concept(&mut hub, "beta-topic", "beta", "Beta Topic");
    relate(&mut hub, "deploy", "server", "runs_on", 0.8);

    let remember = |hub: &mut MemoryHub, text: &str, namespace: &str, concepts: &[&str]| {
        hub.remember(
            RememberRequest::new(text, "ops")
                .namespace(namespace)
                .concepts(concepts.iter().copied()),
        )
        .unwrap()
        .doc
        .unwrap()
        .doc_id
    };
    let a_deploy = remember(&mut hub, "Deploy is ready", "alpha", &["deploy"]);
    let a_server = remember(&mut hub, "Server is racked", "alpha", &["server"]);
    let a_both = remember(
        &mut hub,
        "Deploy and server notes",
        "alpha",
        &["server", "deploy"],
    );
    let a_archived = remember(&mut hub, "Old deploy archived", "alpha", &["deploy"]);
    let a_unknown = remember(
        &mut hub,
        "Talks about a missing concept",
        "alpha",
        &["missing"],
    );
    let b_topic = remember(&mut hub, "Beta topic notes", "beta", &["beta-topic"]);
    let b_cross = remember(
        &mut hub,
        "Beta doc referencing alpha deploy",
        "beta",
        &["deploy"],
    );
    hub.update_knowledge_metadata(&a_archived, KnowledgeUpdate::new().archive())
        .unwrap();

    let result = hub
        .associate(
            "Deploy",
            &AssociationOptions::default().namespace("alpha").top_k(10),
        )
        .unwrap();
    assert_eq!(result.seed_concepts, vec!["deploy"]);
    let ids = hit_ids(&result);
    assert_eq!(
        ids,
        vec![a_both.clone(), a_deploy.clone(), a_server.clone()]
    );
    let by_id = |id: &str| {
        result
            .knowledge
            .iter()
            .find(|item| item.doc.doc_id == id)
            .unwrap()
    };
    assert!((by_id(&a_deploy).score - 1.0).abs() < 1e-9);
    assert_eq!(by_id(&a_deploy).matched_concepts, vec!["deploy"]);
    assert!((by_id(&a_server).score - 0.4).abs() < 1e-9);
    let both = by_id(&a_both);
    assert!((both.score - 1.0).abs() < 1e-9);
    assert_eq!(both.matched_concepts, vec!["deploy", "server"]);
    assert!(result
        .knowledge
        .iter()
        .all(|item| item.doc.doc_id != a_archived));
    assert!(result
        .knowledge
        .iter()
        .all(|item| item.doc.doc_id != a_unknown));
    assert!(result
        .knowledge
        .iter()
        .all(|item| item.doc.doc_id != b_topic));
    assert!(result
        .knowledge
        .iter()
        .all(|item| item.doc.doc_id != b_cross));

    // include_archived(true) 才包含 Archive 知识。
    let with_archive = hub
        .associate(
            "Deploy",
            &AssociationOptions::default()
                .namespace("alpha")
                .include_archived(true),
        )
        .unwrap();
    assert_eq!(
        with_archive
            .knowledge
            .iter()
            .find(|item| item.doc.doc_id == a_archived)
            .unwrap()
            .doc
            .status,
        LifecycleStatus::Archived
    );

    // top_k 只截断最终知识，不截断概念路径；按分数降序、同分 doc_id 升序。
    let top1 = hub
        .associate(
            "Deploy",
            &AssociationOptions::default().namespace("alpha").top_k(1),
        )
        .unwrap();
    assert_eq!(top1.knowledge.len(), 1);
    let mut expected_sorted = [
        (a_both.clone(), 1.0_f64),
        (a_deploy.clone(), 1.0_f64),
        (a_server.clone(), 0.4_f64),
    ];
    expected_sorted.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.cmp(&right.0))
    });
    assert_eq!(top1.knowledge[0].doc.doc_id, expected_sorted[0].0);
    assert!(top1
        .concepts
        .iter()
        .any(|hit| hit.concept.concept_id == "server"));

    // 命名空间过滤：beta 查询只遍历 beta；跨命名空间概念引用（beta 文档引用 alpha 概念）绝不匹配。
    let beta = hub
        .associate(
            "Beta Topic",
            &AssociationOptions::default()
                .namespace("beta")
                .include_archived(true),
        )
        .unwrap();
    assert_eq!(hit_ids(&beta), vec![b_topic.clone()]);
    let alpha_cross = hub
        .associate(
            "Deploy",
            &AssociationOptions::default()
                .namespace("beta")
                .include_archived(true),
        )
        .unwrap();
    assert!(alpha_cross.seed_concepts.is_empty());
    assert!(alpha_cross.knowledge.is_empty());
    // 宿主全权、不限定命名空间时，beta 文档仍不能借用 alpha 概念匹配。
    let host_all = hub
        .associate("Deploy", &AssociationOptions::default().top_k(100))
        .unwrap();
    assert!(host_all
        .knowledge
        .iter()
        .all(|item| item.doc.doc_id != b_cross));
    assert!(host_all
        .knowledge
        .iter()
        .all(|item| item.doc.doc_id != b_topic));
}

#[test]
fn graph_session_access_is_namespace_scoped() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    hub.upsert_concept(
        ConceptRequest::new("alpha-deploy", "Alpha Deploy")
            .namespace("alpha")
            .alias("deploy"),
    )
    .unwrap();
    concept(&mut hub, "alpha-server", "alpha", "Alpha Server");
    let alpha_relation = hub
        .relate(RelationRequest::new("alpha-deploy", "alpha-server", "runs_on").weight(0.8))
        .unwrap();
    hub.upsert_concept(ConceptRequest::new("default-deploy", "Default Deploy").alias("deploy"))
        .unwrap();
    concept(&mut hub, "default-server", "default", "Default Server");
    let default_relation = hub
        .relate(RelationRequest::new("default-deploy", "default-server", "runs_on").weight(0.8))
        .unwrap();
    let alpha_doc = hub
        .remember(
            RememberRequest::new("alpha deploy note", "ops")
                .namespace("alpha")
                .concept("alpha-deploy"),
        )
        .unwrap()
        .doc
        .unwrap()
        .doc_id;
    let default_doc = hub
        .remember(RememberRequest::new("default deploy note", "ops").concept("default-deploy"))
        .unwrap()
        .doc
        .unwrap()
        .doc_id;

    let reader = hub
        .grant_capability(
            GrantRequest::new("graph-alpha-reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&reader.token).unwrap();
        assert_eq!(
            session
                .get_concept("alpha-deploy")
                .unwrap()
                .unwrap()
                .namespace,
            "alpha"
        );
        let err = session.get_concept("default-deploy").unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        assert!(session.get_concept("missing").unwrap().is_none());
        let listed: Vec<String> = session
            .list_concepts()
            .into_iter()
            .map(|concept| concept.concept_id)
            .collect();
        assert_eq!(listed, vec!["alpha-deploy", "alpha-server"]);
        let relations = session.list_relations();
        assert_eq!(relations.len(), 1);
        assert_eq!(relations[0].relation_id, alpha_relation.relation_id);
        assert_eq!(
            session
                .get_relation(&alpha_relation.relation_id)
                .unwrap()
                .unwrap()
                .namespace,
            "alpha"
        );
        let err = session
            .get_relation(&default_relation.relation_id)
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");

        // 文本种子只匹配可读命名空间；默认关系的路径 / 知识不会泄漏。
        let result = session
            .associate("deploy", &AssociationOptions::default())
            .unwrap();
        assert_eq!(result.seed_concepts, vec!["alpha-deploy"]);
        assert!(result
            .concepts
            .iter()
            .all(|hit| hit.concept.namespace == "alpha"));
        assert!(result
            .concepts
            .iter()
            .all(|hit| hit.concept.concept_id != "default-deploy"));
        assert_eq!(hit_ids(&result), vec![alpha_doc.clone()]);
        assert!(!result
            .knowledge
            .iter()
            .any(|item| item.doc.doc_id == default_doc));
        assert!(result
            .concepts
            .iter()
            .any(|hit| hit.concept.concept_id == "alpha-server"));

        // 显式种子越界与不存在同样 NotFound，不泄露存在性。
        let err = session
            .associate("", &AssociationOptions::default().seed("default-deploy"))
            .unwrap_err();
        assert!(matches!(err, MemoryError::NotFound(_)), "{err:?}");
        let err = session
            .associate("", &AssociationOptions::default().seed("missing"))
            .unwrap_err();
        assert!(matches!(err, MemoryError::NotFound(_)), "{err:?}");
        // 指定未授权命名空间 → PermissionDenied。
        let err = session
            .associate(
                "deploy",
                &AssociationOptions::default().namespace("default"),
            )
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");

        // 只读令牌不能写图。
        let err = session
            .upsert_concept(ConceptRequest::new("alpha-new", "New").namespace("alpha"))
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let err = session
            .relate(RelationRequest::new(
                "alpha-deploy",
                "alpha-server",
                "other",
            ))
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let err = session.unrelate(&alpha_relation.relation_id).unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let err = session.remove_concept("alpha-server").unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
    }

    let writer = hub
        .grant_capability(
            GrantRequest::new("graph-alpha-writer")
                .right(AccessRight::Write)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&writer.token).unwrap();
        let new_concept = session
            .upsert_concept(ConceptRequest::new("alpha-new", "Alpha New").namespace("alpha"))
            .unwrap();
        assert_eq!(new_concept.namespace, "alpha");
        let err = session
            .upsert_concept(ConceptRequest::new("nope", "Nope"))
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let link = session
            .relate(RelationRequest::new("alpha-deploy", "alpha-new", "uses").weight(0.5))
            .unwrap();
        assert_eq!(link.namespace, "alpha");
        // alpha 的写令牌不能把边接到隐藏的 default 概念上：按脱敏越权拒绝，不泄露目标 namespace。
        let err = session
            .relate(RelationRequest::new(
                "alpha-deploy",
                "default-server",
                "uses",
            ))
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        assert!(!err.to_string().contains("default"), "{err}");
        assert!(session.get_relation(&link.relation_id).unwrap().is_some());
        // 删概念会级联删除 alpha 内的新边。
        assert!(session.remove_concept("alpha-new").unwrap());
        assert!(session.get_relation(&link.relation_id).unwrap().is_none());
        // 不能借道写入 / 改动 default 命名空间的图。
        let err = session.unrelate(&default_relation.relation_id).unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let err = session.remove_concept("default-server").unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
    }

    let events = hub.access_audit().unwrap();
    assert!(events
        .iter()
        .any(|event| event.kind == AccessAuditKind::Denied
            && event.namespace.as_deref() == Some("default")));
    // default 的图与文档没有被越权操作改动。
    assert_eq!(
        hub.get_concept("default-deploy").unwrap().name,
        "Default Deploy"
    );
    assert_eq!(hub.list_relations(Some("alpha")).len(), 1);
    assert_eq!(
        hub.get_knowledge(&default_doc).unwrap().concepts,
        vec!["default-deploy"]
    );
}

#[test]
fn graph_persists_clear_all_and_is_doctor_checked() {
    let dir = temp_workspace();
    {
        let mut hub = open_hub(&dir);
        hub.create_namespace("alpha").unwrap();
        concept(&mut hub, "persisted", "alpha", "Persisted Concept");
        concept(&mut hub, "persisted-two", "alpha", "Persisted Two");
        relate(&mut hub, "persisted", "persisted-two", "connected_to", 0.6);
        hub.remember(
            RememberRequest::new("a doc linked to persisted concept", "notes")
                .namespace("alpha")
                .concept("persisted"),
        )
        .unwrap();
        hub.close().unwrap();
        let meta: Value =
            serde_json::from_slice(&fs::read(dir.path().join("meta.json")).unwrap()).unwrap();
        assert_eq!(meta["schema_version"], json!(6));
        assert_eq!(agfm_core::SCHEMA_VERSION, 6);
        let graph_file: Value =
            serde_json::from_slice(&fs::read(dir.path().join("graph").join("graph.json")).unwrap())
                .unwrap();
        assert_eq!(graph_file["format"], "agfm-concept-graph");
        assert_eq!(graph_file["version"], 1);
        assert_eq!(graph_file["concepts"].as_object().unwrap().len(), 2);
        assert_eq!(graph_file["relations"].as_object().unwrap().len(), 1);
    }
    {
        let mut hub = open_hub(&dir);
        assert_eq!(
            hub.get_concept("persisted").unwrap().name,
            "Persisted Concept"
        );
        assert_eq!(hub.relation_count(), 1);
        assert_eq!(
            hub.associate("Persisted Concept", &AssociationOptions::default())
                .unwrap()
                .knowledge
                .len(),
            1
        );
        // clear_all 纳入 graph 目录并清空内存图。
        let _ = hub.clear_all().unwrap();
        assert_eq!(hub.concept_count(), 0);
        assert_eq!(hub.relation_count(), 0);
        assert!(hub.list_concepts(None).is_empty());
        assert!(hub.list_relations(None).is_empty());
        assert!(hub
            .associate("Persisted", &AssociationOptions::default())
            .unwrap()
            .concepts
            .is_empty());
        // 清空后仍可继续写图。
        concept(&mut hub, "after-clear", "alpha", "After Clear");
        assert_eq!(hub.concept_count(), 1);
        hub.close().unwrap();
    }
    {
        let mut hub = open_hub(&dir);
        assert!(hub.get_concept("after-clear").is_some());
        assert!(hub.get_concept("persisted").is_none());
        assert_eq!(hub.stats().unwrap().concepts, 1);
        assert_eq!(hub.stats().unwrap().relations, 0);
        hub.close().unwrap();
    }

    // 手工破坏图文件：doctor 报告 graph 层问题，open 拒绝（fail-closed）。
    let graph_path = dir.path().join("graph").join("graph.json");
    let mut graph: Value = serde_json::from_slice(&fs::read(&graph_path).unwrap()).unwrap();
    assert!(
        graph["relations"].as_object().unwrap().is_empty(),
        "clear_all 后没有残留关系: {}",
        graph["relations"]
    );
    // 加一条引用不存在概念的非法关系。
    let digest = agfm_core::util::sha256_hex("alpha\nafter-clear\nbroken\nmissing");
    let bogus_id = format!("rel_{}", &digest[..24]);
    graph["relations"][bogus_id.as_str()] = json!({
        "relation_id": bogus_id,
        "namespace": "alpha",
        "from": "after-clear",
        "to": "missing",
        "kind": "broken",
        "weight": 1.0,
        "created_at": "2026-12-27T00:00:00+08:00",
        "updated_at": "2026-12-27T00:00:00+08:00"
    });
    fs::write(&graph_path, serde_json::to_vec_pretty(&graph).unwrap()).unwrap();
    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(!report.healthy);
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "graph" && issue.message.contains("不存在")));
    assert!(matches!(
        MemoryHub::open(dir.path()),
        Err(MemoryError::Corrupt(_))
    ));
}
