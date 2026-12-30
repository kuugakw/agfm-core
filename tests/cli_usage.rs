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

#[test]
fn cli_cleanup_archives_then_reports_idempotent_second_run() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_str().unwrap();
    let staged = agfm(&[
        "-w",
        workspace,
        "--json",
        "stage",
        "action",
        "CLI cleanup archives this action",
        "--source",
        "cleanup-smoke",
    ]);
    assert!(
        staged.status.success(),
        "stage failed: {}",
        stderr_text(&staged)
    );

    let first = agfm(&["-w", workspace, "--json", "cleanup"]);
    assert!(
        first.status.success(),
        "cleanup failed: {}",
        stderr_text(&first)
    );
    let first_report: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_report["archival"]["archived"], 1, "{first_report}");
    assert_eq!(first_report["archival"]["skipped"], 0, "{first_report}");
    assert_eq!(first_report["archival"]["failed"], 0, "{first_report}");
    assert_eq!(
        first_report["archival_categories"],
        serde_json::json!(["action_logs"])
    );
    assert_eq!(first_report["expired_staging_removed"], 0);
    assert_eq!(first_report["snapshots"], 0);
    assert_eq!(first_report["context_info"]["entry_count"], 1);

    // A second CLI invocation sees the archive marker, skips the same dedup id, and stays healthy.
    let second = agfm(&["-w", workspace, "--json", "cleanup"]);
    assert!(
        second.status.success(),
        "second cleanup failed: {}",
        stderr_text(&second)
    );
    let second_report: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert_eq!(second_report["archival"]["archived"], 0, "{second_report}");
    assert_eq!(second_report["archival"]["skipped"], 1, "{second_report}");
    assert_eq!(second_report["archival"]["failed"], 0, "{second_report}");

    let doctor = agfm(&["-w", workspace, "--json", "doctor"]);
    assert!(
        doctor.status.success(),
        "doctor failed: {}",
        stderr_text(&doctor)
    );
    let health: Value = serde_json::from_slice(&doctor.stdout).unwrap();
    assert_eq!(health["healthy"], true, "{health}");
    assert!(health["issues"].as_array().unwrap().is_empty());
}

#[test]
fn cli_doctor_includes_workspace_usage_when_scan_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_str().unwrap();
    let remembered = agfm(&[
        "-w",
        workspace,
        "remember",
        "体检占用观测知识",
        "--category",
        "lore",
        "--doc-id",
        "doctor_usage_k",
    ]);
    assert!(
        remembered.status.success(),
        "remember failed: {}",
        stderr_text(&remembered)
    );

    let json_out = agfm(&["-w", workspace, "--json", "doctor"]);
    assert!(
        json_out.status.success(),
        "doctor --json failed: {}",
        stderr_text(&json_out)
    );
    let report: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(report["healthy"], true);
    let usage = &report["workspace_usage"];
    let areas = usage["by_area"].as_object().unwrap();
    assert_eq!(areas.len(), 13);
    assert!(areas["knowledge"].as_u64().unwrap() > 0);
    let total = usage["total_bytes"].as_u64().unwrap();
    assert!(total > 0);
    assert_eq!(
        total,
        areas
            .values()
            .map(|bytes| bytes.as_u64().unwrap())
            .sum::<u64>()
    );

    let human = agfm(&["-w", workspace, "doctor"]);
    assert!(
        human.status.success(),
        "doctor failed: {}",
        stderr_text(&human)
    );
    let text = stdout_text(&human);
    assert!(text.contains("健康：已检查"), "{text}");
    assert!(
        text.contains(&format!("workspace 实际占用: {total} 字节")),
        "{text}"
    );

    // 活跃写者持有独占锁时报告 busy；此时没有扫描，占用快照必须为 null。
    let _hub = agfm_core::MemoryHub::open(dir.path()).unwrap();
    let busy = agfm(&["-w", workspace, "--json", "doctor"]);
    assert_eq!(busy.status.code(), Some(2));
    let busy_report: Value = serde_json::from_slice(&busy.stdout).unwrap();
    assert_eq!(busy_report["busy"], true);
    assert!(busy_report["workspace_usage"].is_null());
}
