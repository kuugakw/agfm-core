//! CLI 端到端：生命周期预览 / 应用、include-archived 检索、knowledge reinforce（含受限令牌）。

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
fn cli_lifecycle_preview_apply_reinforce_and_archived_search() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "易逝结论",
        "--category",
        "lore",
        "--doc-id",
        "ephemeral",
        "--importance",
        "2",
        "--last-reinforced-at",
        "0",
        "--ttl",
        "100",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let doc = stdout_json(&out);
    assert_eq!(doc["doc"]["importance"], 2);
    assert_eq!(doc["doc"]["status"], "active");
    assert_eq!(doc["doc"]["ttl"], 100);
    assert_eq!(doc["doc"]["last_reinforced_at"], 0);
    assert!(
        doc["doc"].get("pinned").is_none(),
        "默认 pinned=false 不落盘"
    );

    // 默认 recall 能命中 Active 文档。
    let out = agfm(&["-w", w, "--json", "recall", "易逝结论"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 1);

    // 预览（不加 --apply）：now=20, stale-after=10 → importance 2 衰减到 1 → 到期阈值；TTL 尚未到期。
    let out = agfm(&["-w", w, "--json", "lifecycle", "20", "--stale-after", "10"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let report = stdout_json(&out);
    assert_eq!(report["applied"], false);
    assert_eq!(report["archived"].as_array().unwrap().len(), 1);
    assert_eq!(report["archived"][0]["doc_id"], "ephemeral");
    assert_eq!(report["archived"][0]["reason"], "decayed");
    assert_eq!(report["archived"][0]["effective_importance"], 1);
    assert_eq!(report["archived"][0]["decay_steps"], 2);
    // 预览没有改盘：仍可检索、仍 Active。
    let out = agfm(&["-w", w, "--json", "recall", "易逝结论"]);
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 1);

    // 应用软归档。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "lifecycle",
        "20",
        "--stale-after",
        "10",
        "--apply",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let report = stdout_json(&out);
    assert_eq!(report["applied"], true);
    assert_eq!(report["archived"].as_array().unwrap().len(), 1);
    assert_eq!(report["active"], 0);
    assert_eq!(report["archived_total"], 1);

    // 默认 recall 跳过 Archived；--include-archived 可查。
    let out = agfm(&["-w", w, "--json", "recall", "易逝结论"]);
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 0);
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "recall",
        "易逝结论",
        "--include-archived",
    ]);
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["status"], "archived");
    assert_eq!(hits[0]["importance"], 2);

    // knowledge get 仍能看到归档全文；list 标出 archived。
    let out = agfm(&["-w", w, "--json", "knowledge", "get", "ephemeral"]);
    let doc = stdout_json(&out);
    assert_eq!(doc["status"], "archived");
    assert_eq!(doc["text"], "易逝结论");
    let out = agfm(&["-w", w, "knowledge", "list"]);
    assert!(stdout_text(&out).contains("status=archived"));

    // 强化：复活 + 重要度 +1 + 刷新锚点。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "knowledge",
        "reinforce",
        "ephemeral",
        "--now",
        "20",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let doc = stdout_json(&out);
    assert_eq!(doc["status"], "active");
    assert_eq!(doc["importance"], 3);
    assert_eq!(doc["reinforcement_count"], 1);
    assert_eq!(doc["last_reinforced_at"], 20);
    let out = agfm(&["-w", w, "--json", "recall", "易逝结论"]);
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 1);

    // 锚点已刷新到 20，ttl=100 → now=120 到期（archive_expired 默认开启）。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "lifecycle",
        "120",
        "--stale-after",
        "100000",
        "--apply",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let report = stdout_json(&out);
    assert_eq!(report["archived"].as_array().unwrap().len(), 1);
    assert_eq!(report["archived"][0]["reason"], "ttl_expired");

    // knowledge update 可手动 activate / 清 TTL。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "knowledge",
        "update",
        "ephemeral",
        "--activate",
        "--clear-ttl",
        "--importance",
        "4",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let doc = stdout_json(&out);
    assert_eq!(doc["status"], "active");
    assert_eq!(doc["ttl"], Value::Null);
    assert_eq!(doc["importance"], 4);

    // 非法策略 → 非零退出 + JSON 错误。
    let out = agfm(&["-w", w, "--json", "lifecycle", "120", "--stale-after", "0"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
}

#[test]
fn cli_reinforce_with_token_is_booked_in_the_documents_namespace_only() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    let out = agfm(&["-w", w, "--json", "namespace", "create", "alpha"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "alpha feedback fact",
        "--category",
        "lore",
        "--namespace",
        "alpha",
        "--doc-id",
        "alpha_doc",
        "--importance",
        "2",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "default feedback fact",
        "--category",
        "lore",
        "--doc-id",
        "default_doc",
        "--importance",
        "2",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));

    // 只授予 alpha 的 write。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "capability",
        "grant",
        "--label",
        "alpha-writer",
        "--right",
        "write",
        "--namespace",
        "alpha",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let granted = stdout_json(&out);
    let token = granted["token"].as_str().unwrap().to_string();

    // 用令牌强化 alpha 文档：成功。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "knowledge",
        "reinforce",
        "alpha_doc",
        "--now",
        "50",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let doc = stdout_json(&out);
    assert_eq!(doc["namespace"], "alpha");
    assert_eq!(doc["importance"], 3);
    assert_eq!(doc["reinforcement_count"], 1);

    // 用同一令牌给 default 文档记反馈：越权，拒绝。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "knowledge",
        "reinforce",
        "default_doc",
        "--now",
        "50",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let denied = stdout_json(&out);
    assert_eq!(denied["ok"], false);
    assert!(denied["error"].as_str().unwrap().contains("权限不足"));

    // default 文档丝毫未动。
    let out = agfm(&["-w", w, "--json", "knowledge", "get", "default_doc"]);
    let doc = stdout_json(&out);
    assert_eq!(doc["importance"], 2);
    assert!(doc.get("reinforcement_count").is_none(), "0 次强化不落盘");
    assert_eq!(doc["last_reinforced_at"], Value::Null);

    // lifecycle 是宿主命令，不接受能力令牌。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "lifecycle",
        "50",
        "--stale-after",
        "10",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
}
