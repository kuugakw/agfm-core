use std::process::{Command, Output};

use serde_json::Value;

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args(args)
        .output()
        .expect("run agfm")
}

fn agfm_with_admission(args: &[&str], limit: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args(args)
        .env("AGFM_WORKSPACE_ADMISSION_BYTES", limit)
        .output()
        .expect("run agfm")
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON: {err}\nstdout={}\nstderr={}",
            stdout_text(output),
            stderr_text(output)
        )
    })
}

#[test]
fn cli_end_to_end_flow() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    // stage
    let out = agfm(&["-w", w, "stage", "action", "打开设置页", "--source", "game"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert!(stdout_text(&out).contains("已写入流水"));

    // log (没有 --json)
    let out = agfm(&["-w", w, "log"]);
    assert!(out.status.success());
    assert!(stdout_text(&out).contains("打开设置页"));

    // archive
    let out = agfm(&["-w", w, "archive"]);
    assert!(out.status.success());
    assert!(stdout_text(&out).contains("archived=1"));

    // remember
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "项目负责人叫老约翰",
        "--category",
        "project_facts",
        "--source",
        "dialogue",
        "--tag",
        "agent",
        "--doc-id",
        "owner",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let created = stdout_json(&out);
    assert_eq!(created["status"], "created");
    assert_eq!(created["doc"]["doc_id"], "owner");
    assert_eq!(created["doc"]["provenance"], "model");
    assert_eq!(created["doc"]["verified"], false);
    assert_eq!(created["doc"]["source"], "dialogue");
    assert_eq!(created["doc"]["tags"][0], "agent");

    // recall
    let out = agfm(&["-w", w, "--json", "recall", "项目负责人", "--top-k", "3"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let hits = stdout_json(&out);
    assert!(!hits.as_array().unwrap().is_empty());
    assert_eq!(hits[0]["doc_id"], "owner");
    assert!(hits[0]["score"].as_f64().unwrap() > 0.0);
    assert!(hits[0]["snippet"].as_str().unwrap().contains("项目负责人"));
    let out = agfm(&["-w", w, "--json", "recall", "项目负责人", "--tag", "agent"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let tagged_hits = stdout_json(&out);
    assert_eq!(tagged_hits[0]["doc_id"], "owner");
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "recall",
        "项目负责人",
        "--tag",
        "agent",
        "--tag",
        "missing",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert!(stdout_json(&out).as_array().unwrap().is_empty());

    // passage 模式返回窗口数组，顶层仍是普通 JSON 数组；默认 hybrid 必须被拒绝。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "recall",
        "项目负责人",
        "--passages",
        "--mode",
        "bm25",
        "--passage-chars",
        "6",
        "--passage-overlap",
        "1",
        "--top-k",
        "5",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let passages = stdout_json(&out);
    let passages = passages.as_array().unwrap();
    assert!(!passages.is_empty());
    assert_eq!(passages[0]["doc_id"], "owner");
    assert!(passages[0]["passage"]
        .as_str()
        .unwrap()
        .contains("项目负责人"));
    assert_eq!(passages[0]["category"], "project_facts");
    assert!(passages[0]["byte_end"].as_u64().unwrap() <= 27);
    let out = agfm(&["-w", w, "--json", "recall", "项目负责人", "--passages"]);
    assert!(!out.status.success(), "默认 hybrid 不能用于 passage 检索");
    let out = agfm_with_admission(
        &[
            "-w",
            w,
            "--json",
            "remember",
            "超出写入门槛",
            "--category",
            "lore",
        ],
        "1",
    );
    assert_eq!(out.status.code(), Some(1));
    let blocked = stdout_json(&out);
    assert_eq!(blocked["ok"], false);
    assert!(blocked["error"].as_str().unwrap().contains("写入门槛"));
    let out = agfm_with_admission(
        &["-w", w, "--json", "recall", "项目负责人", "--top-k", "3"],
        "1",
    );
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert_eq!(stdout_json(&out)[0]["doc_id"], "owner");

    // same doc_id with new text needs confirmation
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "项目负责人叫小约翰",
        "--category",
        "project_facts",
        "--doc-id",
        "owner",
    ]);
    assert_eq!(out.status.code(), Some(3));
    let blocked = stdout_json(&out);
    assert_eq!(blocked["status"], "needs_confirmation");
    assert_eq!(blocked["conflict_reason"], "existing_doc_id");
    assert_eq!(blocked["doc"]["text"], "项目负责人叫老约翰");

    // confirm overwrite
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "项目负责人叫小约翰",
        "--category",
        "project_facts",
        "--doc-id",
        "owner",
        "--confirm",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let updated = stdout_json(&out);
    assert_eq!(updated["status"], "updated");
    assert_eq!(updated["doc"]["text"], "项目负责人叫小约翰");
    assert_eq!(updated["doc"]["revision"], 2);

    // confirm knowledge
    let out = agfm(&["-w", w, "--json", "knowledge", "confirm", "owner"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let confirmed = stdout_json(&out);
    assert_eq!(confirmed["verified"], true);
    assert_eq!(confirmed["provenance"], "user");
    assert_eq!(confirmed["source"], "user-confirmed");
    assert_eq!(confirmed["revision"], 3);

    let out = agfm(&["-w", w, "--json", "knowledge", "list"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 1);

    // snapshot create / list / restore
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "snapshot",
        "create",
        "checkpoint",
        "--state",
        "{\"theme\":\"dark\"}",
        "--include-context",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let meta = stdout_json(&out);
    let snapshot_id = meta["snapshot_id"].as_str().unwrap().to_string();
    assert_eq!(meta["has_context"], true);

    let out = agfm(&["-w", w, "--json", "snapshot", "list"]);
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 1);

    let out = agfm(&["-w", w, "--json", "snapshot", "restore", &snapshot_id]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert_eq!(stdout_json(&out), serde_json::json!({"theme":"dark"}));

    // context add / clear
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "context",
        "add",
        "新的上下文",
        "--source",
        "user",
    ]);
    assert!(out.status.success());
    let added = stdout_json(&out);
    assert_eq!(added["added"], true);
    assert!(added["context"]["current_tokens"].as_u64().unwrap() > 0);
    let out = agfm(&["-w", w, "--json", "context", "clear"]);
    assert!(out.status.success());
    let cleared = stdout_json(&out);
    assert!(cleared["tokens_cleared"].as_u64().unwrap() > 0);
    assert_eq!(cleared["snapshot_created"], true);

    // stats
    let out = agfm(&["-w", w, "--json", "stats"]);
    assert!(out.status.success());
    let stats = stdout_json(&out);
    assert_eq!(stats["staging_records"], 1);
    assert_eq!(stats["archived_by_category"]["action_logs"], 1);
    assert_eq!(stats["knowledge_docs"], 1);
    assert_eq!(stats["snapshots"], 2);
    assert_eq!(stats["context"]["current_tokens"], 0);

    // doctor
    let out = agfm(&["-w", w, "doctor"]);
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        stdout_text(&out),
        stderr_text(&out)
    );
    assert!(stdout_text(&out).contains("健康"));

    // clear-all requires --yes
    let out = agfm(&["-w", w, "clear-all"]);
    assert_eq!(out.status.code(), Some(2));
    let out = agfm(&["-w", w, "--json", "stats"]);
    assert_eq!(stdout_json(&out)["knowledge_docs"], 1);

    let out = agfm(&["-w", w, "--json", "clear-all", "--yes"]);
    assert!(out.status.success());
    assert!(stdout_json(&out)["deleted_files"].as_u64().unwrap() > 0);
    let out = agfm(&["-w", w, "--json", "stats"]);
    let stats = stdout_json(&out);
    assert_eq!(stats["knowledge_docs"], 0);
    assert_eq!(stats["staging_records"], 0);
    assert_eq!(stats["snapshots"], 0);
}

#[test]
fn cli_decide_behavior_and_context() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "decide",
        "删除全部配置",
        "--risk",
        "high",
    ]);
    assert_eq!(out.status.code(), Some(3), "stderr={}", stderr_text(&out));
    let review = stdout_json(&out);
    assert_eq!(review["outcome"], "needs_more_info");
    assert_eq!(review["audit"]["gate"], "missing_sides");

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "decide",
        "删除全部配置",
        "--risk",
        "high",
        "--thesis",
        "释放空间",
        "--antithesis",
        "可能丢失进度",
        "--irreversible",
        "true",
    ]);
    assert_eq!(out.status.code(), Some(4));
    let review = stdout_json(&out);
    assert_eq!(review["outcome"], "rejected");
    assert_eq!(review["approved"], false);
    assert_eq!(review["audit"]["gate"], "irreversible");

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "decide",
        "删除全部配置",
        "--risk",
        "high",
        "--thesis",
        "释放空间",
        "--antithesis",
        "可能丢失进度",
        "--irreversible",
        "false",
        "--recoverable-via",
        "从快照回滚",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let review = stdout_json(&out);
    assert_eq!(review["outcome"], "approved");
    assert_eq!(review["approved"], true);
    assert_eq!(review["audit"]["gate"], "recoverable");
    assert!(review["reason"].as_str().unwrap().contains("从快照回滚"));

    // human-readable decide output
    let out = agfm(&["-w", w, "decide", "低风险调整", "--risk", "low"]);
    assert!(out.status.success());
    assert!(stdout_text(&out).contains("结论: approved"));

    // behavior
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "behavior",
        "register",
        "greet",
        "--pattern",
        "挥手 → 询问来意",
        "--description",
        "Agent 初见",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert_eq!(stdout_json(&out)["status"], "in_progress");

    let out = agfm(&["-w", w, "--json", "behavior", "complete", "greet"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let done = stdout_json(&out);
    assert_eq!(done["behavior_id"], "greet");
    assert_eq!(done["status"], "done");

    let out = agfm(&["-w", w, "--json", "behavior", "list", "--status", "done"]);
    let list = stdout_json(&out);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["pattern"], "挥手 → 询问来意");

    // context
    let out = agfm(&["-w", w, "context", "add", "你好", "--source", "user"]);
    assert!(out.status.success());
    assert!(stdout_text(&out).contains("已加入上下文"));
    let out = agfm(&["-w", w, "--json", "context", "info"]);
    let info = stdout_json(&out);
    assert!(info["current_tokens"].as_u64().unwrap() > 0);
    assert_eq!(info["entry_count"], 1);
    let out = agfm(&["-w", w, "context", "show"]);
    assert!(out.status.success());
    assert!(stdout_text(&out).contains("[user] 你好"));

    let out = agfm(&["-w", w, "--json", "context", "clear"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["snapshot_created"], true);
    let out = agfm(&["-w", w, "--json", "snapshot", "list"]);
    let snaps = stdout_json(&out);
    assert_eq!(snaps.as_array().unwrap().len(), 1);
    assert_eq!(snaps[0]["name"], "before_context_clear");
}

#[test]
fn cli_reports_errors_with_nonzero_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    // clap 参数错误
    let out = agfm(&["-w", w, "recall", "x", "--mode", "invalid"]);
    assert_eq!(out.status.code(), Some(2));

    // 业务错误
    let out = agfm(&["-w", w, "remember", "", "--category", "lore"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("错误"));

    let out = agfm(&["-w", w, "snapshot", "restore", "no_such_snapshot"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr_text(&out).contains("找不到快照"));

    let out = agfm(&["-w", w, "behavior", "complete", "nope"]);
    assert_eq!(out.status.code(), Some(1));

    let out = agfm(&["-w", w, "knowledge", "get", "nope"]);
    assert_eq!(out.status.code(), Some(1));

    // 未初始化 workspace 的 stats 也能工作（空统计）
    let out = agfm(&["-w", w, "--json", "stats"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["knowledge_docs"], 0);
}

#[test]
fn cli_doctor_is_read_only_and_machine_readable() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("new-workspace");
    let w = workspace.to_string_lossy().into_owned();

    let out = agfm(&["-w", &w, "--json", "doctor"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(!workspace.exists(), "doctor 不得创建 workspace");
    let report = stdout_json(&out);
    assert_eq!(report["healthy"], false);
    assert!(report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|issue| issue["layer"] == "workspace"));
    let out = agfm(&["-w", &w, "recover"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(!workspace.exists(), "recover 不得创建未初始化的 workspace");

    let out = agfm(&["-w", &w, "--json", "stats"]);
    assert!(out.status.success());
    // 无清单的事务目录是尚未移动 live 数据的残留：doctor 只报告；recover 打开后清掉并重新体检。
    let orphan = workspace.join(".agfm-batch-tx").join("orphan");
    std::fs::create_dir_all(&orphan).unwrap();
    let out = agfm(&["-w", &w, "--json", "doctor"]);
    assert_eq!(out.status.code(), Some(2), "stderr={}", stderr_text(&out));
    let report = stdout_json(&out);
    assert!(report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|issue| issue["layer"] == "transactions"));
    let out = agfm(&[
        "-w",
        &w,
        "--json",
        "doctor",
        "--stale-transactions-after",
        "0",
    ]);
    assert_eq!(out.status.code(), Some(2));
    let report = stdout_json(&out);
    assert!(report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|issue| issue["layer"] == "transactions" && issue["stale"] == true));
    let out = agfm(&["-w", &w, "--json", "recover"]);
    assert_eq!(out.status.code(), Some(0), "stderr={}", stderr_text(&out));
    let report = stdout_json(&out);
    assert_eq!(report["report"]["healthy"], true, "report={report}");
    let recovered = report["recovered_transactions"].as_array().unwrap();
    assert_eq!(recovered.len(), 1, "report={report}");
    assert_eq!(recovered[0]["layer"], "transactions");
    assert!(recovered[0]["path"].as_str().unwrap().contains("orphan"));
    assert!(!orphan.exists());
    let orphan = workspace.join(".agfm-batch-tx").join("orphan-human");
    std::fs::create_dir_all(&orphan).unwrap();
    let out = agfm(&["-w", &w, "recover"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let human = stdout_text(&out);
    assert!(human.contains("中断事务残留"), "stdout={human}");
    assert!(human.contains("orphan-human"), "stdout={human}");
    assert!(human.contains("健康"), "stdout={human}");
    assert!(!orphan.exists());

    std::fs::write(workspace.join("context_state.json"), b"{not-json").unwrap();
    let out = agfm(&["-w", &w, "--json", "doctor"]);
    assert_eq!(out.status.code(), Some(2), "stderr={}", stderr_text(&out));
    let report = stdout_json(&out);
    assert_eq!(report["healthy"], false);
    assert!(report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|issue| issue["layer"] == "context"));
    // doctor 不修复、不代替 MemoryHub 的打开校验。
    assert_eq!(
        std::fs::read(workspace.join("context_state.json")).unwrap(),
        b"{not-json"
    );
}

#[test]
fn cli_json_errors_and_negative_outcomes_are_machine_readable() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();

    let out = agfm(&["-w", &w, "--json", "clear-all"]);
    assert_eq!(out.status.code(), Some(2));
    let refused = stdout_json(&out);
    assert_eq!(refused["refused"], true);
    assert_eq!(refused["error"], "confirmation_required");

    let out = agfm(&["-w", &w, "--json", "snapshot", "restore", "missing"]);
    assert_eq!(out.status.code(), Some(1));
    let error = stdout_json(&out);
    assert_eq!(error["ok"], false);
    assert!(error["error"].as_str().unwrap().contains("找不到快照"));

    let out = agfm(&[
        "-w",
        &w,
        "--json",
        "remember",
        "事实一",
        "--category",
        "facts",
        "--doc-id",
        "fact",
    ]);
    assert!(out.status.success());
    let out = agfm(&[
        "-w",
        &w,
        "--json",
        "remember",
        "事实二",
        "--category",
        "facts",
        "--doc-id",
        "fact",
    ]);
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(stdout_json(&out)["status"], "needs_confirmation");
}

#[test]
fn cli_knowledge_update_sets_and_clears_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let out = agfm(&[
        "-w",
        &w,
        "--json",
        "remember",
        "A permanent world fact",
        "--category",
        "old",
        "--doc-id",
        "fact-1",
        "--confidence",
        "0.4",
        "--tag",
        "oldtag",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert_eq!(stdout_json(&out)["doc"]["revision"], 1);

    let out = agfm(&[
        "-w",
        &w,
        "--json",
        "knowledge",
        "update",
        "fact-1",
        "--category",
        "new",
        "--source",
        "manual",
        "--provenance",
        "user",
        "--verified",
        "true",
        "--confidence",
        "0.9",
        "--tag",
        "alpha",
        "--tag",
        "beta",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let doc = stdout_json(&out);
    assert_eq!(doc["doc_id"], "fact-1");
    assert_eq!(doc["text"], "A permanent world fact");
    assert_eq!(doc["category"], "new");
    assert_eq!(doc["source"], "manual");
    assert_eq!(doc["provenance"], "user");
    assert_eq!(doc["verified"], true);
    assert_eq!(doc["confidence"], 0.9);
    assert_eq!(doc["tags"], serde_json::json!(["alpha", "beta"]));
    assert_eq!(doc["revision"], 2);

    let out = agfm(&[
        "-w",
        &w,
        "--json",
        "knowledge",
        "update",
        "fact-1",
        "--clear-confidence",
        "--clear-tags",
        "--verified",
        "false",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let doc = stdout_json(&out);
    assert!(doc.get("confidence").is_none());
    assert!(doc.get("tags").is_none());
    assert_eq!(doc["verified"], false);
    assert_eq!(doc["revision"], 3);

    // 互斥参数由 clap 拒绝，且不应写入任何半成品。
    let out = agfm(&[
        "-w",
        &w,
        "knowledge",
        "update",
        "fact-1",
        "--confidence",
        "0.2",
        "--clear-confidence",
    ]);
    assert_eq!(out.status.code(), Some(2));
    let out = agfm(&["-w", &w, "--json", "knowledge", "get", "fact-1"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["revision"], 3);
}

#[test]
fn cli_passage_search_supports_filters_offsets_json_and_archived() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();
    let full = "项目负责人叫老约翰";

    // 帮助也在独立的解析栈上生成；新增命令后不能再触发 debug 构建的栈溢出。
    let out = agfm(&["--help"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert!(stdout_text(&out).contains("passage"));
    let out = agfm(&["passage", "--help"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let help = stdout_text(&out);
    assert!(help.contains("--passage-chars"));
    assert!(help.contains("--include-archived"));

    let out = agfm(&[
        "-w",
        w,
        "remember",
        full,
        "--category",
        "project_facts",
        "--tag",
        "release",
        "--doc-id",
        "owner",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));

    // 独立 passage 命令默认只走 BM25，并沿用分类 / 标签过滤与窗口参数。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "passage",
        "项目负责人",
        "--top-k",
        "1",
        "--category",
        "project_facts",
        "--tag",
        "release",
        "--passage-chars",
        "6",
        "--passage-overlap",
        "1",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let hits = stdout_json(&out);
    let hits = hits.as_array().expect("passage --json 应为顶层数组");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["doc_id"], "owner");
    assert_eq!(hits[0]["category"], "project_facts");
    let start = hits[0]["byte_start"].as_u64().unwrap() as usize;
    let end = hits[0]["byte_end"].as_u64().unwrap() as usize;
    let passage = hits[0]["passage"].as_str().unwrap();
    assert_eq!(passage, &full[start..end]);
    assert!(hits[0]["score"].as_f64().unwrap() > 0.0);
    assert!(hits[0]["bm25_score"].as_f64().unwrap() > 0.0);
    assert!(passage.contains("项目负责人"));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "passage",
        "项目负责人",
        "--namespace",
        "default",
        "--top-k",
        "1",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let namespaced = stdout_json(&out);
    assert_eq!(namespaced.as_array().unwrap().len(), 1);
    assert_eq!(namespaced[0]["namespace"], "default");

    // 过滤条件不满足时是成功的空数组，不是错误或放宽条件。
    for filter in ["--tag", "--category"] {
        let value = if filter == "--tag" { "missing" } else { "lore" };
        let out = agfm(&["-w", w, "--json", "passage", "项目负责人", filter, value]);
        assert!(out.status.success(), "stderr={}", stderr_text(&out));
        assert!(stdout_json(&out).as_array().unwrap().is_empty());
    }

    // 人类可读输出同样给出文档、分类、命名空间与可回查的字节区间。
    let out = agfm(&[
        "-w",
        w,
        "passage",
        "项目负责人",
        "--category",
        "project_facts",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let text = stdout_text(&out);
    assert!(text.contains("owner"), "{text}");
    assert!(text.contains("project_facts"), "{text}");
    assert!(text.contains("bytes 0..27"), "{text}");
    assert!(text.contains(full), "{text}");

    // 参数由核心校验：0 窗口、重叠不小于窗口都不写入且返回普通错误。
    for args in [
        vec!["--passage-chars", "0"],
        vec!["--passage-chars", "6", "--passage-overlap", "6"],
    ] {
        let mut command = vec!["-w", w, "--json", "passage", "项目负责人"];
        command.extend(args);
        let out = agfm(&command);
        assert_eq!(out.status.code(), Some(1));
        let error = stdout_json(&out);
        assert_eq!(error["ok"], false);
    }

    // 已软归档内容默认不命中，显式 --include-archived 才返回。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "knowledge",
        "update",
        "owner",
        "--archive",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let out = agfm(&["-w", w, "--json", "passage", "项目负责人"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert!(stdout_json(&out).as_array().unwrap().is_empty());
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "passage",
        "项目负责人",
        "--include-archived",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert_eq!(stdout_json(&out)[0]["doc_id"], "owner");

    // 显式预构建：首次写入，第二次复用；索引包含已软归档文档；输出报告可被 JSON 解析。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "knowledge",
        "build-passage-index",
        "--passage-chars",
        "6",
        "--passage-overlap",
        "1",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let report = stdout_json(&out);
    assert_eq!(report["passage_chars"], 6);
    assert_eq!(report["overlap_chars"], 1);
    assert_eq!(report["documents"], 1);
    assert_eq!(report["built"], 1);
    assert_eq!(report["reused"], 0);
    let cache_dir = dir.path().join("knowledge").join(".agfm-passage-index");
    assert_eq!(
        std::fs::read_dir(&cache_dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_file())
            .count(),
        2
    );
    assert!(cache_dir.join("manifest.json").is_file());
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "knowledge",
        "build-passage-index",
        "--passage-chars",
        "6",
        "--passage-overlap",
        "1",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert_eq!(stdout_json(&out)["built"], 0);
    assert_eq!(stdout_json(&out)["reused"], 1);
    let out = agfm(&[
        "-w",
        w,
        "knowledge",
        "build-passage-index",
        "--passage-chars",
        "6",
        "--passage-overlap",
        "1",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert!(stdout_text(&out).contains("documents=1"));
}
