mod common;

use agfm_core::{
    EvidenceOptions, MemoryError, RememberRequest, RememberStatus, SearchMode, SearchOptions,
};
use common::{open_hub, temp_workspace};

fn ids(hub: &agfm_core::MemoryHub, query: &str, as_of: Option<i64>) -> Vec<String> {
    let mut options = SearchOptions::default().mode(SearchMode::Bm25).top_k(20);
    if let Some(at) = as_of {
        options = options.as_of(at);
    }
    hub.search(query, &options)
        .unwrap()
        .into_iter()
        .map(|hit| hit.doc_id)
        .collect()
}

#[test]
fn valid_interval_boundaries_and_explicit_supersession_shadow_old_claims() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let created = hub
        .remember(
            RememberRequest::new("default color is blue", "ops")
                .doc_id("blue")
                .claim_key(" theme.color ")
                .valid_from(10)
                .valid_until(30),
        )
        .unwrap();
    assert_eq!(created.status, RememberStatus::Created);
    let blue = created.doc.unwrap();
    assert_eq!(blue.claim_key.as_deref(), Some("theme.color"));
    assert_eq!((blue.valid_from, blue.valid_until), (Some(10), Some(30)));
    assert_eq!(blue.supersedes, None);

    assert_eq!(ids(&hub, "default color", None), vec!["blue"]);
    assert!(ids(&hub, "default color", Some(9)).is_empty());
    assert_eq!(ids(&hub, "default color", Some(10)), vec!["blue"]);
    assert_eq!(ids(&hub, "default color", Some(29)), vec!["blue"]);
    assert!(ids(&hub, "default color", Some(30)).is_empty());

    let replacement = hub
        .remember(
            RememberRequest::new("default color is green", "ops")
                .doc_id("green")
                .claim_key("theme.color")
                .valid_from(20)
                .supersedes("blue"),
        )
        .unwrap();
    assert_eq!(replacement.status, RememberStatus::Created);
    assert_eq!(replacement.doc.unwrap().supersedes.as_deref(), Some("blue"));
    // 默认当前视图不再返回已被明确取代的旧主张。
    assert_eq!(ids(&hub, "default color", None), vec!["green"]);
    assert!(ids(&hub, "default color", Some(19))
        .iter()
        .all(|id| id == "blue"));
    assert_eq!(ids(&hub, "default color", Some(19)), vec!["blue"]);
    // valid_from 为含端：在 20 新主张已生效，旧主张在重叠区间也被遮蔽。
    assert_eq!(ids(&hub, "default color", Some(20)), vec!["green"]);
    assert_eq!(ids(&hub, "default color", Some(29)), vec!["green"]);
    assert_eq!(ids(&hub, "default color", Some(30)), vec!["green"]);
    assert_eq!(ids(&hub, "default color", Some(10)), vec!["blue"]);
    assert!(ids(&hub, "default color", Some(9)).is_empty());
    // 旧文档从未被原地改写。
    let old = hub.get_knowledge("blue").unwrap();
    assert_eq!(old.text, "default color is blue");
    assert_eq!(old.valid_until, Some(30));
    assert_eq!(old.revision, 1);
}

#[test]
fn invalid_claim_chains_are_rejected_without_partial_writes() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    assert!(matches!(
        hub.remember(
            RememberRequest::new("orphan time", "ops")
                .doc_id("orphan")
                .valid_from(1)
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(hub.get_knowledge("orphan").is_none());
    for request in [
        RememberRequest::new("empty key", "ops")
            .doc_id("empty")
            .claim_key("  "),
        RememberRequest::new("inverted", "ops")
            .doc_id("inverted")
            .claim_key("slot")
            .valid_from(10)
            .valid_until(10),
        RememberRequest::new("missing from", "ops")
            .doc_id("missing-from")
            .claim_key("slot")
            .supersedes("base"),
    ] {
        assert!(matches!(
            hub.remember(request),
            Err(MemoryError::InvalidInput(_))
        ));
    }
    hub.remember(
        RememberRequest::new("base fact one", "ops")
            .doc_id("base")
            .claim_key("slot")
            .valid_from(10),
    )
    .unwrap();
    hub.create_namespace("other").unwrap();
    hub.remember(
        RememberRequest::new("other slot", "ops")
            .namespace("other")
            .doc_id("other-base")
            .claim_key("slot")
            .valid_from(1),
    )
    .unwrap();
    let attempts = [
        RememberRequest::new("duplicate initial", "ops")
            .doc_id("dup")
            .claim_key("slot")
            .valid_from(5),
        RememberRequest::new("too early", "ops")
            .doc_id("early")
            .claim_key("slot")
            .valid_from(9)
            .supersedes("base"),
        RememberRequest::new("wrong key target", "ops")
            .doc_id("wrong-key")
            .claim_key("different")
            .valid_from(10)
            .supersedes("base"),
        RememberRequest::new("wrong namespace target", "ops")
            .doc_id("wrong-ns")
            .claim_key("slot")
            .valid_from(10)
            .supersedes("other-base"),
        RememberRequest::new("missing target", "ops")
            .doc_id("missing-target")
            .claim_key("slot")
            .valid_from(10)
            .supersedes("ghost"),
    ];
    for request in attempts {
        assert!(matches!(
            hub.remember(request),
            Err(MemoryError::InvalidInput(_))
        ));
    }
    for missing in ["dup", "early", "wrong-key", "wrong-ns", "missing-target"] {
        assert!(hub.get_knowledge(missing).is_none());
    }
    assert_eq!(hub.get_knowledge("base").unwrap().revision, 1);
    // 只能推进当前链尾。
    hub.remember(
        RememberRequest::new("second fact two", "ops")
            .doc_id("second")
            .claim_key("slot")
            .valid_from(20)
            .supersedes("base"),
    )
    .unwrap();
    assert!(matches!(
        hub.remember(
            RememberRequest::new("branching third", "ops")
                .doc_id("branch")
                .claim_key("slot")
                .valid_from(30)
                .supersedes("base")
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(hub.get_knowledge("branch").is_none());
    // 已存在于本地的 doc_id 只能覆盖，不得同时声称 supersedes。
    assert!(matches!(
        hub.remember(
            RememberRequest::new("overwrite with supersede", "ops")
                .doc_id("second")
                .confirm(true)
                .claim_key("slot")
                .valid_from(30)
                .supersedes("base")
        ),
        Err(MemoryError::InvalidInput(_))
    ));
}

#[test]
fn expired_tip_does_not_resurrect_old_claim_and_matching_is_scoped_to_namespace() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(
        RememberRequest::new("cache ttl is ten", "ops")
            .doc_id("one")
            .claim_key("cache.ttl")
            .valid_from(0)
            .valid_until(10),
    )
    .unwrap();
    hub.remember(
        RememberRequest::new("cache ttl is twenty", "ops")
            .doc_id("two")
            .claim_key("cache.ttl")
            .valid_from(20)
            .valid_until(25)
            .supersedes("one"),
    )
    .unwrap();
    assert_eq!(ids(&hub, "cache ttl", Some(9)), vec!["one"]);
    assert!(ids(&hub, "cache ttl", Some(10)).is_empty());
    assert!(ids(&hub, "cache ttl", Some(19)).is_empty());
    assert_eq!(ids(&hub, "cache ttl", Some(20)), vec!["two"]);
    assert_eq!(ids(&hub, "cache ttl", Some(24)), vec!["two"]);
    assert!(ids(&hub, "cache ttl", Some(25)).is_empty());
    // 已生效的取代永久遮蔽旧值；新值过期不等于旧值复活。
    assert!(ids(&hub, "cache ttl", Some(100)).is_empty());
    assert_eq!(ids(&hub, "cache ttl", None), vec!["two"]);

    hub.create_namespace("beta").unwrap();
    hub.remember(
        RememberRequest::new("cache ttl beta is ninety", "ops")
            .namespace("beta")
            .doc_id("beta-ttl")
            .claim_key("cache.ttl")
            .valid_from(0)
            .valid_until(25),
    )
    .unwrap();
    let both_namespaces = ids(&hub, "cache ttl", Some(24));
    assert!(both_namespaces.contains(&"two".to_string()));
    assert!(both_namespaces.contains(&"beta-ttl".to_string()));
    assert!(!both_namespaces.contains(&"one".to_string()));
    let mut options = SearchOptions::default()
        .mode(SearchMode::Bm25)
        .top_k(20)
        .namespace("beta")
        .as_of(24);
    let hits = hub.search("cache ttl", &options).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].doc_id, "beta-ttl");
    options = options.as_of(100);
    assert!(hub.search("cache ttl", &options).unwrap().is_empty());
}

#[test]
fn evidence_recall_respects_as_of_for_knowledge_and_passages() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(
        RememberRequest::new("nebula channel uses one port", "ops")
            .doc_id("nebula-one")
            .claim_key("nebula.port")
            .valid_from(0)
            .valid_until(20),
    )
    .unwrap();
    hub.remember(
        RememberRequest::new("nebula channel uses two port", "ops")
            .doc_id("nebula-two")
            .claim_key("nebula.port")
            .valid_from(20)
            .supersedes("nebula-one"),
    )
    .unwrap();
    let base = EvidenceOptions::new(10_000);
    let current = hub.recall_evidence("nebula channel", &base).unwrap();
    assert!(current
        .items
        .iter()
        .all(|item| item.citation.document_id.as_deref() != Some("nebula-one")));
    assert!(current
        .items
        .iter()
        .any(|item| item.citation.document_id.as_deref() == Some("nebula-two")));
    let past = hub
        .recall_evidence("nebula channel", &base.clone().as_of(10))
        .unwrap();
    assert!(past
        .items
        .iter()
        .any(|item| item.citation.document_id.as_deref() == Some("nebula-one")));
    assert!(past
        .items
        .iter()
        .all(|item| item.citation.document_id.as_deref() != Some("nebula-two")));
    let future = hub
        .recall_evidence(
            "nebula channel",
            &base
                .clone()
                .as_of(100)
                .include_graph(false)
                .include_episodes(false)
                .include_passages(false),
        )
        .unwrap();
    // two 无 valid_until，在 100 仍有效；one 已被取代。
    assert!(future
        .items
        .iter()
        .all(|item| item.citation.document_id.as_deref() != Some("nebula-one")));
    assert!(future
        .items
        .iter()
        .any(|item| item.citation.document_id.as_deref() == Some("nebula-two")));
}

#[test]
fn crossing_timeline_does_not_revive_or_degenerate_on_boundary() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.remember(
        RememberRequest::new("threshold is five", "ops")
            .doc_id("zero")
            .claim_key("threshold")
            .valid_from(i64::MIN),
    )
    .unwrap();
    hub.remember(
        RememberRequest::new("threshold is six", "ops")
            .doc_id("one")
            .claim_key("threshold")
            .valid_from(i64::MAX - 1)
            .valid_until(i64::MAX)
            .supersedes("zero"),
    )
    .unwrap();
    assert_eq!(ids(&hub, "threshold", Some(i64::MIN)), vec!["zero"]);
    assert!(ids(&hub, "threshold", Some(i64::MAX)).is_empty());
    assert!(hub.get_knowledge("zero").is_some());
}

#[test]
fn claim_timeline_follows_supersedes_chain_not_lexical_order_and_handles_absent_slots() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    // 相同生效时刻：按取代链而不是 doc_id 字典序排列。
    hub.remember(
        RememberRequest::new("timeline value first", "ops")
            .doc_id("z-first")
            .claim_key(" timeline.order ")
            .valid_from(10),
    )
    .unwrap();
    hub.remember(
        RememberRequest::new("timeline value second", "ops")
            .doc_id("a-second")
            .claim_key("timeline.order")
            .valid_from(10)
            .supersedes("z-first"),
    )
    .unwrap();
    let timeline = hub.claim_timeline("default", "timeline.order").unwrap();
    assert_eq!(timeline.len(), 2);
    assert_eq!(timeline[0].doc_id, "z-first");
    assert_eq!(timeline[0].superseded_by.as_deref(), Some("a-second"));
    assert_eq!(timeline[1].doc_id, "a-second");
    assert_eq!(timeline[1].supersedes.as_deref(), Some("z-first"));
    assert_eq!(timeline[1].superseded_by, None);
    assert_eq!(timeline[0].valid_from, Some(10));
    assert_eq!(timeline[0].text, "timeline value first");
    assert!(hub
        .claim_timeline("default", "missing.slot")
        .unwrap()
        .is_empty());
    assert!(matches!(
        hub.claim_timeline("default", "  "),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.claim_timeline("bad/name", "timeline.order"),
        Err(MemoryError::InvalidInput(_))
    ));
}
