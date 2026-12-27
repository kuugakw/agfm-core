use std::process::{Command, Output};

use serde_json::Value;

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args(args)
        .output()
        .expect("run agfm")
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn cli_usage_reports_json_and_human_output_across_areas() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_str().unwrap();
    let remembered = agfm(&[
        "-w",
        workspace,
        "remember",
        "CLI 占用观测知识",
        "--category",
        "lore",
        "--doc-id",
        "cli_usage_k",
    ]);
    assert!(
        remembered.status.success(),
        "remember failed: {}",
        stderr_text(&remembered)
    );

    let json_out = agfm(&["-w", workspace, "--json", "usage"]);
    assert!(
        json_out.status.success(),
        "usage --json failed: {}",
        stderr_text(&json_out)
    );
    let value: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    let areas = value["by_area"].as_object().unwrap();
    assert_eq!(areas.len(), 13);
    assert!(areas["knowledge"].as_u64().unwrap() > 0);
    assert_eq!(areas["other"], 0);
    let total = value["total_bytes"].as_u64().unwrap();
    assert!(total > 0);
    assert_eq!(
        total,
        areas
            .values()
            .map(|bytes| bytes.as_u64().unwrap())
            .sum::<u64>()
    );

    let human = agfm(&["-w", workspace, "usage"]);
    assert!(
        human.status.success(),
        "usage failed: {}",
        stderr_text(&human)
    );
    let text = stdout_text(&human);
    assert!(text.contains("workspace 实际占用:"), "{text}");
    assert!(text.contains("knowledge:"), "{text}");
    assert!(text.contains("checkpoints:"), "{text}");
    assert!(text.contains("transactions:"), "{text}");
    assert_eq!(text.lines().count(), 14, "header + 13 fixed areas: {text}");
}

#[test]
fn cli_usage_is_host_only_and_rejects_tokens() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_str().unwrap();
    let out = agfm(&["-w", workspace, "--token", "not-a-real-token", "usage"]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr_text(&out);
    assert!(err.contains("能力令牌只适用于"), "{err}");
    // 拒绝发生在打开 workspace 之前，不创建目录或锁。
    assert!(!dir.path().join("meta.json").exists());
}
