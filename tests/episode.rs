//! 通用事件记忆（0.4）：Episode 记录 / 检索 / 撤回 / 更正 / 显式巩固 / 访问边界 / 持久化。

mod common;

use std::fs;

use agfm_core::{
    AccessAuditKind, AccessRight, ConflictReason, ConsolidationOutcome, ConsolidationPolicy,
    Episode, EpisodeRequest, EpisodeRole, EpisodeSearchOptions, EpisodeStatus, GrantRequest,
    MemoryError, MemoryHub, RememberRequest, RememberStatus, SearchOptions,
};
use common::{open_hub, temp_workspace};
use serde_json::{json, Value};

fn record(hub: &mut MemoryHub, request: EpisodeRequest) -> Episode {
    hub.record_episode(request).unwrap()
}

#[test]
fn record_get_list_and_validation() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let episode = record(
        &mut hub,
        EpisodeRequest::new(10, "  用户 提到 部署窗口  ")
            .episode_id("evt-1")
            .namespace("alpha")
            .kind("dialogue")
            .participant("alice")
            .role("bob", EpisodeRole::Patient)
            .location(" control-room ")
            .importance(4)
            .tag("deploy")
            .source("chat:7")
            .details(json!({"turn": 7})),
    );
    assert_eq!(episode.episode_id, "evt-1");
    assert_eq!(episode.namespace, "alpha");
    assert_eq!(episode.occurred_at, 10);
    assert_eq!(episode.summary, "用户 提到 部署窗口");
    assert_eq!(episode.kind, "dialogue");
    assert_eq!(episode.participants, vec!["alice", "bob"]);
    assert_eq!(
        episode.participant_roles,
        vec![agfm_core::EpisodeParticipantRole::new(
            "bob",
            EpisodeRole::Patient
        )]
    );
    assert_eq!(episode.location.as_deref(), Some("control-room"));
    assert_eq!(episode.importance, 4);
    assert_eq!(episode.tags, vec!["deploy"]);
    assert_eq!(episode.source.as_deref(), Some("chat:7"));
    assert_eq!(episode.details, Some(json!({"turn": 7})));
    assert_eq!(episode.status, EpisodeStatus::Active);
    assert_eq!(episode.revision, 1);
    assert!(episode.superseded_by.is_none());
    assert!(episode.supersedes.is_none());
    assert!(!episode.recorded_at.is_empty());

    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "   ")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "x").kind("  ")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "x").importance(0)),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "x").importance(6)),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "x").participant(" ")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "x").tag("")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "x").source(" ")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "x").namespace("Bad Name")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(1, "x").namespace("ghost")),
        Err(MemoryError::InvalidInput(_))
    ));
    // 只追加：显式 ID 已存在时绝不覆盖原文。
    let err = hub
        .record_episode(
            EpisodeRequest::new(99, "试图覆盖")
                .episode_id("evt-1")
                .namespace("alpha"),
        )
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));
    assert_eq!(
        hub.get_episode("evt-1").unwrap().summary,
        "用户 提到 部署窗口"
    );
    assert_eq!(hub.episode_count(), 1);

    // 直接因果：必须引用同命名空间里已存在的 Episode，不能引用自己。
    let cause = record(
        &mut hub,
        EpisodeRequest::new(5, "起因")
            .episode_id("cause")
            .namespace("alpha"),
    );
    assert_eq!(cause.episode_id, "cause");
    assert!(matches!(
        hub.record_episode(
            EpisodeRequest::new(6, "自引用")
                .episode_id("self-cause")
                .caused_by("self-cause")
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(6, "悬空因果").caused_by("missing")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.record_episode(EpisodeRequest::new(6, "跨命名空间因果").caused_by("cause")),
        Err(MemoryError::InvalidInput(_))
    ));
    let caused = record(
        &mut hub,
        EpisodeRequest::new(6, "后续")
            .episode_id("after")
            .namespace("alpha")
            .caused_by("cause"),
    );
    assert_eq!(caused.caused_by, vec!["cause"]);

    // get / list / stats
    assert!(hub.get_episode("missing").is_none());
    let alpha = hub.list_episodes(Some("alpha"));
    assert_eq!(
        alpha
            .iter()
            .map(|e| e.episode_id.as_str())
            .collect::<Vec<_>>(),
        vec!["cause", "after", "evt-1"]
    );
    assert_eq!(hub.list_episodes(Some("default")).len(), 0);
    assert_eq!(hub.list_episodes(None).len(), 3);
    assert_eq!(hub.episode_count(), 3);
    let stats = hub.episode_stats();
    assert_eq!(stats.get("alpha"), Some(&3));
    let hub_stats = hub.stats().unwrap();
    assert_eq!(hub_stats.episodes, 3);
    assert_eq!(hub_stats.episodes_by_namespace.get("alpha"), Some(&3));
}

#[test]
fn search_filters_roles_browse_and_validation() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    record(
        &mut hub,
        EpisodeRequest::new(10, "alice deployed release alpha")
            .episode_id("e1")
            .namespace("alpha")
            .kind("action")
            .role("alice", EpisodeRole::Actor)
            .location("deploy")
            .importance(4)
            .tag("release")
            .tag("network"),
    );
    record(
        &mut hub,
        EpisodeRequest::new(20, "bob observed alpha release")
            .episode_id("e2")
            .namespace("alpha")
            .kind("observation")
            .participant("bob")
            .role("alice", EpisodeRole::Target)
            .importance(2),
    );
    record(
        &mut hub,
        EpisodeRequest::new(30, "alpha release in default")
            .episode_id("e3")
            .kind("action")
            .importance(3),
    );

    // 空查询是按发生时间倒序的浏览。
    let all = hub
        .search_episodes("", &EpisodeSearchOptions::default())
        .unwrap();
    assert_eq!(
        all.iter()
            .map(|h| h.episode.episode_id.as_str())
            .collect::<Vec<_>>(),
        vec!["e3", "e2", "e1"]
    );
    assert!(all.iter().all(|h| h.score == 0.0));

    let ids = |hits: Vec<agfm_core::EpisodeHit>| -> Vec<String> {
        hits.into_iter().map(|h| h.episode.episode_id).collect()
    };
    assert_eq!(
        ids(hub
            .search_episodes("", &EpisodeSearchOptions::default().namespace("alpha"))
            .unwrap()),
        vec!["e2", "e1"]
    );
    assert_eq!(
        ids(hub
            .search_episodes("", &EpisodeSearchOptions::default().kind("ACTION"))
            .unwrap()),
        vec!["e3", "e1"]
    );
    assert_eq!(
        ids(hub
            .search_episodes("", &EpisodeSearchOptions::default().participant("ALICE"))
            .unwrap()),
        vec!["e2", "e1"]
    );
    assert_eq!(
        ids(hub
            .search_episodes(
                "",
                &EpisodeSearchOptions::default().role("alice", EpisodeRole::Actor)
            )
            .unwrap()),
        vec!["e1"]
    );
    assert_eq!(
        ids(hub
            .search_episodes(
                "",
                &EpisodeSearchOptions::default()
                    .role("alice", EpisodeRole::Target)
                    .participant("bob")
            )
            .unwrap()),
        vec!["e2"]
    );
    assert_eq!(
        ids(hub
            .search_episodes("", &EpisodeSearchOptions::default().occurred_range(10, 20))
            .unwrap()),
        vec!["e2", "e1"]
    );
    assert_eq!(
        ids(hub
            .search_episodes("", &EpisodeSearchOptions::default().min_importance(4))
            .unwrap()),
        vec!["e1"]
    );
    assert_eq!(
        ids(hub
            .search_episodes("", &EpisodeSearchOptions::default().location("DEPLOY"))
            .unwrap()),
        vec!["e1"]
    );
    // 标签过滤与其它条件 AND；规范化后的标签也进入 Episode 检索缓存键。
    assert_eq!(
        ids(hub
            .search_episodes("", &EpisodeSearchOptions::default().require_tag("release"))
            .unwrap()),
        vec!["e1"]
    );
    assert_eq!(
        ids(hub
            .search_episodes(
                "",
                &EpisodeSearchOptions::default().require_tags([" release ", "network"])
            )
            .unwrap()),
        vec!["e1"]
    );
    assert!(hub
        .search_episodes(
            "",
            &EpisodeSearchOptions::default().require_tags(["release", "missing"])
        )
        .unwrap()
        .is_empty());
    assert!(hub
        .search_episodes(
            "",
            &EpisodeSearchOptions::default()
                .require_tag("release")
                .namespace("default")
        )
        .unwrap()
        .is_empty());
    assert_eq!(
        ids(hub
            .search_episodes("", &EpisodeSearchOptions::default().top_k(1))
            .unwrap()),
        vec!["e3"]
    );

    // 非空查询：BM25 命中摘要 / 参与者 / 标签等词面。
    let hits = hub
        .search_episodes("deployed", &EpisodeSearchOptions::default())
        .unwrap();
    assert_eq!(ids(hits.clone()), vec!["e1"]);
    assert!(hits[0].score > 0.0);
    assert!(hits[0].snippet.contains("deployed"));
    assert!(hub
        .search_episodes("bob", &EpisodeSearchOptions::default())
        .unwrap()
        .iter()
        .any(|h| h.episode.episode_id == "e2"));
    assert!(
        hub.search_episodes("release", &EpisodeSearchOptions::default().top_k(2))
            .unwrap()
            .len()
            <= 2
    );
    // 检索结果缓存：负结果也会被缓存，新写入必须立刻让它失效；删除也必须清掉已缓存的命中。
    let cache_options = EpisodeSearchOptions::default().top_k(5);
    let cache_query = "episodecachefresh";
    assert!(hub
        .search_episodes(cache_query, &cache_options)
        .unwrap()
        .is_empty());
    let cache_episode = hub
        .record_episode(EpisodeRequest::new(
            120,
            "episodecachefresh cache invalidation",
        ))
        .unwrap();
    for _ in 0..2 {
        let hits = hub.search_episodes(cache_query, &cache_options).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].episode.episode_id, cache_episode.episode_id);
    }
    assert!(hub.remove_episode(&cache_episode.episode_id).unwrap());
    assert!(hub
        .search_episodes(cache_query, &cache_options)
        .unwrap()
        .is_empty());
    assert!(hub
        .search_episodes("zzzz-no-such-token", &EpisodeSearchOptions::default())
        .unwrap()
        .is_empty());
    assert!(hub
        .search_episodes("!!!", &EpisodeSearchOptions::default())
        .unwrap()
        .is_empty());

    // 参数校验。
    assert!(matches!(
        hub.search_episodes("", &EpisodeSearchOptions::default().top_k(0)),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_episodes("", &EpisodeSearchOptions::default().occurred_range(20, 10)),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_episodes("", &EpisodeSearchOptions::default().min_importance(0)),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_episodes("", &EpisodeSearchOptions::default().min_importance(6)),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_episodes("", &EpisodeSearchOptions::default().participant(" ")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_episodes("", &EpisodeSearchOptions::default().namespace("Bad Name")),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_episodes("", &EpisodeSearchOptions::default().require_tag("  ")),
        Err(MemoryError::InvalidInput(_))
    ));
}

#[test]
fn retract_keeps_history_hides_from_default_search_and_is_idempotent() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let original = record(
        &mut hub,
        EpisodeRequest::new(10, "secret meeting happened")
            .episode_id("evt")
            .kind("observation")
            .importance(5),
    );
    let recorded_at = original.recorded_at.clone();
    assert_eq!(
        hub.search_episodes("secret", &EpisodeSearchOptions::default())
            .unwrap()
            .len(),
        1
    );

    let correction = hub
        .retract_episode("evt", "reported by mistake", 12)
        .unwrap();
    assert_eq!(correction.episode_id, "evt");
    assert!(correction.superseded_by.is_none());
    assert_eq!(correction.reason, "reported by mistake");
    assert_eq!(correction.at, 12);

    let withdrawn = hub.get_episode("evt").unwrap().clone();
    assert_eq!(withdrawn.status, EpisodeStatus::Retracted);
    assert_eq!(
        withdrawn.status_reason.as_deref(),
        Some("reported by mistake")
    );
    assert_eq!(withdrawn.status_changed_at, Some(12));
    assert_eq!(withdrawn.revision, 2);
    assert_eq!(withdrawn.summary, "secret meeting happened");
    assert_eq!(withdrawn.recorded_at, recorded_at);
    assert!(withdrawn.superseded_by.is_none());
    assert!(withdrawn.is_withdrawn());

    // 默认检索 / 浏览跳过；include_withdrawn 可查；get / list 仍保留原文。
    assert!(hub
        .search_episodes("secret", &EpisodeSearchOptions::default())
        .unwrap()
        .is_empty());
    let history = hub
        .search_episodes(
            "secret",
            &EpisodeSearchOptions::default().include_withdrawn(true),
        )
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].episode.status, EpisodeStatus::Retracted);
    assert_eq!(hub.list_episodes(None).len(), 1);

    // 同一原因重复撤回幂等：不改写第一次的审计时间、不涨 revision。
    let again = hub
        .retract_episode("evt", "reported by mistake", 99)
        .unwrap();
    assert_eq!(again.at, 12);
    assert_eq!(hub.get_episode("evt").unwrap().revision, 2);
    let err = hub
        .retract_episode("evt", "another reason", 100)
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));
    assert_eq!(hub.get_episode("evt").unwrap().revision, 2);

    assert!(matches!(
        hub.retract_episode("missing", "x", 1),
        Err(MemoryError::NotFound(_))
    ));
    assert!(matches!(
        hub.retract_episode("evt", "   ", 1),
        Err(MemoryError::InvalidInput(_))
    ));
    // 已撤回的事件不能用来做更正来源。
    let err = hub
        .correct_episode("evt", EpisodeRequest::new(13, "replacement"), "fix", 14)
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));
}

#[test]
fn correct_creates_replacement_retains_old_and_is_idempotent() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let original = record(
        &mut hub,
        EpisodeRequest::new(10, "Alice moved the server to room A")
            .episode_id("evt-old")
            .namespace("alpha")
            .kind("action")
            .role("alice", EpisodeRole::Actor)
            .location("room A")
            .importance(4)
            .tag("infra"),
    );
    let old_recorded_at = original.recorded_at.clone();

    // 故意把替代请求的 namespace 写成 default：更正必须落在旧事件的 alpha 里。
    let replacement = EpisodeRequest::new(12, "Alice moved the server to room B")
        .kind("action")
        .role("alice", EpisodeRole::Actor)
        .location("room B")
        .importance(4)
        .tag("infra");
    let correction = hub
        .correct_episode("evt-old", replacement.clone(), "wrong room", 15)
        .unwrap();
    assert_eq!(correction.episode_id, "evt-old");
    let new_id = correction
        .superseded_by
        .clone()
        .expect("correction points at replacement");
    assert_eq!(correction.reason, "wrong room");
    assert_eq!(correction.at, 15);
    assert!(new_id.starts_with("ep_"));

    let old = hub.get_episode("evt-old").unwrap().clone();
    assert_eq!(old.status, EpisodeStatus::Superseded);
    assert_eq!(old.superseded_by.as_deref(), Some(new_id.as_str()));
    assert_eq!(old.status_reason.as_deref(), Some("wrong room"));
    assert_eq!(old.status_changed_at, Some(15));
    assert_eq!(old.revision, 2);
    assert_eq!(
        old.summary, "Alice moved the server to room A",
        "旧原文保留、不覆盖"
    );
    assert_eq!(old.recorded_at, old_recorded_at);
    assert!(old.supersedes.is_none());

    let new = hub.get_episode(&new_id).unwrap().clone();
    assert_eq!(new.namespace, "alpha", "替代事件被强制留在旧事件的命名空间");
    assert_eq!(new.status, EpisodeStatus::Active);
    assert_eq!(new.supersedes.as_deref(), Some("evt-old"));
    assert_eq!(new.summary, "Alice moved the server to room B");
    assert_eq!(new.occurred_at, 12);
    assert_eq!(new.importance, 4);
    assert_eq!(new.participants, vec!["alice"]);
    assert_eq!(new.tags, vec!["infra"]);
    assert_eq!(new.location.as_deref(), Some("room B"));
    assert_eq!(new.revision, 1);
    assert!(new.superseded_by.is_none());

    // 默认检索只看到替代事件；include_withdrawn 才能同时看到旧事件。
    let visible = hub
        .search_episodes("server room", &EpisodeSearchOptions::default().top_k(10))
        .unwrap();
    assert!(visible.iter().all(|h| h.episode.episode_id == new_id));
    let history = hub
        .search_episodes(
            "server room",
            &EpisodeSearchOptions::default()
                .top_k(10)
                .include_withdrawn(true),
        )
        .unwrap();
    assert_eq!(history.len(), 2, "两条事件都含 server/room 应被命中");
    assert!(history.iter().any(|h| h.episode.episode_id == "evt-old"));
    assert!(history.iter().any(|h| h.episode.episode_id == new_id));

    // 相同参数重试（自动 ID 也一样）→ 幂等成功，返回同一个替代 ID 与原始审计时间。
    let again = hub
        .correct_episode("evt-old", replacement.clone(), "wrong room", 99)
        .unwrap();
    assert_eq!(again.superseded_by.as_deref(), Some(new_id.as_str()));
    assert_eq!(again.at, 15);
    assert_eq!(hub.episode_count(), 2);
    assert_eq!(hub.get_episode("evt-old").unwrap().revision, 2);
    assert_eq!(hub.get_episode(&new_id).unwrap().revision, 1);

    // 不同原因 / 不同内容 → 不能二次改写。
    assert!(matches!(
        hub.correct_episode("evt-old", replacement.clone(), "another reason", 20),
        Err(MemoryError::InvalidInput(_))
    ));
    let changed = EpisodeRequest::new(12, "Alice moved the server somewhere else")
        .kind("action")
        .role("alice", EpisodeRole::Actor);
    assert!(matches!(
        hub.correct_episode("evt-old", changed, "wrong room", 20),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.retract_episode("evt-old", "too late", 20),
        Err(MemoryError::InvalidInput(_))
    ));
    // 替代事件自己之后也可以被更正（保留链式历史）。
    let chained = hub
        .correct_episode(
            &new_id,
            EpisodeRequest::new(13, "Alice moved the server to room C")
                .kind("action")
                .role("alice", EpisodeRole::Actor),
            "moved again",
            16,
        )
        .unwrap();
    let third = chained.superseded_by.unwrap();
    assert_eq!(
        hub.get_episode(&new_id).unwrap().status,
        EpisodeStatus::Superseded
    );
    assert_eq!(
        hub.get_episode(&third).unwrap().supersedes.as_deref(),
        Some(new_id.as_str())
    );

    // 校验错误。
    let original_again = record(
        &mut hub,
        EpisodeRequest::new(1, "another original").episode_id("other"),
    );
    assert_eq!(original_again.namespace, "default");
    assert!(matches!(
        hub.correct_episode("missing", EpisodeRequest::new(1, "x"), "r", 2),
        Err(MemoryError::NotFound(_))
    ));
    assert!(matches!(
        hub.correct_episode(
            "other",
            EpisodeRequest::new(1, "x").episode_id("other"),
            "r",
            2
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.correct_episode("other", EpisodeRequest::new(1, "x"), "  ", 2),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.correct_episode(
            "other",
            EpisodeRequest::new(1, "x").episode_id("evt-old"),
            "id already used",
            2
        ),
        Err(MemoryError::InvalidInput(_))
    ));
    assert_eq!(
        hub.get_episode("other").unwrap().status,
        EpisodeStatus::Active
    );
}

#[test]
fn correction_retry_reuses_already_recorded_replacement() {
    let dir = temp_workspace();
    let old_path;
    let old_bytes;
    {
        let mut hub = open_hub(&dir);
        hub.create_namespace("alpha").unwrap();
        record(
            &mut hub,
            EpisodeRequest::new(5, "旧版本")
                .episode_id("evt-old")
                .namespace("alpha")
                .kind("action"),
        );
        old_path = hub.workspace().join("episodes").join(format!(
            "{}.json",
            agfm_core::util::hashed_stem("evt-old", "episode")
        ));
        old_bytes = fs::read(&old_path).unwrap();
        let correction = hub
            .correct_episode(
                "evt-old",
                EpisodeRequest::new(6, "新版本")
                    .episode_id("evt-new")
                    .namespace("alpha")
                    .kind("action"),
                "typo",
                7,
            )
            .unwrap();
        assert_eq!(correction.superseded_by.as_deref(), Some("evt-new"));
        hub.close().unwrap();
    }
    // 模拟“替代事件已经落盘、旧事件还没来得及标记”的中断窗口：只把旧文件恢复为更正前。
    fs::write(&old_path, old_bytes).unwrap();

    let mut hub = open_hub(&dir);
    assert_eq!(
        hub.get_episode("evt-old").unwrap().status,
        EpisodeStatus::Active
    );
    assert_eq!(
        hub.get_episode("evt-new").unwrap().supersedes.as_deref(),
        Some("evt-old")
    );
    assert_eq!(hub.episode_count(), 2);

    let retried = hub
        .correct_episode(
            "evt-old",
            EpisodeRequest::new(6, "新版本")
                .episode_id("evt-new")
                .namespace("alpha")
                .kind("action"),
            "typo",
            9,
        )
        .unwrap();
    assert_eq!(retried.superseded_by.as_deref(), Some("evt-new"));
    assert_eq!(retried.at, 9);
    assert_eq!(hub.episode_count(), 2, "重试不得再追加第三条事件");
    let old = hub.get_episode("evt-old").unwrap();
    assert_eq!(old.status, EpisodeStatus::Superseded);
    assert_eq!(old.superseded_by.as_deref(), Some("evt-new"));
    assert_eq!(old.revision, 2);
    assert_eq!(hub.get_episode("evt-new").unwrap().revision, 1);
}

#[test]
fn consolidate_creates_knowledge_with_evidence_and_is_idempotent() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let e1 = record(
        &mut hub,
        EpisodeRequest::new(10, "部署窗口是周二")
            .episode_id("e1")
            .namespace("alpha")
            .kind("decision")
            .importance(4)
            .tag("deploy")
            .source("chat:42"),
    );
    record(
        &mut hub,
        EpisodeRequest::new(20, "不够重要的低分事件")
            .episode_id("e2")
            .namespace("alpha")
            .kind("decision")
            .importance(2),
    );
    record(
        &mut hub,
        EpisodeRequest::new(30, "默认命名空间的重要事件")
            .episode_id("e3")
            .kind("decision")
            .importance(4),
    );

    let policy = ConsolidationPolicy::new("events")
        .min_importance(4)
        .namespace("alpha");
    let report = hub.consolidate_episodes(&policy).unwrap();
    assert_eq!(report.scanned_episodes, 3);
    assert_eq!(
        report.skipped_by_policy, 2,
        "e2 重要度不足；e3 在别的命名空间"
    );
    assert_eq!(report.skipped_withdrawn, 0);
    assert_eq!(report.created, 1);
    assert_eq!(report.needs_confirmation, 0);
    assert_eq!(report.items.len(), 1);
    let item = &report.items[0];
    assert_eq!(item.episode_id, "e1");
    assert_eq!(item.outcome, ConsolidationOutcome::Created);
    let doc_id = item.doc_id.clone().expect("created item carries doc_id");

    let doc = hub.get_knowledge(&doc_id).unwrap();
    assert_eq!(doc.namespace, "alpha");
    assert_eq!(doc.category, "events");
    assert_eq!(doc.text, "部署窗口是周二");
    assert_eq!(doc.importance, 4);
    assert!(!doc.pinned);
    assert!(!doc.verified, "巩固不会自动确认");
    assert!(!doc.source.is_empty());
    assert_eq!(doc.source, format!("episode:{}", e1.episode_id));
    assert_eq!(doc.tags, vec!["deploy"]);
    assert_eq!(
        doc.last_reinforced_at, None,
        "显式巩固不伪造知识生命周期锚点"
    );
    assert!(doc.evidence.iter().any(|evidence| {
        evidence.kind == "episode"
            && evidence.reference == "e1"
            && evidence.at.as_deref() == Some(e1.recorded_at.as_str())
    }));
    assert_eq!(
        hub.search("部署窗口", &SearchOptions::default())
            .unwrap()
            .len(),
        1
    );

    // 重复巩固：证据链就是幂等账本，不再新建。
    let again = hub.consolidate_episodes(&policy).unwrap();
    assert_eq!(again.scanned_episodes, 3);
    assert_eq!(again.already_linked, 1);
    assert_eq!(again.skipped_by_policy, 2);
    assert_eq!(again.created, 0);
    assert_eq!(again.items.len(), 0);
    assert_eq!(hub.list_knowledge(None).len(), 1);

    // 相似但不同的新事件 → needs_confirmation，不自动确认、不改已有知识、不写新证据。
    record(
        &mut hub,
        EpisodeRequest::new(40, "部署窗口是周三")
            .episode_id("e4")
            .namespace("alpha")
            .kind("decision")
            .importance(4),
    );
    let before = hub.get_knowledge(&doc_id).unwrap().clone();
    let report = hub.consolidate_episodes(&policy).unwrap();
    assert_eq!(report.created, 0);
    assert_eq!(report.needs_confirmation, 1);
    assert_eq!(report.already_linked, 1);
    let item = &report.items[0];
    assert_eq!(item.episode_id, "e4");
    assert_eq!(item.outcome, ConsolidationOutcome::NeedsConfirmation);
    assert_eq!(item.doc_id.as_deref(), Some(doc_id.as_str()));
    assert_eq!(item.conflict_reason, Some(ConflictReason::SimilarText));
    assert!(item.similarity.is_some_and(|s| s > 0.0));
    assert_eq!(hub.list_knowledge(None).len(), 1);
    let after = hub.get_knowledge(&doc_id).unwrap().clone();
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.text, before.text);
    assert!(!after.evidence.iter().any(|e| e.reference == "e4"));

    // 与已有知识同文的另一条 Episode → 复用该知识并补上它的证据（linked_existing，幂等）。
    record(
        &mut hub,
        EpisodeRequest::new(41, "部署窗口是周二")
            .episode_id("e5")
            .namespace("alpha")
            .kind("decision")
            .importance(4),
    );
    let report = hub.consolidate_episodes(&policy).unwrap();
    assert_eq!(report.linked_existing, 1);
    assert_eq!(report.needs_confirmation, 1, "e4 仍然等待宿主确认");
    assert_eq!(report.created, 0);
    let linked_item = report
        .items
        .iter()
        .find(|item| item.episode_id == "e5")
        .unwrap();
    assert_eq!(linked_item.outcome, ConsolidationOutcome::LinkedExisting);
    assert_eq!(linked_item.doc_id.as_deref(), Some(doc_id.as_str()));
    let after = hub.get_knowledge(&doc_id).unwrap().clone();
    assert!(after.evidence.iter().any(|e| e.reference == "e5"));
    assert!(after.evidence.iter().any(|e| e.reference == "e1"));
    assert_eq!(hub.list_knowledge(None).len(), 1);
    let revision = after.revision;
    let report = hub.consolidate_episodes(&policy).unwrap();
    assert_eq!(report.linked_existing, 0);
    assert_eq!(report.needs_confirmation, 1);
    assert_eq!(hub.get_knowledge(&doc_id).unwrap().revision, revision);
}

#[test]
fn consolidate_respects_policy_filters_limits_and_skips_withdrawn() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    for (id, namespace, at, kind, importance, text) in [
        (
            "a1",
            "alpha",
            10i64,
            "decision",
            5u8,
            "alpha one: deployment window opens at dawn",
        ),
        (
            "a2",
            "alpha",
            20,
            "decision",
            5,
            "beta two: database backup rotated nightly",
        ),
        (
            "a3",
            "alpha",
            30,
            "observation",
            5,
            "gamma three: observed unusual disk activity",
        ),
        (
            "a4",
            "alpha",
            40,
            "decision",
            4,
            "delta four: routine housekeeping notice",
        ),
        (
            "b1",
            "default",
            50,
            "decision",
            5,
            "epsilon five: separate default namespace remark",
        ),
        (
            "retracted",
            "alpha",
            60,
            "decision",
            5,
            "zeta six: withdrawn statement about weather",
        ),
    ] {
        hub.record_episode(
            EpisodeRequest::new(at, text)
                .episode_id(id)
                .namespace(namespace)
                .kind(kind)
                .importance(importance),
        )
        .unwrap();
    }
    hub.retract_episode("retracted", "no longer true", 70)
        .unwrap();

    let policy = ConsolidationPolicy::new("facts")
        .min_importance(5)
        .episode_kind("decision")
        .namespace("alpha")
        .occurred_range(10, 40)
        .max_items(1);
    let report = hub.consolidate_episodes(&policy).unwrap();
    assert_eq!(report.scanned_episodes, 6);
    assert_eq!(report.skipped_withdrawn, 1);
    assert_eq!(
        report.skipped_by_policy, 3,
        "a3 kind、a4 重要度、b1 命名空间"
    );
    assert_eq!(report.created, 1);
    assert_eq!(report.deferred_by_limit, 1);
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].episode_id, "a1");

    // 上限只限制“未关联”的尝试：重跑时 a1 已关联，不占额度，a2 得到尝试。
    let report = hub.consolidate_episodes(&policy).unwrap();
    assert_eq!(report.already_linked, 1);
    assert_eq!(report.deferred_by_limit, 0);
    assert_eq!(report.created, 1);
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].episode_id, "a2");

    // 已撤回的事件永远不会被巩固，即使策略放宽到它的重要度 / 时间。
    let wide = ConsolidationPolicy::new("facts")
        .min_importance(1)
        .max_items(10);
    let report = hub.consolidate_episodes(&wide).unwrap();
    assert_eq!(report.skipped_withdrawn, 1);
    assert!(report
        .items
        .iter()
        .all(|item| item.episode_id != "retracted"));
    assert!(!hub
        .list_knowledge(None)
        .iter()
        .any(|doc| doc.text == "zeta six: withdrawn statement about weather"));

    for policy in [
        ConsolidationPolicy::new(""),
        ConsolidationPolicy::new("facts").min_importance(0),
        ConsolidationPolicy::new("facts").min_importance(6),
        ConsolidationPolicy::new("facts").max_items(0),
        ConsolidationPolicy::new("facts").occurred_range(10, 5),
        ConsolidationPolicy::new("facts").episode_kind(" "),
        ConsolidationPolicy::new("facts").namespace("Bad Name"),
    ] {
        assert!(matches!(
            hub.consolidate_episodes(&policy),
            Err(MemoryError::InvalidInput(_))
        ));
    }
}

#[test]
fn remember_from_episode_requires_same_namespace_and_active_event() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    let episode = record(
        &mut hub,
        EpisodeRequest::new(10, "API 超时后回滚了配置")
            .episode_id("evt")
            .namespace("alpha")
            .importance(4),
    );
    // 预先手工写入同文知识，验证 helper 的 Unchanged 分支会补证据且幂等。
    hub.remember(RememberRequest::new("API 超时后回滚了配置", "errors").namespace("alpha"))
        .unwrap();
    let err = hub
        .remember_from_episode(
            "evt",
            RememberRequest::new("API 超时后回滚了配置", "errors"),
        )
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)), "{err:?}");
    assert!(hub
        .get_knowledge(&hub.list_knowledge(None)[0].doc_id)
        .unwrap()
        .evidence
        .iter()
        .all(|e| e.reference != "evt"));

    let result = hub
        .remember_from_episode(
            "evt",
            RememberRequest::new("API 超时后回滚了配置", "errors").namespace("alpha"),
        )
        .unwrap();
    assert_eq!(result.status, RememberStatus::Unchanged);
    let doc = result.doc.unwrap();
    assert_eq!(doc.revision, 2);
    assert!(doc.evidence.iter().any(|e| {
        e.kind == "episode"
            && e.reference == "evt"
            && e.at.as_deref() == Some(episode.recorded_at.as_str())
    }));
    // 再次调用不会重复追加同一条证据，也不会再涨 revision。
    let again = hub
        .remember_from_episode(
            "evt",
            RememberRequest::new("API 超时后回滚了配置", "errors").namespace("alpha"),
        )
        .unwrap();
    let doc = again.doc.unwrap();
    assert_eq!(doc.revision, 2);
    assert_eq!(
        doc.evidence
            .iter()
            .filter(|e| e.kind == "episode" && e.reference == "evt")
            .count(),
        1
    );

    hub.retract_episode("evt", "wrong", 11).unwrap();
    let err = hub
        .remember_from_episode(
            "evt",
            RememberRequest::new("新的正文", "errors").namespace("alpha"),
        )
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));
    assert!(matches!(
        hub.remember_from_episode("missing", RememberRequest::new("x", "errors")),
        Err(MemoryError::NotFound(_))
    ));
}

#[test]
fn episodes_persist_across_reopen_and_clear_all() {
    let dir = temp_workspace();
    let dir_path = dir.path().to_path_buf();
    let episode = {
        let mut hub = open_hub(&dir);
        hub.create_namespace("alpha").unwrap();
        let episode = record(
            &mut hub,
            EpisodeRequest::new(10, "可重启的 Episode")
                .episode_id("persisted")
                .namespace("alpha")
                .kind("decision")
                .role("alice", EpisodeRole::Actor)
                .importance(4)
                .tag("persist")
                .source("import")
                .details(json!({"files": ["a.rs"]})),
        );
        hub.close().unwrap();
        let meta: Value =
            serde_json::from_slice(&fs::read(dir.path().join("meta.json")).unwrap()).unwrap();
        assert_eq!(meta["schema_version"], json!(6));
        assert_eq!(agfm_core::SCHEMA_VERSION, 6);
        episode
    };
    {
        let mut hub = open_hub(&dir);
        let loaded = hub.get_episode("persisted").unwrap();
        assert_eq!(loaded, &episode);
        assert_eq!(
            hub.search_episodes("重启", &EpisodeSearchOptions::default())
                .unwrap()
                .len(),
            1
        );
        assert!(hub.list_episodes(Some("alpha")).len() == 1);

        assert!(hub.remove_episode("persisted").unwrap());
        assert!(!hub.remove_episode("persisted").unwrap());
        assert!(hub.get_episode("persisted").is_none());
        assert_eq!(hub.episode_count(), 0);

        record(
            &mut hub,
            EpisodeRequest::new(20, "清空前的 Episode")
                .episode_id("cleared")
                .namespace("alpha"),
        );
        hub.remember(RememberRequest::new("保留的是保护配置本身", "lore").namespace("alpha"))
            .unwrap();
        let _ = hub.clear_all().unwrap();
        assert_eq!(hub.episode_count(), 0);
        assert!(hub.get_episode("cleared").is_none());
        assert!(hub.list_knowledge(None).is_empty());
        // 命名空间与保护配置不被 clear_all 清掉。
        assert!(hub.list_namespaces().iter().any(|ns| ns.name == "alpha"));
        hub.close().unwrap();
    }
    let hub = open_hub(&dir);
    assert_eq!(hub.episode_count(), 0);
    assert!(hub.list_episodes(None).is_empty());
    assert!(
        !dir_path.join("episodes").exists()
            || fs::read_dir(dir_path.join("episodes"))
                .unwrap()
                .next()
                .is_none()
    );
}

#[test]
fn doctor_reports_invalid_and_blocked_episode_files() {
    let dir = temp_workspace();
    let mismatch_path;
    let bad_importance_path;
    {
        let mut hub = open_hub(&dir);
        hub.create_namespace("alpha").unwrap();
        record(
            &mut hub,
            EpisodeRequest::new(1, "正常事件")
                .episode_id("good")
                .namespace("alpha"),
        );
        record(
            &mut hub,
            EpisodeRequest::new(2, "将被错绑的事件").episode_id("mismatch"),
        );
        record(
            &mut hub,
            EpisodeRequest::new(3, "将被改坏重要度的事件").episode_id("bad-importance"),
        );
        mismatch_path = hub.workspace().join("episodes").join(format!(
            "{}.json",
            agfm_core::util::hashed_stem("mismatch", "episode")
        ));
        bad_importance_path = hub.workspace().join("episodes").join(format!(
            "{}.json",
            agfm_core::util::hashed_stem("bad-importance", "episode")
        ));
        hub.close().unwrap();
    }
    let mut mismatch: Value = serde_json::from_slice(&fs::read(&mismatch_path).unwrap()).unwrap();
    mismatch["episode_id"] = json!("not-the-file-name");
    fs::write(
        &mismatch_path,
        serde_json::to_vec_pretty(&mismatch).unwrap(),
    )
    .unwrap();
    let mut bad: Value = serde_json::from_slice(&fs::read(&bad_importance_path).unwrap()).unwrap();
    bad["importance"] = json!(9);
    fs::write(
        &bad_importance_path,
        serde_json::to_vec_pretty(&bad).unwrap(),
    )
    .unwrap();

    let report = agfm_core::diagnose_workspace(dir.path());
    assert!(!report.healthy);
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "episodes" && issue.message.contains("不匹配")));
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.layer == "episodes" && issue.message.contains("importance=9")));

    let mut hub = open_hub(&dir);
    assert_eq!(
        hub.episode_count(),
        2,
        "good 与字段越界但可解析的 bad-importance 都仍可见"
    );
    assert!(hub.get_episode("good").is_some());
    assert!(hub.get_episode("mismatch").is_none());
    assert!(
        hub.get_episode("bad-importance").is_some(),
        "越界字段不隐藏文档"
    );
    // 受保护（错绑）路径不可被同名新写入覆盖。
    let err = hub
        .record_episode(EpisodeRequest::new(4, "不能覆盖错绑文件").episode_id("mismatch"))
        .unwrap_err();
    assert!(matches!(err, MemoryError::Corrupt(_)), "{err:?}");
    assert!(matches!(
        hub.remove_episode("mismatch"),
        Err(MemoryError::Corrupt(_))
    ));
    assert!(fs::read(&mismatch_path).is_ok());
}

#[test]
fn session_episode_access_is_namespace_scoped() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.create_namespace("alpha").unwrap();
    record(
        &mut hub,
        EpisodeRequest::new(10, "alpha feedback fact")
            .episode_id("alpha-doc")
            .namespace("alpha")
            .importance(4),
    );
    record(
        &mut hub,
        EpisodeRequest::new(11, "default feedback fact").episode_id("default-doc"),
    );
    let reader = hub
        .grant_capability(
            GrantRequest::new("alpha-reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&reader.token).unwrap();
        // 可读 alpha 的事件；default 的不可见，返回权限错误。
        assert_eq!(
            session
                .get_episode("alpha-doc")
                .unwrap()
                .unwrap()
                .episode_id,
            "alpha-doc"
        );
        let err = session.get_episode("default-doc").unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        assert!(session.get_episode("missing").unwrap().is_none());
        let listed = session.list_episodes();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].episode_id, "alpha-doc");

        // 受限检索：只返回可读命名空间的命中，hidden 报告另一侧本应命中的数量。
        let outcome = session
            .search_episodes("feedback", &EpisodeSearchOptions::default())
            .unwrap();
        assert_eq!(outcome.hits.len(), 1);
        assert_eq!(outcome.hits[0].episode.episode_id, "alpha-doc");
        assert_eq!(outcome.hidden, 1);
        let err = session
            .search_episodes(
                "feedback",
                &EpisodeSearchOptions::default().namespace("default"),
            )
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let outcome = session
            .search_episodes(
                "feedback",
                &EpisodeSearchOptions::default().namespace("alpha"),
            )
            .unwrap();
        assert_eq!(outcome.hits.len(), 1);
        assert_eq!(outcome.hidden, 0);

        // 只读令牌不能写 / 撤回 / 更正 / 删除。
        let err = session
            .record_episode(EpisodeRequest::new(12, "越权写入").namespace("alpha"))
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let err = session
            .retract_episode("alpha-doc", "read only", 13)
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let err = session
            .correct_episode(
                "alpha-doc",
                EpisodeRequest::new(12, "越权更正").namespace("alpha"),
                "read only",
                13,
            )
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        let err = session.remove_episode("alpha-doc").unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
    }

    let writer = hub
        .grant_capability(
            GrantRequest::new("alpha-writer")
                .right(AccessRight::Write)
                .namespace("alpha"),
        )
        .unwrap();
    {
        let mut session = hub.session(&writer.token).unwrap();
        let created = session
            .record_episode(
                EpisodeRequest::new(15, "writer adds an alpha event")
                    .episode_id("writer-event")
                    .namespace("alpha"),
            )
            .unwrap();
        assert_eq!(created.namespace, "alpha");
        let err = session
            .record_episode(EpisodeRequest::new(16, "越权写 default").episode_id("nope"))
            .unwrap_err();
        assert!(matches!(err, MemoryError::PermissionDenied(_)), "{err:?}");
        // 跨命名空间的更正请求也只能落在旧事件的命名空间里。
        let correction = session
            .correct_episode(
                "writer-event",
                EpisodeRequest::new(17, "writer corrects alpha event"),
                "fix scope",
                18,
            )
            .unwrap();
        let new_id = correction.superseded_by.unwrap();
        assert_eq!(
            session.get_episode(&new_id).unwrap().unwrap().namespace,
            "alpha"
        );
        assert_eq!(
            session.get_episode("writer-event").unwrap().unwrap().status,
            EpisodeStatus::Superseded
        );
        let retracted = session.retract_episode(&new_id, "not needed", 19).unwrap();
        assert_eq!(retracted.episode_id, new_id);
        assert!(session.remove_episode("default-doc").is_err());
    }

    // 越权都被 denied 审计，且 default 文档没有被动过。
    let events = hub.access_audit().unwrap();
    assert!(events
        .iter()
        .any(|event| event.kind == AccessAuditKind::Denied
            && event.namespace.as_deref() == Some("default")));
    let default_doc = hub.get_episode("default-doc").unwrap();
    assert_eq!(default_doc.status, EpisodeStatus::Active);
    assert_eq!(default_doc.revision, 1);
}
