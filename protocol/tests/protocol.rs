use agfm_core::{AccessRight, GrantRequest, MemoryHub, RememberRequest};
use agfm_core_protocol::{
    CheckpointRestoreParams, EngineCommand, EngineError, EngineMemory, ErrorCode, RememberParams,
    ScopedEngineMemory, PROTOCOL_VERSION,
};
use serde_json::{json, Value};

fn call(engine: &mut EngineMemory, request: Value) -> Value {
    let output = engine.execute_json(&request.to_string());
    let reply: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(reply["protocol_version"], json!(PROTOCOL_VERSION));
    reply
}

fn ok_result(engine: &mut EngineMemory, request: Value) -> Value {
    let reply = call(engine, request);
    assert_eq!(reply["ok"], true, "reply={reply}");
    assert!(reply.get("error").is_none(), "reply={reply}");
    reply["result"].clone()
}

fn error_code(engine: &mut EngineMemory, request: Value) -> String {
    let reply = call(engine, request);
    assert_eq!(reply["ok"], false, "reply={reply}");
    assert!(reply.get("result").is_none(), "reply={reply}");
    reply["error"]["code"].as_str().unwrap().to_string()
}

fn scoped_call(engine: &mut ScopedEngineMemory, request: Value) -> Value {
    let output = engine.execute_json(&request.to_string());
    let reply: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(reply["protocol_version"], json!(PROTOCOL_VERSION));
    reply
}

#[test]
fn json_handle_runs_memory_loop_and_checkpoints_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();

    let status = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "status"}),
    );
    assert_eq!(status["kind"], "status");
    assert_eq!(status["stats"]["memory_checkpoints"], 0);
    assert_eq!(status["stats"]["memory_branch"], "main");
    assert!(status["poisoned_reason"].is_null());

    let staged = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "stage",
            "params": {"kind": "action", "content": "打开设置页", "source": "protocol"}
        }),
    );
    assert_eq!(staged["kind"], "staged");
    assert_eq!(staged["record"]["content"], "打开设置页");

    // 没有 params 的 archive 等同于全部归档；serde default 必须工作。
    let archived = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "archive"}),
    );
    assert_eq!(archived["kind"], "archived");
    assert_eq!(archived["stats"]["archived"], 1);

    let namespace = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "create_namespace", "params": {"name": "alpha"}
        }),
    );
    assert_eq!(namespace["kind"], "namespace_created");
    assert_eq!(namespace["namespace"]["name"], "alpha");

    let remembered = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {
                "text": "alpha 默认端口是 7000",
                "category": "project_facts",
                "doc_id": "alpha_port",
                "namespace": "alpha",
                "source": "dialogue",
                "tags": ["network"],
                "importance": 4
            }
        }),
    );
    assert_eq!(remembered["kind"], "remembered");
    assert_eq!(remembered["result"]["status"], "created");
    assert_eq!(remembered["result"]["doc"]["namespace"], "alpha");
    assert_eq!(remembered["result"]["doc"]["importance"], 4);
    assert_eq!(remembered["result"]["doc"]["verified"], false);

    // 冲突闸门仍由核心执行：相似正文只报告，不覆盖；协议层不偷偷 confirm。
    let conflict = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {
                "text": "alpha 默认端口是 7001",
                "category": "project_facts",
                "namespace": "alpha"
            }
        }),
    );
    assert_eq!(conflict["result"]["status"], "needs_confirmation");
    assert_eq!(conflict["result"]["doc"]["text"], "alpha 默认端口是 7000");

    let recalled = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {"query": "默认端口", "top_k": 3, "namespace": "alpha"}
        }),
    );
    assert_eq!(recalled["kind"], "recalled");
    assert_eq!(recalled["hits"].as_array().unwrap().len(), 1);
    assert_eq!(recalled["hits"][0]["doc_id"], "alpha_port");
    assert!(recalled.get("passages").is_none());
    let tagged_recall = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {"query": "默认端口", "required_tags": ["network"], "namespace": "alpha"}
        }),
    );
    assert_eq!(tagged_recall["hits"].as_array().unwrap().len(), 1);
    let untagged_recall = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {"query": "默认端口", "required_tags": ["missing"], "namespace": "alpha"}
        }),
    );
    assert!(untagged_recall["hits"].as_array().unwrap().is_empty());
    let passage_recall = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {
                "query": "默认端口", "namespace": "alpha", "mode": "bm25",
                "passages": true, "passage_chars": 6, "passage_overlap": 1,
                "required_tags": ["network"], "top_k": 5
            }
        }),
    );
    assert_eq!(passage_recall["kind"], "recalled");
    assert!(passage_recall["hits"].as_array().unwrap().is_empty());
    let passages = passage_recall["passages"].as_array().unwrap();
    assert!(!passages.is_empty());
    assert_eq!(passages[0]["doc_id"], "alpha_port");
    assert!(passages[0]["passage"]
        .as_str()
        .unwrap()
        .contains("默认端口"));
    let default_mode_passages = error_code(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {"query": "默认端口", "passages": true}
        }),
    );
    assert_eq!(default_mode_passages, "invalid_input");

    let fetched = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "alpha_port"}
        }),
    );
    assert_eq!(fetched["kind"], "knowledge");
    assert_eq!(fetched["doc"]["doc_id"], "alpha_port");
    let missing = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "missing"}
        }),
    );
    assert!(missing["doc"].is_null());

    let listed = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "list_knowledge",
            "params": {"category": "project_facts"}
        }),
    );
    assert_eq!(listed["kind"], "knowledge_list");
    assert_eq!(listed["docs"].as_array().unwrap().len(), 1);

    let confirmed = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "confirm_knowledge", "params": {"doc_id": "alpha_port"}
        }),
    );
    assert_eq!(confirmed["kind"], "knowledge_confirmed");
    assert_eq!(confirmed["doc"]["verified"], true);
    assert_eq!(confirmed["doc"]["provenance"], "user");

    let episode = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "record_episode",
            "params": {
                "occurred_at": 10,
                "summary": "用户把部署窗口改到周三",
                "episode_id": "evt-1",
                "kind": "decision",
                "namespace": "alpha",
                "participants": ["user"],
                "participant_roles": [{"participant": "user", "role": "actor"}],
                "importance": 4,
                "tags": ["deploy"]
            }
        }),
    );
    assert_eq!(episode["kind"], "episode_recorded");
    assert_eq!(episode["episode"]["episode_id"], "evt-1");
    assert_eq!(episode["episode"]["participants"], json!(["user"]));

    let episodes = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "search_episodes",
            "params": {"query": "部署窗口", "namespace": "alpha"}
        }),
    );
    assert_eq!(episodes["kind"], "episodes_searched");
    assert_eq!(episodes["hits"].as_array().unwrap().len(), 1);
    assert_eq!(episodes["hits"][0]["episode"]["episode_id"], "evt-1");
    let tagged_episodes = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "search_episodes",
            "params": {"query": "部署窗口", "required_tags": ["deploy"]}
        }),
    );
    assert_eq!(tagged_episodes["hits"].as_array().unwrap().len(), 1);
    let untagged_episodes = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "search_episodes",
            "params": {"query": "部署窗口", "required_tags": ["missing"]}
        }),
    );
    assert!(untagged_episodes["hits"].as_array().unwrap().is_empty());

    let added = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "context_add",
            "params": {"text": "部署前检查清单", "source": "protocol"}
        }),
    );
    assert_eq!(added["kind"], "context_added");
    assert_eq!(added["added"], true);
    assert!(added["info"]["entry_count"].as_u64().unwrap() >= 1);

    let cleared = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "context_clear", "params": {"snapshot": false}
        }),
    );
    assert_eq!(cleared["kind"], "context_cleared");
    assert!(cleared["tokens_cleared"].as_u64().unwrap() > 0);
    assert_eq!(cleared["info"]["entry_count"], 0);

    let base = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "checkpoint_create",
            "params": {"name": "before_deploy", "message": "部署前完整记忆"}
        }),
    );
    assert_eq!(base["kind"], "checkpoint_created");
    assert_eq!(base["checkpoint"]["branch"], "main");
    assert_eq!(base["checkpoint"]["sequence"], 1);
    let base_id = base["checkpoint"]["checkpoint_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 检查点之后的写入应在本分支回退时消失；access/ 中的命名空间不回退。
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "检查点之后的新事实", "category": "lore", "doc_id": "after"}
        }),
    );
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "create_namespace", "params": {"name": "after_checkpoint"}
        }),
    );

    let restored = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "checkpoint_restore",
            "params": {"target": base_id}
        }),
    );
    assert_eq!(restored["kind"], "checkpoint_restored");
    assert_eq!(restored["report"]["previous_branch"], "main");
    assert_eq!(restored["report"]["branch"], "main");
    assert_eq!(restored["report"]["checkpoint_id"], base_id);
    assert_eq!(
        restored["report"]["safety_checkpoint"]["name"],
        "before-restore-before_deploy"
    );
    assert!(restored["report"]["safety_checkpoint"]["parent_checkpoint_id"].is_string());
    assert!(engine
        .hub()
        .list_namespaces()
        .iter()
        .any(|namespace| namespace.name == "after_checkpoint"));

    let after_restore = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "after"}
        }),
    );
    assert!(after_restore["doc"].is_null());
    let kept = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "alpha_port"}
        }),
    );
    assert_eq!(kept["doc"]["text"], "alpha 默认端口是 7000");

    let branches = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "checkpoint_branches"}),
    );
    assert_eq!(branches["kind"], "branches_listed");
    assert_eq!(branches["active_branch"], "main");

    let forked = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "checkpoint_restore",
            "params": {"target": "before_deploy", "branch": "what-if", "save_current": false}
        }),
    );
    assert_eq!(forked["kind"], "checkpoint_restored");
    assert_eq!(forked["report"]["previous_branch"], "main");
    assert_eq!(forked["report"]["branch"], "what-if");
    assert!(forked["report"]["safety_checkpoint"].is_null());

    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "what-if 分支的新事实", "category": "lore", "doc_id": "fork_fact"}
        }),
    );
    let fork_checkpoint = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "checkpoint_create", "params": {"name": "fork_base"}
        }),
    );
    assert_eq!(fork_checkpoint["checkpoint"]["branch"], "what-if");
    let fork_checkpoint_id = fork_checkpoint["checkpoint"]["checkpoint_id"]
        .as_str()
        .unwrap()
        .to_string();

    let listed = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "checkpoint_list"}),
    );
    assert_eq!(listed["kind"], "checkpoints_listed");
    assert_eq!(listed["checkpoints"].as_array().unwrap().len(), 3);

    let branches = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "checkpoint_branches"}),
    );
    assert_eq!(branches["active_branch"], "what-if");
    let records = branches["branches"].as_array().unwrap();
    let main = records.iter().find(|item| item["name"] == "main").unwrap();
    assert_eq!(main["active"], false);
    assert_eq!(main["head_checkpoint_id"], base_id);
    let fork = records
        .iter()
        .find(|item| item["name"] == "what-if")
        .unwrap();
    assert_eq!(fork["active"], true);
    assert_eq!(fork["forked_from_checkpoint_id"], base_id);
    assert_eq!(fork["head_checkpoint_id"], fork_checkpoint_id);

    // 句柄 drop 释放锁；重新打开保留分支与检查点。
    drop(engine);
    let mut reopened = EngineMemory::open(dir.path()).unwrap();
    let status = ok_result(
        &mut reopened,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "status"}),
    );
    assert_eq!(status["stats"]["memory_checkpoints"], 3);
    assert_eq!(status["stats"]["memory_branches"], 2);
    assert_eq!(status["stats"]["memory_branch"], "what-if");
    let fork_fact = ok_result(
        &mut reopened,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "fork_fact"}
        }),
    );
    assert_eq!(fork_fact["doc"]["text"], "what-if 分支的新事实");

    let deleted_base = ok_result(
        &mut reopened,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "checkpoint_delete",
            "params": {"checkpoint_id": "ckpt_missing"}
        }),
    );
    assert_eq!(deleted_base["kind"], "checkpoint_deleted");
    assert_eq!(deleted_base["deleted"], false);
    let protected = call(
        &mut reopened,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "checkpoint_delete", "params": {"checkpoint_id": base_id}
        }),
    );
    assert_eq!(protected["ok"], false);
    assert_eq!(protected["error"]["code"], "invalid_input");
}

#[test]
fn malformed_versions_and_semantic_errors_use_stable_codes_without_mutation() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "必须保留", "category": "lore", "doc_id": "keep"}
        }),
    );

    let malformed = engine.execute_json("{");
    let reply: Value = serde_json::from_str(&malformed).unwrap();
    assert_eq!(reply["protocol_version"], json!(PROTOCOL_VERSION));
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "invalid_command");

    assert_eq!(
        error_code(&mut engine, json!({"op": "status"})),
        "invalid_command"
    );
    assert_eq!(
        error_code(
            &mut engine,
            json!({"protocol_version": "7", "op": "status"})
        ),
        "invalid_command"
    );
    assert_eq!(
        error_code(
            &mut engine,
            json!({"protocol_version": PROTOCOL_VERSION + 1, "op": "status"})
        ),
        "unsupported_protocol_version"
    );
    assert_eq!(
        error_code(
            &mut engine,
            json!({"protocol_version": PROTOCOL_VERSION, "op": "no_such_op"})
        ),
        "invalid_command"
    );
    assert_eq!(
        error_code(
            &mut engine,
            json!({"protocol_version": PROTOCOL_VERSION, "op": "stage", "params": {"kind": "action"}})
        ),
        "invalid_command"
    );
    assert_eq!(
        error_code(
            &mut engine,
            json!({
                "protocol_version": PROTOCOL_VERSION, "op": "recall", "params": {"query": "必须保留", "top_k": 0}
            })
        ),
        "invalid_input"
    );
    assert_eq!(
        error_code(
            &mut engine,
            json!({
                "protocol_version": PROTOCOL_VERSION, "op": "remember",
                "params": {"text": "   ", "category": "lore"}
            })
        ),
        "invalid_input"
    );
    assert_eq!(
        error_code(
            &mut engine,
            json!({
                "protocol_version": PROTOCOL_VERSION, "op": "checkpoint_restore",
                "params": {"target": "missing"}
            })
        ),
        "not_found"
    );

    let kept = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "keep"}
        }),
    );
    assert_eq!(kept["doc"]["text"], "必须保留");
    let status = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "status"}),
    );
    assert_eq!(status["stats"]["knowledge_docs"], 1);
    assert_eq!(status["stats"]["memory_checkpoints"], 0);
    assert_eq!(status["stats"]["memory_branch"], "main");
}

#[test]
fn typed_execute_and_wire_encoding_share_the_same_contract() {
    let dir = tempfile::tempdir().unwrap();
    let config = agfm_core::Config::new(dir.path()).with_rag_top_k(2);
    let mut engine = EngineMemory::open_with_config(config).unwrap();

    let reply = engine.execute(EngineCommand::Status).unwrap();
    let agfm_core_protocol::EngineReply::Status { stats, .. } = reply else {
        panic!("expected Status reply");
    };
    assert_eq!(stats.knowledge_docs, 0);

    engine
        .execute(EngineCommand::CreateNamespace {
            params: agfm_core_protocol::CreateNamespaceParams {
                name: "typed".to_string(),
            },
        })
        .unwrap();
    let reply = engine
        .execute(EngineCommand::Remember {
            params: RememberParams {
                text: "typed 写入的事实".to_string(),
                category: "notes".to_string(),
                doc_id: Some("typed_doc".to_string()),
                namespace: Some("typed".to_string()),
                source: Some("protocol-test".to_string()),
                provenance: None,
                verified: false,
                confidence: None,
                tags: vec!["typed".to_string()],
                concepts: Vec::new(),
                evidence: Vec::new(),
                vector: None,
                importance: None,
                pinned: false,
                ttl: None,
                last_reinforced_at: None,
                claim_key: None,
                valid_from: None,
                valid_until: None,
                supersedes: None,
                confirm: false,
            },
        })
        .unwrap();
    let agfm_core_protocol::EngineReply::Remembered { result } = reply else {
        panic!("expected Remembered reply");
    };
    assert_eq!(result.status, agfm_core::RememberStatus::Created);
    assert_eq!(result.doc.unwrap().doc_id, "typed_doc");

    let reply = engine
        .execute(EngineCommand::Recall {
            params: agfm_core_protocol::RecallParams {
                query: "typed".to_string(),
                top_k: Some(1),
                category: None,
                namespace: Some("typed".to_string()),
                mode: Some(agfm_core::SearchMode::Bm25),
                query_vector: None,
                include_archived: false,
                required_tags: Vec::new(),
                passages: false,
                passage_chars: None,
                passage_overlap: None,
                as_of: None,
            },
        })
        .unwrap();
    let agfm_core_protocol::EngineReply::Recalled {
        hits,
        passages: None,
    } = reply
    else {
        panic!("expected Recalled reply");
    };
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].doc_id, "typed_doc");

    // 类型化命令的规范线格式也必须可被 JSON 入口执行。
    let encoded = EngineMemory::encode_command(&EngineCommand::CreateNamespace {
        params: agfm_core_protocol::CreateNamespaceParams {
            name: "encoded".to_string(),
        },
    })
    .unwrap();
    let encoded_value: Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(encoded_value["protocol_version"], json!(PROTOCOL_VERSION));
    let reply = call(&mut engine, encoded_value);
    assert_eq!(reply["result"]["namespace"]["name"], "encoded");

    let checkpoint = engine
        .execute(EngineCommand::CheckpointCreate {
            params: agfm_core_protocol::CheckpointCreateParams {
                name: "typed_base".to_string(),
                message: None,
            },
        })
        .unwrap();
    let agfm_core_protocol::EngineReply::CheckpointCreated { checkpoint } = checkpoint else {
        panic!("expected CheckpointCreated reply");
    };
    let restored = engine
        .execute(EngineCommand::CheckpointRestore {
            params: CheckpointRestoreParams::new(&checkpoint.checkpoint_id).save_current(false),
        })
        .unwrap();
    let agfm_core_protocol::EngineReply::CheckpointRestored { report } = restored else {
        panic!("expected CheckpointRestored reply");
    };
    assert!(report.safety_checkpoint.is_none());
    assert_eq!(report.branch, "main");

    // v2 起核心配额拒绝有独立的稳定错误码。
    let limited_config = agfm_core::Config::new(dir.path().join("limited"))
        .with_quota_policy(agfm_core::QuotaPolicy::new().with_max_record_bytes(64));
    let mut limited = EngineMemory::open_with_config(limited_config).unwrap();
    let reply = call(
        &mut limited,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "这条知识会超过很小的单条字节配额"}
        }),
    );
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["error"]["code"], "quota_exceeded");
    assert!(reply["error"]["message"]
        .as_str()
        .unwrap()
        .contains("超出配额"));
}

#[test]
fn envelope_parser_rejects_forged_responses_and_handle_owns_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();

    let success = engine.execute_json(r#"{"protocol_version":10,"op":"status"}"#);
    let result = EngineMemory::parse_envelope(&success).unwrap();
    assert_eq!(result["kind"], "status");

    let failure = engine
        .execute_json(r#"{"protocol_version":10,"op":"recall","params":{"query":"x","top_k":0}}"#);
    let error = EngineMemory::parse_envelope(&failure).unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    let wrong_version = EngineMemory::parse_envelope(
        r#"{"protocol_version":11,"ok":true,"result":{"kind":"status"}}"#,
    )
    .unwrap_err();
    assert_eq!(
        error_code_from(&wrong_version),
        "unsupported_protocol_version"
    );

    let forged = EngineMemory::parse_envelope(r#"{"protocol_version":10,"ok":true}"#).unwrap_err();
    assert_eq!(error_code_from(&forged), "invalid_response");
    let bad_json = EngineMemory::parse_envelope("{").unwrap_err();
    assert_eq!(error_code_from(&bad_json), "invalid_response");
    let dual = EngineMemory::parse_envelope(
        r#"{"protocol_version":10,"ok":true,"result":{},"error":{"code":"io","message":"x"}}"#,
    )
    .unwrap_err();
    assert_eq!(error_code_from(&dual), "invalid_response");
    let forged_error = EngineMemory::parse_envelope(
        r#"{"protocol_version":10,"ok":false,"error":{"code":"made_up","message":"x"}}"#,
    )
    .unwrap_err();
    assert_eq!(error_code_from(&forged_error), "invalid_response");

    let second = match EngineMemory::open(dir.path()) {
        Ok(_) => panic!("second handle must not acquire the same workspace lock"),
        Err(error) => error,
    };
    assert_eq!(second.code, ErrorCode::Locked);
    drop(engine);
    let mut reopened = EngineMemory::open(dir.path()).unwrap();
    let reply = call(
        &mut reopened,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "status"}),
    );
    assert_eq!(reply["ok"], true);
}

#[test]
fn protocol_v2_write_batch_exposes_core_batch_and_rolls_back_on_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();

    let reply = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remember", "params": {"text": "批内知识一", "doc_id": "wb1", "category": "lore"}},
                {"op": "record_episode", "params": {"occurred_at": 10, "summary": "批内事件", "episode_id": "we1"}},
                {"op": "remember", "params": {"text": "批内知识二", "doc_id": "wb2", "category": "lore2"}}
            ]}
        }),
    );
    assert_eq!(reply["kind"], "batch_written");
    let outcomes = reply["report"]["outcomes"].as_array().unwrap();
    assert_eq!(outcomes.len(), 3);
    assert_eq!(outcomes[0]["kind"], "remembered");
    assert_eq!(outcomes[0]["result"]["doc"]["doc_id"], "wb1");
    assert_eq!(outcomes[1]["kind"], "episode_recorded");
    assert_eq!(outcomes[1]["episode"]["episode_id"], "we1");
    assert_eq!(outcomes[2]["kind"], "remembered");
    assert_eq!(outcomes[2]["result"]["doc"]["doc_id"], "wb2");
    let fetched = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "wb1"}
        }),
    );
    assert_eq!(fetched["doc"]["text"], "批内知识一");

    let failed = call(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remember", "params": {"text": "应被回滚", "doc_id": "wb_rollback", "category": "rollback_scope"}},
                {"op": "record_episode", "params": {"occurred_at": 20, "summary": "坏因果", "episode_id": "we_bad", "caused_by": ["missing"]}}
            ]}
        }),
    );
    assert_eq!(failed["ok"], false);
    assert_eq!(failed["error"]["code"], "invalid_input");
    let rolled_back = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "wb_rollback"}
        }),
    );
    assert!(rolled_back["doc"].is_null());
    let kept = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "wb2"}
        }),
    );
    assert_eq!(kept["doc"]["text"], "批内知识二");

    let empty = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "write_batch", "params": {"writes": []}}),
    );
    assert_eq!(empty["kind"], "batch_written");
    assert!(empty["report"]["outcomes"].as_array().unwrap().is_empty());
    assert_eq!(
        error_code(
            &mut engine,
            json!({"protocol_version": PROTOCOL_VERSION, "op": "write_batch", "params": {}})
        ),
        "invalid_command"
    );
    let v1 = call(&mut engine, json!({"protocol_version": 1, "op": "status"}));
    assert_eq!(v1["ok"], false);
    assert_eq!(v1["error"]["code"], "unsupported_protocol_version");
    assert_eq!(v1["protocol_version"], json!(PROTOCOL_VERSION));
}

#[test]
fn protocol_v5_write_batch_can_remove_knowledge_and_episodes() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remember", "params": {"text": "待删知识", "doc_id": "pk_del", "category": "lore"}},
                {"op": "remember", "params": {"text": "保留知识", "doc_id": "pk_keep", "category": "lore"}},
                {"op": "record_episode", "params": {"occurred_at": 10, "summary": "待删事件", "episode_id": "pe_del"}},
                {"op": "record_episode", "params": {"occurred_at": 11, "summary": "保留事件", "episode_id": "pe_keep"}}
            ]}
        }),
    );

    let removed = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remove_knowledge", "params": {"doc_id": "pk_del"}},
                {"op": "remove_episode", "params": {"episode_id": "pe_del"}},
                {"op": "remove_knowledge", "params": {"doc_id": "missing_k"}},
                {"op": "remove_episode", "params": {"episode_id": "missing_e"}}
            ]}
        }),
    );
    assert_eq!(removed["kind"], "batch_written");
    let outcomes = removed["report"]["outcomes"].as_array().unwrap();
    assert_eq!(outcomes.len(), 4);
    assert_eq!(outcomes[0]["kind"], "knowledge_removed");
    assert_eq!(outcomes[0]["doc_id"], "pk_del");
    assert_eq!(outcomes[0]["removed"], true);
    assert_eq!(outcomes[1]["kind"], "episode_removed");
    assert_eq!(outcomes[1]["episode_id"], "pe_del");
    assert_eq!(outcomes[1]["removed"], true);
    assert_eq!(outcomes[2]["kind"], "knowledge_removed");
    assert_eq!(outcomes[2]["doc_id"], "missing_k");
    assert_eq!(outcomes[2]["removed"], false);
    assert_eq!(outcomes[3]["kind"], "episode_removed");
    assert_eq!(outcomes[3]["episode_id"], "missing_e");
    assert_eq!(outcomes[3]["removed"], false);
    assert!(engine.hub().get_knowledge("pk_del").is_none());
    assert!(engine.hub().get_episode("pe_del").is_none());
    assert!(engine.hub().get_knowledge("pk_keep").is_some());
    assert!(engine.hub().get_episode("pe_keep").is_some());

    // 批内先删后失败：整批恢复，删除也是事务的一部分。
    let failed = call(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remove_knowledge", "params": {"doc_id": "pk_keep"}},
                {"op": "remember", "params": {"text": "", "doc_id": "invalid", "category": "lore"}}
            ]}
        }),
    );
    assert_eq!(failed["ok"], false);
    assert_eq!(failed["error"]["code"], "invalid_input");
    assert!(engine.hub().get_knowledge("pk_keep").is_some());
    assert!(engine.hub().get_knowledge("invalid").is_none());

    let old = call(
        &mut engine,
        json!({"protocol_version": 5, "op": "write_batch", "params": {"writes": []}}),
    );
    assert_eq!(old["ok"], false);
    assert_eq!(old["error"]["code"], "unsupported_protocol_version");
    assert_eq!(old["protocol_version"], json!(PROTOCOL_VERSION));
}

#[test]
fn protocol_v3_reads_and_replaces_quota_policy_and_reports_usage() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();

    let initial = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "get_quota"}),
    );
    assert_eq!(initial["kind"], "quota");
    assert!(initial["policy"]["max_record_bytes"].is_null());
    assert_eq!(initial["usage"]["total_record_bytes"], 0);

    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "配额观测知识", "doc_id": "quota_k", "category": "lore"}
        }),
    );
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "record_episode",
            "params": {"occurred_at": 1, "summary": "配额观测事件", "episode_id": "quota_e"}
        }),
    );
    let before = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "get_quota"}),
    );
    let usage = &before["usage"];
    assert_eq!(usage["knowledge_docs_by_namespace"]["default"], 1);
    assert_eq!(usage["episodes_by_namespace"]["default"], 1);
    let knowledge_bytes = usage["knowledge_bytes"].as_u64().unwrap();
    let episode_bytes = usage["episode_bytes"].as_u64().unwrap();
    let total = usage["total_record_bytes"].as_u64().unwrap();
    assert!(knowledge_bytes > 0 && episode_bytes > 0);
    assert_eq!(total, knowledge_bytes + episode_bytes);

    let set = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "set_quota_policy",
            "params": {"policy": {"max_total_record_bytes": total, "max_batch_operations": 1}}
        }),
    );
    assert_eq!(set["kind"], "quota_policy_set");
    assert_eq!(set["policy"]["max_total_record_bytes"], total);
    assert_eq!(set["policy"]["max_batch_operations"], 1);
    assert!(set["policy"]["max_record_bytes"].is_null());
    assert_eq!(set["usage"]["total_record_bytes"], total);

    let blocked = call(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "超限新增", "doc_id": "quota_blocked", "category": "lore"}
        }),
    );
    assert_eq!(blocked["ok"], false);
    assert_eq!(blocked["error"]["code"], "quota_exceeded");
    let after_blocked = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "get_quota"}),
    );
    assert_eq!(after_blocked["usage"]["total_record_bytes"], total);

    let invalid = call(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "set_quota_policy",
            "params": {"policy": {"max_record_bytes": 0}}
        }),
    );
    assert_eq!(invalid["ok"], false);
    assert_eq!(invalid["error"]["code"], "config");
    // 非法策略不改变当前策略。
    let kept = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "get_quota"}),
    );
    assert_eq!(kept["policy"]["max_total_record_bytes"], total);
    assert_eq!(kept["policy"]["max_batch_operations"], 1);

    let unlimited = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "set_quota_policy", "params": {"policy": {}}}),
    );
    assert!(unlimited["policy"]["max_total_record_bytes"].is_null());
    assert!(unlimited["policy"]["max_batch_operations"].is_null());
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "重置后新增", "doc_id": "quota_after_reset", "category": "lore"}
        }),
    );

    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "set_quota_policy",
            "params": {"policy": {"max_batch_operations": 1}}
        }),
    );
    let batch_blocked = call(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remember", "params": {"text": "批量一", "doc_id": "quota_b1", "category": "batch"}},
                {"op": "remember", "params": {"text": "批量二", "doc_id": "quota_b2", "category": "batch"}}
            ]}
        }),
    );
    assert_eq!(batch_blocked["ok"], false);
    assert_eq!(batch_blocked["error"]["code"], "quota_exceeded");
    let b1 = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge", "params": {"doc_id": "quota_b1"}
        }),
    );
    assert!(b1["doc"].is_null());
    let v2 = call(&mut engine, json!({"protocol_version": 2, "op": "status"}));
    assert_eq!(v2["ok"], false);
    assert_eq!(v2["error"]["code"], "unsupported_protocol_version");
    assert_eq!(v2["protocol_version"], json!(PROTOCOL_VERSION));
}

#[test]
fn protocol_v5_reports_workspace_usage_across_all_areas() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();
    let initial = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "get_workspace_usage"}),
    );
    assert_eq!(initial["kind"], "workspace_usage");
    let initial_usage = &initial["usage"];
    let initial_total = initial_usage["total_bytes"].as_u64().unwrap();
    assert!(initial_total > 0);
    let initial_areas = initial_usage["by_area"].as_object().unwrap();
    assert_eq!(initial_areas.len(), 13);
    assert_eq!(initial_areas["knowledge"], 0);
    assert_eq!(
        initial_total,
        initial_areas
            .values()
            .map(|value| value.as_u64().unwrap())
            .sum::<u64>()
    );

    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "占用观测知识", "doc_id": "usage_k", "category": "lore"}
        }),
    );
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "record_episode",
            "params": {"occurred_at": 1, "summary": "占用观测事件", "episode_id": "usage_e"}
        }),
    );
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "checkpoint_create",
            "params": {"name": "usage_snapshot", "message": "占用观测检查点"}
        }),
    );
    let after = ok_result(
        &mut engine,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "get_workspace_usage"}),
    );
    let usage = &after["usage"];
    let areas = usage["by_area"].as_object().unwrap();
    assert!(areas["knowledge"].as_u64().unwrap() > 0);
    assert!(areas["episodes"].as_u64().unwrap() > 0);
    assert!(areas["checkpoints"].as_u64().unwrap() > 0);
    let total = usage["total_bytes"].as_u64().unwrap();
    assert!(total > initial_total);
    assert_eq!(
        total,
        areas
            .values()
            .map(|value| value.as_u64().unwrap())
            .sum::<u64>()
    );

    let v4 = call(
        &mut engine,
        json!({"protocol_version": 5, "op": "get_workspace_usage"}),
    );
    assert_eq!(v4["ok"], false);
    assert_eq!(v4["error"]["code"], "unsupported_protocol_version");
    assert_eq!(v4["protocol_version"], json!(PROTOCOL_VERSION));
}

#[test]
fn protocol_v6_write_batch_exposes_graph_operations() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();
    let created = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "upsert_concept", "params": {
                    "concept_id": "g_alpha", "name": "Alpha", "aliases": ["A"], "description": "alpha concept"
                }},
                {"op": "upsert_concept", "params": {"concept_id": "g_beta", "name": "Beta", "namespace": "default"}},
                {"op": "relate", "params": {
                    "from": "g_alpha", "to": "g_beta", "kind": "depends_on", "weight": 0.8, "note": "batch relation"
                }}
            ]}
        }),
    );
    assert_eq!(created["kind"], "batch_written");
    let outcomes = created["report"]["outcomes"].as_array().unwrap();
    assert_eq!(outcomes.len(), 3);
    assert_eq!(outcomes[0]["kind"], "concept_upserted");
    assert_eq!(outcomes[0]["concept"]["concept_id"], "g_alpha");
    assert_eq!(outcomes[0]["concept"]["namespace"], "default");
    assert_eq!(outcomes[0]["concept"]["aliases"][0], "A");
    assert_eq!(outcomes[0]["concept"]["description"], "alpha concept");
    assert_eq!(outcomes[1]["kind"], "concept_upserted");
    assert_eq!(outcomes[1]["concept"]["concept_id"], "g_beta");
    assert_eq!(outcomes[2]["kind"], "relation_related");
    assert_eq!(outcomes[2]["relation"]["from"], "g_alpha");
    assert_eq!(outcomes[2]["relation"]["to"], "g_beta");
    assert_eq!(outcomes[2]["relation"]["kind"], "depends_on");
    assert_eq!(outcomes[2]["relation"]["weight"], 0.8);
    assert_eq!(outcomes[2]["relation"]["note"], "batch relation");
    assert!(engine.hub().get_concept("g_alpha").is_some());
    assert_eq!(engine.hub().list_relations(None).len(), 1);

    let removed = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remove_concept", "params": {"concept_id": "g_beta"}},
                {"op": "unrelate", "params": {"relation_id": "missing_relation"}},
                {"op": "remove_concept", "params": {"concept_id": "missing_concept"}}
            ]}
        }),
    );
    let outcomes = removed["report"]["outcomes"].as_array().unwrap();
    assert_eq!(outcomes.len(), 3);
    assert_eq!(outcomes[0]["kind"], "concept_removed");
    assert_eq!(outcomes[0]["concept_id"], "g_beta");
    assert_eq!(outcomes[0]["removed"], true);
    assert_eq!(outcomes[1]["kind"], "relation_unrelated");
    assert_eq!(outcomes[1]["relation_id"], "missing_relation");
    assert_eq!(outcomes[1]["removed"], false);
    assert_eq!(outcomes[2]["kind"], "concept_removed");
    assert_eq!(outcomes[2]["concept_id"], "missing_concept");
    assert_eq!(outcomes[2]["removed"], false);
    assert!(engine.hub().get_concept("g_beta").is_none());
    assert!(engine.hub().list_relations(None).is_empty());
}

#[test]
fn scoped_handle_enforces_token_rights_and_rejects_host_commands() {
    let dir = tempfile::tempdir().unwrap();
    let token = {
        let mut admin = MemoryHub::open(dir.path()).unwrap();
        admin.create_namespace("alpha").unwrap();
        admin.create_namespace("beta").unwrap();
        admin
            .remember(
                RememberRequest::new("alpha 权限内知识", "lore")
                    .doc_id("alpha_doc")
                    .namespace("alpha"),
            )
            .unwrap();
        admin
            .remember(
                RememberRequest::new("beta 隐藏知识", "lore")
                    .doc_id("beta_doc")
                    .namespace("beta")
                    .vector(vec![0.1, 0.2]),
            )
            .unwrap();
        admin
            .record_episode(
                agfm_core::EpisodeRequest::new(1, "beta hidden cause")
                    .episode_id("hidden_cause")
                    .namespace("beta"),
            )
            .unwrap();
        admin
            .grant_capability(
                GrantRequest::new("scoped-agent")
                    .right(AccessRight::Read)
                    .right(AccessRight::Write)
                    .namespace("alpha"),
            )
            .unwrap()
            .token
    };

    let mut scoped = ScopedEngineMemory::open(dir.path(), token).unwrap();
    let recalled = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {"query": "知识", "top_k": 10}
        }),
    );
    assert_eq!(recalled["ok"], true, "recall={recalled}");
    let hits = recalled["result"]["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1, "beta must be hidden: {recalled}");
    assert_eq!(hits[0]["doc_id"], "alpha_doc");
    let scoped_passages = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {
                "query": "权限内知识", "mode": "bm25", "passages": true,
                "passage_chars": 10, "passage_overlap": 1, "top_k": 10
            }
        }),
    );
    assert_eq!(scoped_passages["ok"], true, "passages={scoped_passages}");
    assert!(scoped_passages["result"]["hits"]
        .as_array()
        .unwrap()
        .is_empty());
    let passage_hits = scoped_passages["result"]["passages"].as_array().unwrap();
    assert!(!passage_hits.is_empty());
    assert!(passage_hits.iter().all(|hit| hit["namespace"] == "alpha"));
    let denied_passages = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {
                "query": "知识", "mode": "bm25", "passages": true,
                "namespace": "beta"
            }
        }),
    );
    assert_eq!(denied_passages["ok"], false);
    assert_eq!(denied_passages["error"]["code"], "permission_denied");
    let denied_vector = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {"query": "hidden", "mode": "vector", "query_vector": [0.1]}
        }),
    );
    assert_eq!(denied_vector["ok"], false, "vector={denied_vector}");
    assert_eq!(denied_vector["error"]["code"], "invalid_input");
    let vector_message = denied_vector["error"]["message"].as_str().unwrap();
    assert!(!vector_message.contains("beta_doc"), "{vector_message}");
    assert!(!vector_message.contains("维度 2"), "{vector_message}");

    let listed = scoped_call(
        &mut scoped,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "list_knowledge"}),
    );
    assert_eq!(listed["ok"], true, "list={listed}");
    let docs = listed["result"]["docs"].as_array().unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0]["doc_id"], "alpha_doc");

    let denied_read = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "get_knowledge",
            "params": {"doc_id": "beta_doc"}
        }),
    );
    assert_eq!(denied_read["ok"], false);
    assert_eq!(denied_read["error"]["code"], "permission_denied");

    let denied_write = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "越权写入", "category": "lore", "doc_id": "beta_new", "namespace": "beta"}
        }),
    );
    assert_eq!(denied_write["ok"], false);
    assert_eq!(denied_write["error"]["code"], "permission_denied");
    let allowed_write = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {"text": "苹果香蕉樱桃", "category": "lore", "doc_id": "alpha_new", "namespace": "alpha"}
        }),
    );
    assert_eq!(allowed_write["ok"], true, "remember={allowed_write}");
    assert_eq!(allowed_write["result"]["kind"], "remembered");

    // write-only 令牌不能通过 JSON 字段声明已确认 / 用户来源；批次中夹带同样整批拒绝。
    for (doc_id, field, value) in [
        ("forged_verified", "verified", json!(true)),
        ("forged_provenance", "provenance", json!("user")),
        ("forged_source", "source", json!("user-confirmed")),
    ] {
        let mut params = json!({
            "text": "不应被确认的字段", "category": "lore", "doc_id": doc_id, "namespace": "alpha"
        });
        params[field] = value;
        let denied = scoped_call(
            &mut scoped,
            json!({"protocol_version": PROTOCOL_VERSION, "op": "remember", "params": params}),
        );
        assert_eq!(denied["ok"], false, "{doc_id}: {denied}");
        assert_eq!(denied["error"]["code"], "permission_denied");
    }
    let denied_confirmation_batch = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remember", "params": {"text": "不应落盘的第一项", "category": "lore", "doc_id": "batch_without_confirm", "namespace": "alpha"}},
                {"op": "remember", "params": {"text": "不应自行确认的第二项", "category": "lore", "doc_id": "batch_forged_verified", "namespace": "alpha", "verified": true}}
            ]}
        }),
    );
    assert_eq!(denied_confirmation_batch["ok"], false);
    assert_eq!(
        denied_confirmation_batch["error"]["code"],
        "permission_denied"
    );
    let after_denied_confirmation = scoped_call(
        &mut scoped,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "list_knowledge"}),
    );
    let ids_after_denial: Vec<&str> = after_denied_confirmation["result"]["docs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|doc| doc["doc_id"].as_str().unwrap())
        .collect();
    assert!(!ids_after_denial.contains(&"batch_without_confirm"));
    assert!(!ids_after_denial.contains(&"forged_verified"));

    // 核心会 trim Episode ID / caused_by；前后空白不能绕过作用域归属预检。
    for (episode_id, caused_by) in [
        ("  hidden_cause  ", serde_json::json!([])),
        (
            "probe_hidden_cause",
            serde_json::json!(["  hidden_cause  "]),
        ),
    ] {
        let denied = scoped_call(
            &mut scoped,
            json!({
                "protocol_version": PROTOCOL_VERSION, "op": "record_episode",
                "params": {
                    "occurred_at": 2, "summary": "padded hidden probe",
                    "episode_id": episode_id, "namespace": "alpha", "caused_by": caused_by
                }
            }),
        );
        assert_eq!(denied["ok"], false, "padded episode={denied}");
        assert_eq!(denied["error"]["code"], "permission_denied");
        let message = denied["error"]["message"].as_str().unwrap();
        assert!(
            !message.contains("beta"),
            "hidden namespace leaked: {message}"
        );
    }

    let episode = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "record_episode",
            "params": {"occurred_at": 1, "summary": "alpha 权限内事件", "episode_id": "alpha_event", "namespace": "alpha"}
        }),
    );
    assert_eq!(episode["ok"], true, "episode={episode}");
    let searched = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "search_episodes",
            "params": {"query": "权限内事件"}
        }),
    );
    assert_eq!(searched["ok"], true, "search={searched}");
    assert_eq!(searched["result"]["hits"].as_array().unwrap().len(), 1);
    assert_eq!(
        searched["result"]["hits"][0]["episode"]["episode_id"],
        "alpha_event"
    );

    for op in ["status", "checkpoint_list", "get_workspace_usage"] {
        let denied = scoped_call(
            &mut scoped,
            json!({"protocol_version": PROTOCOL_VERSION, "op": op}),
        );
        assert_eq!(denied["ok"], false, "{op}: {denied}");
        assert_eq!(
            denied["error"]["code"], "permission_denied",
            "{op}: {denied}"
        );
    }
    let empty_batch = scoped_call(
        &mut scoped,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "write_batch", "params": {"writes": []}}),
    );
    assert_eq!(empty_batch["ok"], true, "empty batch={empty_batch}");
    assert_eq!(
        empty_batch["result"]["report"]["outcomes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let allowed_batch = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remember", "params": {"text": "量子纠缠实验", "category": "lore", "doc_id": "alpha_batch", "namespace": "alpha"}},
                {"op": "remove_knowledge", "params": {"doc_id": "alpha_doc"}},
                {"op": "remove_episode", "params": {"episode_id": "alpha_event"}},
                {"op": "remove_knowledge", "params": {"doc_id": "missing_k"}}
            ]}
        }),
    );
    assert_eq!(allowed_batch["ok"], true, "batch={allowed_batch}");
    let outcomes = allowed_batch["result"]["report"]["outcomes"]
        .as_array()
        .unwrap();
    assert_eq!(outcomes.len(), 4);
    assert_eq!(outcomes[0]["kind"], "remembered");
    assert_eq!(outcomes[1]["kind"], "knowledge_removed");
    assert_eq!(outcomes[1]["removed"], true);
    assert_eq!(outcomes[2]["kind"], "episode_removed");
    assert_eq!(outcomes[2]["removed"], true);
    assert_eq!(outcomes[3]["kind"], "knowledge_removed");
    assert_eq!(outcomes[3]["removed"], false);

    // 第一项本来允许，第二项删除 beta 被拒绝：整批在预检阶段拒绝，第一项也不得写入。
    let denied_batch = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "remember", "params": {"text": "不应落盘", "category": "lore", "doc_id": "alpha_rollback", "namespace": "alpha"}},
                {"op": "remove_knowledge", "params": {"doc_id": "beta_doc"}}
            ]}
        }),
    );
    assert_eq!(denied_batch["ok"], false);
    assert_eq!(denied_batch["error"]["code"], "permission_denied");
    let allowed_graph_batch = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "upsert_concept", "params": {"concept_id": "alpha_one", "name": "Alpha One", "namespace": "alpha"}},
                {"op": "upsert_concept", "params": {"concept_id": "alpha_two", "name": "Alpha Two", "namespace": "alpha"}},
                {"op": "relate", "params": {"from": "alpha_one", "to": "alpha_two", "kind": "supports"}}
            ]}
        }),
    );
    assert_eq!(
        allowed_graph_batch["ok"], true,
        "graph={allowed_graph_batch}"
    );
    let graph_outcomes = allowed_graph_batch["result"]["report"]["outcomes"]
        .as_array()
        .unwrap();
    assert_eq!(graph_outcomes.len(), 3);
    assert_eq!(graph_outcomes[0]["kind"], "concept_upserted");
    assert_eq!(graph_outcomes[1]["kind"], "concept_upserted");
    assert_eq!(graph_outcomes[2]["kind"], "relation_related");
    let denied_graph_batch = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "write_batch",
            "params": {"writes": [
                {"op": "upsert_concept", "params": {"concept_id": "beta_graph", "name": "Beta Graph", "namespace": "beta"}}
            ]}
        }),
    );
    assert_eq!(denied_graph_batch["ok"], false);
    assert_eq!(denied_graph_batch["error"]["code"], "permission_denied");
    let listed_after = scoped_call(
        &mut scoped,
        json!({"protocol_version": PROTOCOL_VERSION, "op": "list_knowledge"}),
    );
    let docs_after = listed_after["result"]["docs"].as_array().unwrap();
    assert_eq!(docs_after.len(), 2, "list={listed_after}");
    let ids: Vec<&str> = docs_after
        .iter()
        .map(|doc| doc["doc_id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"alpha_new"));
    assert!(ids.contains(&"alpha_batch"));
    assert!(!ids.contains(&"alpha_rollback"));

    for old_version in [5, 6, 7, 8, 9] {
        let request = format!(r#"{{"protocol_version":{old_version},"op":"status"}}"#);
        let bad_version: Value = serde_json::from_str(&scoped.execute_json(&request)).unwrap();
        assert_eq!(bad_version["ok"], false);
        assert_eq!(bad_version["error"]["code"], "unsupported_protocol_version");
        assert_eq!(bad_version["protocol_version"], json!(PROTOCOL_VERSION));
    }
}

#[test]
fn protocol_v8_recalls_budgeted_evidence_and_enforces_token_scope() {
    let dir = tempfile::tempdir().unwrap();
    let token = {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.create_namespace("alpha").unwrap();
        hub.create_namespace("beta").unwrap();
        hub.remember(
            RememberRequest::new("quasar alpha launch checklist", "ops")
                .namespace("alpha")
                .doc_id("alpha-doc"),
        )
        .unwrap();
        hub.remember(
            RememberRequest::new("quasar BETA_SECRET launch note", "ops")
                .namespace("beta")
                .doc_id("beta-doc"),
        )
        .unwrap();
        hub.grant_capability(
            GrantRequest::new("protocol-evidence-reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap()
        .token
    };

    let request = json!({
        "protocol_version": PROTOCOL_VERSION,
        "op": "recall_evidence",
        "params": {
            "query": "quasar",
            "token_budget": 1000,
            "include_passages": false,
            "include_episodes": false,
            "include_graph": false
        }
    });
    {
        let mut engine = EngineMemory::open(dir.path()).unwrap();
        let result = ok_result(&mut engine, request.clone());
        assert_eq!(result["kind"], "evidence_recalled");
        let pack = &result["pack"];
        assert_eq!(pack["token_budget"], 1000);
        let used = pack["used_tokens"].as_u64().unwrap();
        assert!(used > 0 && used <= 1000);
        assert_eq!(pack["remaining_tokens"], json!(1000 - used));
        assert_eq!(pack["items"].as_array().unwrap().len(), 2);
        assert_eq!(pack["items"][0]["kind"], "knowledge");
        assert_eq!(pack["items"][0]["reasons"][0], "direct_knowledge_match");
        assert!(pack["items"][0]["score"]["total"].is_number());
        assert_eq!(
            pack["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["token_estimate"].as_u64().unwrap())
                .sum::<u64>(),
            pack["used_tokens"].as_u64().unwrap()
        );
    }

    let mut scoped = ScopedEngineMemory::open(dir.path(), token).unwrap();
    let scoped_reply = scoped_call(&mut scoped, request);
    assert_eq!(scoped_reply["ok"], true, "{scoped_reply}");
    let pack = &scoped_reply["result"]["pack"];
    assert_eq!(pack["items"].as_array().unwrap().len(), 1);
    assert_eq!(pack["items"][0]["citation"]["namespace"], "alpha");
    assert!(pack["items"][0]["text"].as_str().unwrap().contains("alpha"));
    assert!(!pack.to_string().contains("BETA_SECRET"));
    let denied = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION,
            "op": "recall_evidence",
            "params": {"query": "quasar", "token_budget": 100, "namespace": "beta"}
        }),
    );
    assert_eq!(denied["ok"], false);
    assert_eq!(denied["error"]["code"], "permission_denied");
    let invalid = scoped_call(
        &mut scoped,
        json!({
            "protocol_version": PROTOCOL_VERSION,
            "op": "recall_evidence",
            "params": {"query": "quasar", "token_budget": 0}
        }),
    );
    assert_eq!(invalid["ok"], false);
    assert_eq!(invalid["error"]["code"], "invalid_input");
}

#[test]
fn protocol_v9_audits_and_explicitly_quarantines_invalid_derived_knowledge_as_host_only() {
    let dir = tempfile::tempdir().unwrap();
    let token = {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        let episode = hub
            .record_episode(agfm_core::EpisodeRequest::new(10, "derived source fact"))
            .unwrap();
        hub.remember_from_episode(
            &episode.episode_id,
            RememberRequest::new("derived source fact", "ops").doc_id("derived-protocol"),
        )
        .unwrap();
        hub.retract_episode(&episode.episode_id, "wrong source", 20)
            .unwrap();
        hub.grant_capability(
            GrantRequest::new("derived-reader")
                .right(AccessRight::Read)
                .namespace("default"),
        )
        .unwrap()
        .token
    };
    {
        let mut engine = EngineMemory::open(dir.path()).unwrap();
        let audit = ok_result(
            &mut engine,
            json!({"protocol_version": PROTOCOL_VERSION, "op": "audit_derived_memory"}),
        );
        assert_eq!(audit["kind"], "derived_memory_audited");
        assert_eq!(audit["audit"]["scanned_documents"], 1);
        assert_eq!(audit["audit"]["active_references"], 0);
        assert_eq!(audit["audit"]["affected"].as_array().unwrap().len(), 1);
        assert_eq!(
            audit["audit"]["affected"][0]["evidence"][0]["state"],
            "retracted"
        );
        let doc_id = audit["audit"]["affected"][0]["doc_id"]
            .as_str()
            .unwrap()
            .to_string();
        let quarantined = ok_result(
            &mut engine,
            json!({
                "protocol_version": PROTOCOL_VERSION,
                "op": "quarantine_invalid_derived_memory"
            }),
        );
        assert_eq!(quarantined["kind"], "derived_memory_quarantined");
        assert_eq!(quarantined["report"]["quarantined"], json!([doc_id]));
        assert_eq!(quarantined["report"]["already_archived"], 0);
        let knowledge = ok_result(
            &mut engine,
            json!({
                "protocol_version": PROTOCOL_VERSION,
                "op": "get_knowledge",
                "params": {"doc_id": "derived-protocol"}
            }),
        );
        assert_eq!(knowledge["doc"]["status"], "archived");
        assert_eq!(
            knowledge["doc"]["changes"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["reason"],
            "derived_evidence_invalidated"
        );
    }
    let token_request = json!({"protocol_version": PROTOCOL_VERSION, "op": "audit_derived_memory"});
    {
        let mut scoped = ScopedEngineMemory::open(dir.path(), token).unwrap();
        let denied = scoped_call(&mut scoped, token_request);
        assert_eq!(denied["ok"], false);
        assert_eq!(denied["error"]["code"], "permission_denied");
        let denied_quarantine = scoped_call(
            &mut scoped,
            json!({
                "protocol_version": PROTOCOL_VERSION,
                "op": "quarantine_invalid_derived_memory"
            }),
        );
        assert_eq!(denied_quarantine["ok"], false);
        assert_eq!(denied_quarantine["error"]["code"], "permission_denied");
    }
}

#[test]
fn protocol_v10_persists_claim_intervals_and_recalls_at_a_logical_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();
    let first = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION,
            "op": "remember",
            "params": {
                "text": "protocol claim old", "category": "ops", "doc_id": "claim-old",
                "claim_key": "protocol.slot", "valid_from": 10, "valid_until": 30
            }
        }),
    );
    assert_eq!(first["result"]["doc"]["claim_key"], "protocol.slot");
    assert_eq!(first["result"]["doc"]["valid_from"], 10);
    assert_eq!(first["result"]["doc"]["valid_until"], 30);
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION,
            "op": "remember",
            "params": {
                "text": "protocol claim new", "category": "ops", "doc_id": "claim-new",
                "claim_key": "protocol.slot", "valid_from": 20, "supersedes": "claim-old"
            }
        }),
    );
    let past = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {"query": "protocol claim", "mode": "bm25", "top_k": 10, "as_of": 19}
        }),
    );
    let past_ids: Vec<&str> = past["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["doc_id"].as_str().unwrap())
        .collect();
    assert_eq!(past_ids, vec!["claim-old"]);
    let current = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall",
            "params": {"query": "protocol claim", "mode": "bm25", "top_k": 10, "as_of": 20}
        }),
    );
    let current_ids: Vec<&str> = current["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["doc_id"].as_str().unwrap())
        .collect();
    assert_eq!(current_ids, vec!["claim-new"]);
    let pack = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "recall_evidence",
            "params": {
                "query": "protocol claim", "token_budget": 2000, "as_of": 19,
                "include_passages": false, "include_episodes": false, "include_graph": false
            }
        }),
    );
    let items = pack["pack"]["items"].as_array().unwrap();
    assert!(!items.is_empty());
    assert!(items
        .iter()
        .all(|item| item["citation"]["document_id"] == "claim-old"));
}

#[test]
fn protocol_v10_runs_maintenance_reads_timeline_and_erases_with_report() {
    let dir = tempfile::tempdir().unwrap();
    let mut engine = EngineMemory::open(dir.path()).unwrap();
    for (id, text, valid_from, valid_until, supersedes) in [
        (
            "timeline-old",
            "protocol timeline value old",
            0,
            Some(20),
            None,
        ),
        (
            "timeline-new",
            "protocol timeline value new",
            10,
            None,
            Some("timeline-old"),
        ),
    ] {
        let mut params = json!({
            "text": text, "category": "ops", "doc_id": id, "claim_key": "protocol.timeline",
            "valid_from": valid_from,
        });
        if let Some(until) = valid_until {
            params["valid_until"] = json!(until);
        }
        if let Some(previous) = supersedes {
            params["supersedes"] = json!(previous);
        }
        ok_result(
            &mut engine,
            json!({"protocol_version": PROTOCOL_VERSION, "op": "remember", "params": params}),
        );
    }
    ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "remember",
            "params": {
                "text": "protocol maintenance expires", "category": "ops", "doc_id": "expires",
                "last_reinforced_at": 0, "ttl": 5
            }
        }),
    );
    let timeline = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "claim_timeline",
            "params": {"claim_key": "protocol.timeline"}
        }),
    );
    assert_eq!(timeline["namespace"], "default");
    let entries = timeline["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["doc_id"], "timeline-old");
    assert_eq!(entries[0]["superseded_by"], "timeline-new");
    assert_eq!(entries[1]["doc_id"], "timeline-new");
    assert_eq!(entries[1]["supersedes"], "timeline-old");
    assert!(entries[1]["superseded_by"].is_null());

    let maintenance = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "run_maintenance",
            "params": {
                "now": 100, "quarantine_invalid_derived": false,
                "lifecycle": {"stale_after": 10, "archive_at_or_below": 1, "archive_expired": true}
            }
        }),
    );
    let maintenance = &maintenance["report"];
    assert_eq!(maintenance["now"], 100);
    assert!(maintenance["consolidation"].is_null());
    assert_eq!(maintenance["lifecycle"]["archived"][0]["doc_id"], "expires");
    assert_eq!(maintenance["lifecycle"]["applied"], true);

    let erased = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "erase_knowledge",
            "params": {"doc_id": "timeline-old"}
        }),
    );
    let erased = &erased["report"];
    assert_eq!(erased["doc_id"], "timeline-old");
    assert_eq!(erased["doc_removed"], true);
    assert_eq!(
        erased["verified_clean"], true,
        "residual={}",
        erased["residual_files"]
    );
    assert!(erased["residual_files"].as_array().unwrap().is_empty());
    let after = ok_result(
        &mut engine,
        json!({
            "protocol_version": PROTOCOL_VERSION, "op": "claim_timeline",
            "params": {"claim_key": "protocol.timeline"}
        }),
    );
    let after_entries = after["entries"].as_array().unwrap();
    assert_eq!(after_entries.len(), 1);
    assert_eq!(after_entries[0]["doc_id"], "timeline-new");
    // 参数错误以协议错误返回，不导致进程崩溃。
    let denied = engine.execute_json(&json!({
        "protocol_version": PROTOCOL_VERSION, "op": "erase_knowledge", "params": {"doc_id": "  "}
    }).to_string());
    assert!(denied.contains("invalid_input"));
}

fn error_code_from(error: &EngineError) -> &'static str {
    error.code.as_str()
}
