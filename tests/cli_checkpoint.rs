use std::process::{Command, Output};

use serde_json::Value;

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args(args)
        .output()
        .expect("run agfm")
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON: {err}\nstdout={}\nstderr={}",
            String::from_utf8_lossy(&output.stdout),
            stderr_text(output)
        )
    })
}

#[test]
fn cli_checkpoints_restore_full_state_and_fork_branches() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "alpha fact at checkpoint",
        "--category",
        "lore",
        "--doc-id",
        "before",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "checkpoint",
        "create",
        "base",
        "--message",
        "完整记忆基线",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let created = stdout_json(&out);
    assert_eq!(created["name"], "base");
    assert_eq!(created["branch"], "main");
    assert_eq!(created["sequence"], 1);
    assert!(created["file_count"].as_u64().unwrap() >= 1);
    let base_id = created["checkpoint_id"].clone();

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "beta fact after checkpoint",
        "--category",
        "lore",
        "--doc-id",
        "after",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));

    let out = agfm(&["-w", w, "--json", "checkpoint", "list"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let checkpoints = stdout_json(&out);
    assert_eq!(checkpoints.as_array().unwrap().len(), 1);
    assert_eq!(checkpoints[0]["name"], "base");

    let out = agfm(&["-w", w, "--json", "stats"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let stats = stdout_json(&out);
    assert_eq!(stats["memory_checkpoints"], 1);
    assert_eq!(stats["memory_branches"], 1);
    assert_eq!(stats["memory_branch"], "main");

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "checkpoint",
        "restore",
        "base",
        "--branch",
        "what-if",
        "--no-save",
    ]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let report = stdout_json(&out);
    assert_eq!(report["previous_branch"], "main");
    assert_eq!(report["branch"], "what-if");
    assert!(report["safety_checkpoint"].is_null());
    assert_eq!(report["checkpoint_id"], base_id);

    let out = agfm(&["-w", w, "--json", "recall", "alpha"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let hits = stdout_json(&out);
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["doc_id"], "before");
    let out = agfm(&["-w", w, "--json", "recall", "beta"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    assert!(stdout_json(&out).as_array().unwrap().is_empty());

    let out = agfm(&["-w", w, "--json", "checkpoint", "branches"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let branches = stdout_json(&out);
    assert_eq!(branches["active_branch"], "what-if");
    let records = branches["branches"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    assert!(records
        .iter()
        .any(|branch| branch["name"] == "main" && branch["active"] == false));
    assert!(records.iter().any(|branch| {
        branch["name"] == "what-if"
            && branch["active"] == true
            && branch["forked_from_checkpoint_id"] == base_id
    }));
}

#[test]
fn cli_checkpoint_is_host_only_and_protects_branch_heads() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    let out = agfm(&["-w", w, "--json", "checkpoint", "create", "base"]);
    assert!(out.status.success(), "stderr={}", stderr_text(&out));
    let checkpoint = stdout_json(&out);
    let checkpoint_id = checkpoint["checkpoint_id"].as_str().unwrap();

    let out = agfm(&[
        "-w",
        w,
        "--token",
        "not-a-real-token",
        "--json",
        "checkpoint",
        "list",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("能力令牌只适用于"));

    let out = agfm(&["-w", w, "--json", "checkpoint", "delete", checkpoint_id]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("仍是某个分支的头"));

    let out = agfm(&["-w", w, "--json", "checkpoint", "delete", "missing"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("找不到记忆检查点"));
}
