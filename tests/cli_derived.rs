use std::process::{Command, Output};

use agfm_core::{EpisodeRequest, MemoryHub, RememberRequest};
use serde_json::Value;

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args(args)
        .output()
        .expect("run agfm")
}

#[test]
fn cli_derived_audits_read_only_then_explicitly_quarantines_json_and_idempotently() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        let episode = hub
            .record_episode(EpisodeRequest::new(10, "cli derived source"))
            .unwrap();
        hub.remember_from_episode(
            &episode.episode_id,
            RememberRequest::new("cli derived source", "ops").doc_id("cli-derived"),
        )
        .unwrap();
        hub.retract_episode(&episode.episode_id, "wrong source", 20)
            .unwrap();
    }
    let out = agfm(&["-w", &workspace, "--json", "derived", "audit"]);
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let audit: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(audit["scanned_documents"], 1);
    assert_eq!(audit["active_references"], 0);
    assert_eq!(audit["affected"][0]["doc_id"], "cli-derived");
    assert_eq!(audit["affected"][0]["evidence"][0]["state"], "retracted");
    assert_eq!(audit["affected"][0]["status"], "active");

    let out = agfm(&["-w", &workspace, "derived", "audit"]);
    assert!(out.status.success());
    let human = String::from_utf8_lossy(&out.stdout);
    assert!(human.contains("派生知识证据审计"), "{human}");
    assert!(human.contains("cli-derived"), "{human}");
    assert!(human.contains("state=retracted"), "{human}");

    let out = agfm(&["-w", &workspace, "--json", "derived", "quarantine"]);
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["quarantined"], serde_json::json!(["cli-derived"]));
    assert_eq!(report["already_archived"], 0);
    assert_eq!(report["audit"]["affected"][0]["status"], "active");

    let out = agfm(&["-w", &workspace, "--json", "derived", "quarantine"]);
    assert!(out.status.success());
    let again: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(again["quarantined"].as_array().unwrap().is_empty());
    assert_eq!(again["already_archived"], 1);
    assert_eq!(again["audit"]["affected"][0]["status"], "archived");

    let out = agfm(&["-w", &workspace, "--json", "derived", "audit"]);
    assert!(out.status.success());
    let final_audit: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(final_audit["affected"][0]["status"], "archived");
}

#[test]
fn cli_derived_management_rejects_capability_token() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    let token = {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.grant_capability(
            agfm_core::GrantRequest::new("cli-derived-denied")
                .right(agfm_core::AccessRight::Read)
                .namespace("default"),
        )
        .unwrap()
        .token
    };
    let out = Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args(["-w", &workspace, "--json", "derived", "audit"])
        .env("AGFM_TOKEN", token)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(error["ok"], false);
    assert!(error["error"].as_str().unwrap().contains("能力令牌"));
}
