//! CLI 端到端：主张时间线、策略文件驱动的维护、带残留退出语义的定向擦除。

use std::process::{Command, Output};

use serde_json::{json, Value};

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .env_remove("AGFM_TOKEN")
        .args(args)
        .output()
        .expect("run agfm")
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON: {err}\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[test]
fn cli_v0110_timeline_maintain_anderase_with_residual_exit() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "cli timeline value old",
        "--category",
        "ops",
        "--doc-id",
        "cli-old",
        "--claim-key",
        "cli.timeline",
        "--valid-from",
        "0",
        "--valid-until",
        "20",
    ]);
    assert!(out.status.success(), "{:?}", out);
    let old = stdout_json(&out);
    assert_eq!(old["doc"]["claim_key"], "cli.timeline");
    assert_eq!(old["doc"]["valid_until"], 20);
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "cli timeline value new",
        "--category",
        "ops",
        "--doc-id",
        "cli-new",
        "--claim-key",
        "cli.timeline",
        "--valid-from",
        "10",
        "--supersedes",
        "cli-old",
    ]);
    assert!(out.status.success(), "{:?}", out);

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "timeline",
        "cli.timeline",
        "--namespace",
        "default",
    ]);
    assert!(out.status.success(), "{:?}", out);
    let timeline = stdout_json(&out);
    let entries = timeline.as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0]["doc_id"], "cli-old");
    assert_eq!(entries[0]["superseded_by"], "cli-new");
    assert_eq!(entries[1]["supersedes"], "cli-old");
    assert!(entries[1]["superseded_by"].is_null());

    // 时间点 CLI 检索只返回当时链尾。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "recall",
        "cli timeline value",
        "--mode",
        "bm25",
        "--as-of",
        "15",
    ]);
    assert!(out.status.success(), "{:?}", out);
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["doc_id"], "cli-new");

    // 过期 TTL 知识进入生命周期软归档；策略通过 JSON 文件传全字段。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "cli expires later",
        "--category",
        "ops",
        "--doc-id",
        "cli-expires",
        "--last-reinforced-at",
        "0",
        "--ttl",
        "5",
    ]);
    assert!(out.status.success(), "{:?}", out);
    let policy_path = dir.path().join("maintenance-policy.json");
    std::fs::write(
        &policy_path,
        serde_json::to_vec(&json!({
            "now": 100,
            "consolidation": null,
            "lifecycle": {"stale_after": 10, "archive_at_or_below": 1, "archive_expired": true},
            "quarantine_invalid_derived": false
        }))
        .unwrap(),
    )
    .unwrap();
    let policy_arg = policy_path.to_string_lossy().into_owned();
    let out = agfm(&["-w", w, "--json", "maintain", "--policy", &policy_arg]);
    assert!(out.status.success(), "{:?}", out);
    let report = stdout_json(&out);
    assert_eq!(report["now"], 100);
    assert!(report["derived"].is_null());
    assert!(report["consolidation"].is_null());
    assert_eq!(report["lifecycle"]["applied"], true);
    assert!(report["lifecycle"]["archived"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["doc_id"] == "cli-expires"));

    let out = agfm(&["-w", w, "--json", "erase", "cli-old"]);
    assert!(out.status.success(), "{:?}", out);
    let erased = stdout_json(&out);
    assert_eq!(erased["doc_id"], "cli-old");
    assert_eq!(erased["doc_removed"], true);
    assert_eq!(erased["supersedes_references_cleared"], 1);
    assert_eq!(erased["verified_clean"], true);
    let out = agfm(&["-w", w, "--json", "timeline", "cli.timeline"]);
    assert!(out.status.success(), "{:?}", out);
    let after = stdout_json(&out);
    assert_eq!(after.as_array().unwrap().len(), 1);
    assert_eq!(after[0]["doc_id"], "cli-new");
    assert!(after[0]["supersedes"].is_null());

    // 未知导出含目标 ID：报告必须列出它，且退出码明确不是干净成功。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "cli external copy",
        "--category",
        "ops",
        "--doc-id",
        "cli-residual",
    ]);
    assert!(out.status.success(), "{:?}", out);
    std::fs::write(
        dir.path().join("unknown-export.json"),
        r#"{"copy":"cli-residual"}"#,
    )
    .unwrap();
    let out = agfm(&["-w", w, "--json", "erase", "cli-residual"]);
    assert_eq!(out.status.code(), Some(3));
    let residual = stdout_json(&out);
    assert_eq!(residual["verified_clean"], false);
    assert_eq!(residual["residual_files"], json!(["unknown-export.json"]));
}
