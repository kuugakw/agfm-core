use agfm_core::{
    AccessRight, BatchOutcome, BatchWrite, ConceptRequest, GrantRequest, MemoryError, MemoryHub,
    RelationRequest,
};

#[test]
fn graph_operations_join_batch_and_roll_back_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (old_relation_id, new_relation_id) = {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.upsert_concept(ConceptRequest::new("alpha", "Alpha"))
            .unwrap();
        hub.upsert_concept(ConceptRequest::new("beta", "Beta"))
            .unwrap();
        let old_relation = hub
            .relate(RelationRequest::new("alpha", "beta", "depends_on"))
            .unwrap();

        let report = hub
            .write_batch(vec![
                BatchWrite::UpsertConcept(ConceptRequest::new("gamma", "Gamma")),
                BatchWrite::Relate(RelationRequest::new("gamma", "alpha", "supports")),
                BatchWrite::Unrelate {
                    relation_id: old_relation.relation_id.clone(),
                },
                BatchWrite::RemoveConcept {
                    concept_id: "beta".to_string(),
                },
                BatchWrite::RemoveConcept {
                    concept_id: "missing_concept".to_string(),
                },
                BatchWrite::Unrelate {
                    relation_id: "missing_relation".to_string(),
                },
            ])
            .unwrap();
        assert_eq!(report.outcomes.len(), 6);
        assert!(matches!(
            &report.outcomes[0],
            BatchOutcome::ConceptUpserted { concept } if concept.concept_id == "gamma"
        ));
        assert!(matches!(
            &report.outcomes[1],
            BatchOutcome::RelationRelated { relation }
                if relation.from == "gamma" && relation.to == "alpha" && relation.kind == "supports"
        ));
        assert!(matches!(
            &report.outcomes[2],
            BatchOutcome::RelationUnrelated { relation_id, removed: true } if relation_id == &old_relation.relation_id
        ));
        assert!(matches!(
            &report.outcomes[3],
            BatchOutcome::ConceptRemoved { concept_id, removed: true } if concept_id == "beta"
        ));
        assert!(matches!(
            &report.outcomes[4],
            BatchOutcome::ConceptRemoved { concept_id, removed: false } if concept_id == "missing_concept"
        ));
        assert!(matches!(
            &report.outcomes[5],
            BatchOutcome::RelationUnrelated { relation_id, removed: false } if relation_id == "missing_relation"
        ));
        assert!(hub.get_concept("gamma").is_some());
        assert!(hub.get_concept("beta").is_none());
        let relations = hub.list_relations(None);
        assert_eq!(relations.len(), 1);
        let new_relation_id = relations[0].relation_id.clone();
        assert_eq!(relations[0].from, "gamma");
        assert_eq!(relations[0].to, "alpha");

        // 批内先写概念 / 删除概念，随后关系引用缺失端点失败：整批图与知识 / Episode 一起回滚。
        let failed = hub.write_batch(vec![
            BatchWrite::UpsertConcept(ConceptRequest::new("rolled_back", "Rolled Back")),
            BatchWrite::RemoveConcept {
                concept_id: "gamma".to_string(),
            },
            BatchWrite::Relate(RelationRequest::new("rolled_back", "missing", "depends_on")),
        ]);
        assert!(matches!(failed, Err(MemoryError::NotFound(_))));
        assert!(hub.get_concept("rolled_back").is_none());
        assert!(hub.get_concept("gamma").is_some());
        assert!(hub.get_relation(&new_relation_id).is_some());
        assert_eq!(hub.list_relations(None).len(), 1);

        // 令牌作用域的 write_batch 逐项预检图权限：权限内可批写，越权项让整批在落盘前拒绝。
        hub.create_namespace("other").unwrap();
        hub.upsert_concept(
            ConceptRequest::new("other_concept", "Other Concept").namespace("other"),
        )
        .unwrap();
        hub.upsert_concept(ConceptRequest::new("other_two", "Other Two").namespace("other"))
            .unwrap();
        let other_relation = hub
            .relate(RelationRequest::new(
                "other_concept",
                "other_two",
                "depends_on",
            ))
            .unwrap();
        let grant = hub
            .grant_capability(
                GrantRequest::new("graph-scoped")
                    .right(AccessRight::Write)
                    .namespace("default"),
            )
            .unwrap();
        let mut session = hub.session(&grant.token).unwrap();
        let allowed = session
            .write_batch(vec![
                BatchWrite::UpsertConcept(ConceptRequest::new("token_graph", "Scoped Graph")),
                BatchWrite::Relate(RelationRequest::new("token_graph", "gamma", "references")),
            ])
            .unwrap();
        assert_eq!(allowed.outcomes.len(), 2);
        assert!(matches!(
            &allowed.outcomes[0],
            BatchOutcome::ConceptUpserted { concept } if concept.concept_id == "token_graph"
        ));
        assert!(matches!(
            &allowed.outcomes[1],
            BatchOutcome::RelationRelated { relation }
                if relation.from == "token_graph" && relation.to == "gamma"
        ));
        let denied = session.write_batch(vec![
            BatchWrite::UpsertConcept(ConceptRequest::new("token_rollback", "Scoped Rollback")),
            BatchWrite::RemoveConcept {
                concept_id: "other_concept".to_string(),
            },
        ]);
        assert!(matches!(denied, Err(MemoryError::PermissionDenied(_))));
        let denied_relate = session.write_batch(vec![
            BatchWrite::UpsertConcept(ConceptRequest::new(
                "token_relate_rollback",
                "Scoped Relate Rollback",
            )),
            BatchWrite::Relate(RelationRequest::new("other_concept", "gamma", "depends_on")),
        ]);
        assert!(matches!(
            denied_relate,
            Err(MemoryError::PermissionDenied(_))
        ));
        let denied_unrelate = session.write_batch(vec![
            BatchWrite::UpsertConcept(ConceptRequest::new(
                "token_unrelate_rollback",
                "Scoped Unrelate Rollback",
            )),
            BatchWrite::Unrelate {
                relation_id: other_relation.relation_id.clone(),
            },
        ]);
        assert!(matches!(
            denied_unrelate,
            Err(MemoryError::PermissionDenied(_))
        ));
        drop(session);
        assert!(hub.get_concept("token_graph").is_some());
        assert!(hub.get_concept("token_rollback").is_none());
        assert!(hub.get_concept("token_relate_rollback").is_none());
        assert!(hub.get_concept("token_unrelate_rollback").is_none());
        assert!(hub.get_concept("other_concept").is_some());
        assert!(hub.get_relation(&other_relation.relation_id).is_some());

        (old_relation.relation_id, new_relation_id)
    };

    let hub = MemoryHub::open(dir.path()).unwrap();
    assert!(hub.get_concept("gamma").is_some());
    assert!(hub.get_concept("beta").is_none());
    assert!(hub.get_concept("rolled_back").is_none());
    assert!(hub.get_concept("token_graph").is_some());
    assert!(hub.get_concept("token_rollback").is_none());
    assert!(hub.get_concept("token_relate_rollback").is_none());
    assert!(hub.get_concept("token_unrelate_rollback").is_none());
    assert!(hub.get_concept("other_concept").is_some());
    assert!(hub.get_relation(&old_relation_id).is_none());
    assert_eq!(hub.list_relations(Some("default")).len(), 2);
    assert_eq!(hub.list_relations(Some("other")).len(), 1);
    let persisted = hub.get_relation(&new_relation_id).unwrap();
    assert_eq!(persisted.from, "gamma");
    assert_eq!(persisted.to, "alpha");
}
