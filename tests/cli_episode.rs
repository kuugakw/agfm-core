//! CLI 端到端：Episode 记录 / 检索 / 撤回 / 更正 / 显式巩固 / 受限令牌。

use std::process::{Command, Output};

use serde_json::Value;

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .env_remove("AGFM_TOKEN")
        .args(args)
        .output()
        .expect("run agfm")
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON: {err}\nstdout={}\nstderr={}",
            stdout_text(output),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[test]
fn cli_episode_record_search_retract_correct_and_consolidate() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    // record：完整字段
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "record",
        "发布时间是周二",
        "--occurred-at",
        "10",
        "--episode-id",
        "e1",
        "--kind",
        "decision",
        "--importance",
        "4",
        "--participant",
        "alice",
        "--role",
        "alice:actor",
        "--tag",
        "release",
        "--tag",
        "network",
        "--location",
        "roomA",
        "--source",
        "chat:1",
        "--details",
        r#"{"turn":1}"#,
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let episode = stdout_json(&out);
    assert_eq!(episode["episode_id"], "e1");
    assert_eq!(episode["namespace"], "default");
    assert_eq!(episode["occurred_at"], 10);
    assert_eq!(episode["summary"], "发布时间是周二");
    assert_eq!(episode["kind"], "decision");
    assert_eq!(episode["importance"], 4);
    assert_eq!(episode["status"], "active");
    assert_eq!(episode["revision"], 1);
    assert_eq!(episode["participants"], serde_json::json!(["alice"]));
    assert_eq!(episode["participant_roles"][0]["role"], "actor");
    assert_eq!(episode["location"], "roomA");
    assert_eq!(episode["tags"], serde_json::json!(["release", "network"]));
    assert_eq!(episode["source"], "chat:1");
    assert_eq!(episode["details"], serde_json::json!({"turn": 1}));

    // 再记两条：一条将被撤回，一条只有低重要度（会被策略跳过）。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "record",
        "已经过时的观察",
        "--occurred-at",
        "8",
        "--episode-id",
        "e2",
        "--kind",
        "observation",
        "--importance",
        "1",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "record",
        "后续跟进事项",
        "--occurred-at",
        "12",
        "--episode-id",
        "e3",
        "--kind",
        "action",
        "--importance",
        "2",
        "--caused-by",
        "e1",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["caused_by"], serde_json::json!(["e1"]));

    // 搜索：非空查询命中；空查询按发生时间倒序浏览。
    let out = agfm(&["-w", w, "--json", "episode", "search", "发布"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["episode"]["episode_id"], "e1");
    assert!(hits[0]["score"].as_f64().unwrap() > 0.0);
    let out = agfm(&[
        "-w", w, "--json", "episode", "search", "发布", "--tag", "release", "--tag", "network",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let tagged_hits = stdout_json(&out);
    assert_eq!(tagged_hits.as_array().unwrap().len(), 1);
    assert_eq!(tagged_hits[0]["episode"]["episode_id"], "e1");
    let out = agfm(&[
        "-w", w, "--json", "episode", "search", "发布", "--tag", "release", "--tag", "missing",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert!(stdout_json(&out).as_array().unwrap().is_empty());
    let out = agfm(&["-w", w, "--json", "episode", "search", "", "--top-k", "10"]);
    let hits = stdout_json(&out);
    let ids: Vec<&str> = hits
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["episode"]["episode_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["e3", "e1", "e2"]);
    // 过滤条件：kind / participant / role / min-importance / 时间闭区间。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "search",
        "",
        "--participant",
        "alice",
        "--role",
        "alice:actor",
    ]);
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["episode"]["episode_id"], "e1");
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "search",
        "",
        "--kind",
        "action",
        "--min-importance",
        "2",
        "--from",
        "11",
        "--to",
        "12",
    ]);
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["episode"]["episode_id"], "e3");

    // list 人类输出包含事件。
    let out = agfm(&["-w", w, "episode", "list"]);
    assert!(out.status.success());
    assert!(stdout_text(&out).contains("e1"));
    assert!(stdout_text(&out).contains("status=active"));
    let out = agfm(&["-w", w, "--json", "episode", "get", "e1"]);
    assert_eq!(stdout_json(&out)["summary"], "发布时间是周二");

    // retract e2：原文保留、默认检索隐藏、include-withdrawn 可见。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "retract",
        "e2",
        "--reason",
        "记录错误",
        "--at",
        "20",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let correction = stdout_json(&out);
    assert_eq!(correction["episode_id"], "e2");
    assert_eq!(correction["reason"], "记录错误");
    assert_eq!(correction["at"], 20);
    assert!(correction.get("superseded_by").is_none());
    let out = agfm(&["-w", w, "--json", "episode", "search", "观察"]);
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 0);
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "search",
        "观察",
        "--include-withdrawn",
    ]);
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["episode"]["status"], "retracted");
    let out = agfm(&["-w", w, "--json", "episode", "get", "e2"]);
    let doc = stdout_json(&out);
    assert_eq!(doc["status"], "retracted");
    assert_eq!(doc["summary"], "已经过时的观察");
    assert_eq!(doc["status_reason"], "记录错误");
    assert_eq!(doc["status_changed_at"], 20);
    assert_eq!(doc["revision"], 2);

    // correct e1 → e1b；旧事件保留、指向新事件；默认搜索只看新事件。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "correct",
        "e1",
        "--new-id",
        "e1b",
        "--reason",
        "日期写错",
        "--at",
        "30",
        "发布时间是周三",
        "--occurred-at",
        "11",
        "--kind",
        "decision",
        "--importance",
        "4",
        "--participant",
        "alice",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let correction = stdout_json(&out);
    assert_eq!(correction["episode_id"], "e1");
    assert_eq!(correction["superseded_by"], "e1b");
    assert_eq!(correction["reason"], "日期写错");
    assert_eq!(correction["at"], 30);

    let out = agfm(&["-w", w, "--json", "episode", "get", "e1"]);
    let old = stdout_json(&out);
    assert_eq!(old["status"], "superseded");
    assert_eq!(old["superseded_by"], "e1b");
    assert_eq!(old["status_reason"], "日期写错");
    assert_eq!(old["summary"], "发布时间是周二");
    assert_eq!(old["revision"], 2);
    let out = agfm(&["-w", w, "--json", "episode", "get", "e1b"]);
    let new = stdout_json(&out);
    assert_eq!(new["status"], "active");
    assert_eq!(new["supersedes"], "e1");
    assert_eq!(new["occurred_at"], 11);
    assert_eq!(new["summary"], "发布时间是周三");

    let out = agfm(&["-w", w, "--json", "episode", "search", "发布"]);
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["episode"]["episode_id"], "e1b");
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "search",
        "发布",
        "--include-withdrawn",
    ]);
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 2);

    // 显式巩固：撤回 / 更正的历史事件与非重要事件被跳过；active 重要事件新建一条知识。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "consolidate",
        "--category",
        "knowledge_facts",
        "--min-importance",
        "4",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let report = stdout_json(&out);
    assert_eq!(report["scanned_episodes"], 4);
    assert_eq!(report["skipped_withdrawn"], 2);
    assert_eq!(report["skipped_by_policy"], 1);
    assert_eq!(report["created"], 1);
    assert_eq!(report["items"].as_array().unwrap().len(), 1);
    assert_eq!(report["items"][0]["episode_id"], "e1b");
    assert_eq!(report["items"][0]["outcome"], "created");
    let doc_id = report["items"][0]["doc_id"].as_str().unwrap().to_string();

    // 知识带上 episode 证据、未确认、正文就是摘要；命名空间沿用事件。
    let out = agfm(&["-w", w, "--json", "knowledge", "get", &doc_id]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let doc = stdout_json(&out);
    assert_eq!(doc["text"], "发布时间是周三");
    assert_eq!(doc["category"], "knowledge_facts");
    assert_eq!(doc["source"], "episode:e1b");
    assert_eq!(doc["verified"], false);
    assert_eq!(doc["namespace"], "default");
    assert!(doc["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| { e["kind"] == "episode" && e["reference"] == "e1b" && e["at"].is_string() }));
    let out = agfm(&["-w", w, "--json", "recall", "发布时间"]);
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["doc_id"], doc_id.as_str());

    // 再次巩固：已关联就是幂等账本，不新建。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "consolidate",
        "--category",
        "knowledge_facts",
        "--min-importance",
        "4",
    ]);
    let report = stdout_json(&out);
    assert_eq!(report["already_linked"], 1);
    assert_eq!(report["created"], 0);
    assert_eq!(report["items"].as_array().unwrap().len(), 0);
    let out = agfm(&["-w", w, "--json", "knowledge", "list"]);
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 1);

    // remove + 错误路径。
    let out = agfm(&["-w", w, "--json", "episode", "remove", "e2"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["deleted"], true);
    let out = agfm(&["-w", w, "--json", "episode", "get", "e2"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "record",
        "x",
        "--occurred-at",
        "1",
        "--role",
        "badformat",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
    let out = agfm(&[
        "-w", w, "--json", "episode", "search", "", "--from", "20", "--to", "10",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
}

#[test]
fn cli_episode_token_access_is_namespace_scoped_and_consolidate_is_host_only() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    let out = agfm(&["-w", w, "--json", "namespace", "create", "alpha"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "record",
        "alpha feedback signal",
        "--occurred-at",
        "10",
        "--episode-id",
        "alpha-ep",
        "--namespace",
        "alpha",
        "--importance",
        "4",
        "--kind",
        "decision",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "episode",
        "record",
        "default feedback signal",
        "--occurred-at",
        "11",
        "--episode-id",
        "default-ep",
        "--importance",
        "4",
        "--kind",
        "decision",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "capability",
        "grant",
        "--label",
        "episode-reader",
        "--right",
        "read",
        "--namespace",
        "alpha",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let token = stdout_json(&out)["token"].as_str().unwrap().to_string();

    // 受限检索只给 alpha 的命中，default 侧只给 hidden 数量。
    let out = agfm(&[
        "-w", w, "--json", "--token", &token, "episode", "search", "feedback",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let outcome = stdout_json(&out);
    assert_eq!(outcome["hits"].as_array().unwrap().len(), 1);
    assert_eq!(outcome["hits"][0]["episode"]["episode_id"], "alpha-ep");
    assert_eq!(outcome["hidden"], 1);

    let out = agfm(&["-w", w, "--json", "--token", &token, "episode", "list"]);
    let list = stdout_json(&out);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["episode_id"], "alpha-ep");

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "episode",
        "get",
        "default-ep",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_json(&out)["error"]
        .as_str()
        .unwrap()
        .contains("权限不足"));

    // 只读令牌不能写；显式指定未授权命名空间过滤也拒绝。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "episode",
        "record",
        "denied write",
        "--occurred-at",
        "12",
        "--namespace",
        "alpha",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_json(&out)["error"]
        .as_str()
        .unwrap()
        .contains("权限不足"));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "episode",
        "search",
        "feedback",
        "--namespace",
        "default",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_json(&out)["error"]
        .as_str()
        .unwrap()
        .contains("权限不足"));

    // lifecycle / consolidate 这类宿主批处理命令不接受能力令牌。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "episode",
        "consolidate",
        "--category",
        "facts",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_json(&out)["error"]
        .as_str()
        .unwrap()
        .contains("宿主命令"));

    // 写令牌可以在 alpha 记事件与更正；仍不能碰 default。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "capability",
        "grant",
        "--label",
        "episode-writer",
        "--right",
        "write",
        "--namespace",
        "alpha",
    ]);
    let writer = stdout_json(&out)["token"].as_str().unwrap().to_string();
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &writer,
        "episode",
        "record",
        "writer adds an alpha event",
        "--occurred-at",
        "13",
        "--episode-id",
        "writer-ep",
        "--namespace",
        "alpha",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["namespace"], "alpha");
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &writer,
        "episode",
        "get",
        "default-ep",
    ]);
    assert_eq!(out.status.code(), Some(1));

    // default 事件没有被越权操作动过。
    let out = agfm(&["-w", w, "--json", "episode", "get", "default-ep"]);
    let doc = stdout_json(&out);
    assert_eq!(doc["status"], "active");
    assert_eq!(doc["revision"], 1);
}
