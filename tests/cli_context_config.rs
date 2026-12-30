use std::process::{Command, Output};

use serde_json::Value;

fn agfm(workspace: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .arg("-w")
        .arg(workspace)
        .args(args)
        .output()
        .expect("run agfm")
}

fn json(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON output")
}

#[test]
fn cli_bound_window_evicts_from_context_but_keeps_full_staging_and_clear_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    let bounded = [
        "--context-max-tokens",
        "80",
        "--context-eviction-ratio",
        "0.5",
        "--json",
    ];

    // Give the first turn enough distinct text to be observable and then overflow the bounded window.
    let needle = "needle-ambergris-7391：最早告诉你的仓库暗号，请保留在完整流水里。";
    let mut args = bounded.to_vec();
    args.extend(["stage", "state", needle, "--source", "dialogue-user"]);
    assert_eq!(json(&agfm(&workspace, &args))["content"], needle);

    let mut last = String::new();
    for index in 0..8 {
        last = format!("第{index}轮填充对话，用最近消息推动有界窗口向前滚动。");
        let mut args = bounded.to_vec();
        args.extend(["stage", "state", &last, "--source", "dialogue-user"]);
        json(&agfm(&workspace, &args));
        let info = json(&agfm(
            &workspace,
            &[&bounded[..], &["context", "info"]].concat(),
        ));
        let tokens = info["current_tokens"].as_u64().unwrap();
        let maximum = info["max_tokens"].as_u64().unwrap();
        assert!(tokens <= maximum && maximum == 80, "{info}");
    }

    let bounded_info = json(&agfm(
        &workspace,
        &[&bounded[..], &["context", "info"]].concat(),
    ));
    let bounded_text = json(&agfm(
        &workspace,
        &[&bounded[..], &["context", "show"]].concat(),
    ));
    assert!(!bounded_text["text"].as_str().unwrap().contains("ambergris"));
    assert!(bounded_text["text"].as_str().unwrap().contains(&last));
    assert!(bounded_info["entry_count"].as_u64().unwrap() < 10);

    // The full first turn is still in staging even though it is no longer in the active window.
    let records = json(&agfm(&workspace, &["--json", "log", "--limit", "100"]));
    assert_eq!(records.as_array().unwrap().len(), 9);
    assert!(records
        .as_array()
        .unwrap()
        .iter()
        .any(|record| record["content"] == needle));

    // Archival and default clear snapshots preserve separate recovery copies.
    json(&agfm(&workspace, &["--json", "archive"]));
    assert!(dir
        .path()
        .join("archival")
        .read_dir()
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry
            .file_type()
            .map(|kind| kind.is_file())
            .unwrap_or(false))
        .any(|entry| {
            std::fs::read_to_string(entry.path())
                .map(|text| text.contains("ambergris"))
                .unwrap_or(false)
        }));

    let cleared = json(&agfm(&workspace, &["--json", "context", "clear"]));
    assert_eq!(cleared["snapshot_created"], true);
    assert!(cleared["tokens_cleared"].as_u64().unwrap() > 0);
    let empty = json(&agfm(
        &workspace,
        &[&bounded[..], &["context", "info"]].concat(),
    ));
    assert_eq!(empty["current_tokens"], 0);
    assert_eq!(empty["entry_count"], 0);

    let snapshots = json(&agfm(&workspace, &["--json", "snapshot", "list"]));
    let snapshot = snapshots
        .as_array()
        .unwrap()
        .iter()
        .find(|snapshot| snapshot["name"] == "before_context_clear")
        .expect("clear snapshot");
    assert_eq!(snapshot["has_context"], true);
    let snapshot_id = snapshot["snapshot_id"].as_str().unwrap();
    json(&agfm(
        &workspace,
        &["--json", "snapshot", "restore", snapshot_id],
    ));
    let restored = json(&agfm(
        &workspace,
        &[&bounded[..], &["context", "show"]].concat(),
    ));
    assert!(restored["text"].as_str().unwrap().contains(&last));
}

#[test]
fn cli_context_config_rejects_zero_limit_and_invalid_ratio() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    let bad_limit = agfm(
        &workspace,
        &["--context-max-tokens", "0", "context", "info"],
    );
    assert!(!bad_limit.status.success());
    let bad_ratio = agfm(
        &workspace,
        &["--context-eviction-ratio", "0", "context", "info"],
    );
    assert!(!bad_ratio.status.success());
    let too_large = agfm(
        &workspace,
        &["--context-eviction-ratio", "1.1", "context", "info"],
    );
    assert!(!too_large.status.success());
}

#[test]
fn cli_no_sync_jsonl_writes_is_an_explicit_opt_out_and_still_persists_staging() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    let staged = agfm(
        &workspace,
        &[
            "--no-sync-jsonl-writes",
            "--json",
            "stage",
            "state",
            "opt out keeps normal flush persistence",
            "--source",
            "smoke",
        ],
    );
    assert_eq!(
        json(&staged)["content"],
        "opt out keeps normal flush persistence"
    );
    let records = json(&agfm(
        &workspace,
        &["--no-sync-jsonl-writes", "--json", "log", "--limit", "10"],
    ));
    assert_eq!(records.as_array().unwrap().len(), 1);
    assert_eq!(
        records[0]["content"],
        "opt out keeps normal flush persistence"
    );
}

#[test]
fn cli_no_sync_environment_variable_is_honored_without_changing_the_log_format() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    let staged = Command::new(env!("CARGO_BIN_EXE_agfm"))
        .env("AGFM_NO_SYNC_JSONL_WRITES", "true")
        .args([
            "-w",
            &workspace,
            "--json",
            "stage",
            "state",
            "environment opt out is recorded normally",
        ])
        .output()
        .unwrap();
    assert!(
        staged.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&staged.stderr)
    );
    assert_eq!(
        json(&staged)["content"],
        "environment opt out is recorded normally"
    );
    let records = json(&agfm(&workspace, &["--json", "log", "--limit", "10"]));
    assert_eq!(records.as_array().unwrap().len(), 1);
    assert_eq!(
        records[0]["content"],
        "environment opt out is recorded normally"
    );
}
