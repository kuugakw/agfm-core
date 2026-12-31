use std::process::{Command, Output};

use agfm_core::{
    AccessRight, ConceptRequest, EvidenceOptions, GrantRequest, MemoryHub, RelationRequest,
    RememberRequest,
};
use serde_json::Value;

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args(args)
        .output()
        .expect("run agfm")
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn cli_evidence_prompt_renders_readable_graph_and_keeps_json_machine_ids() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.upsert_concept(ConceptRequest::new("archive-vault", "CEDAR VAULT"))
            .unwrap();
        hub.upsert_concept(ConceptRequest::new("rescue-team", "Rescue Team"))
            .unwrap();
        hub.relate(
            RelationRequest::new("archive-vault", "rescue-team", "depends_on")
                .weight(0.9)
                .note("archive vault depends on backup route"),
        )
        .unwrap();
        hub.remember(
            RememberRequest::new("green hatch evacuation steps", "ops")
                .doc_id("hatch-steps")
                .verified(true)
                .concept("archive-vault"),
        )
        .unwrap();
    }
    let common = [
        "--token-budget",
        "4000",
        "--no-passages",
        "--no-episodes",
        "--mode",
        "bm25",
    ];
    let mut prompt_args = vec!["-w", &workspace, "evidence", "Rescue Team", "--prompt"];
    prompt_args.extend(common);
    let prompted = agfm(&prompt_args);
    assert!(
        prompted.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&prompted.stderr)
    );
    let rendered = text(&prompted);
    assert!(rendered.contains("[evidence 1 | kind=graph_knowledge | trust=1.00"));
    assert!(rendered.contains(
        "\"CEDAR VAULT\" -[\"depends_on\" weight=0.900, note=\"archive vault depends on backup route\"]-> \"Rescue Team\""
    ));
    assert!(rendered.contains("green hatch evacuation steps"));
    assert!(!rendered.contains("archive-vault"));
    assert!(!rendered.contains("rescue-team"));

    let mut json_args = vec!["-w", &workspace, "--json", "evidence", "Rescue Team"];
    json_args.extend(common);
    let json_out = agfm(&json_args);
    assert!(json_out.status.success());
    let json: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(json["items"][0]["kind"], "graph_knowledge");
    assert_eq!(json["items"][0]["graph_path"][0], "rescue-team");
    assert_eq!(json["items"][0]["matched_concepts"][0], "archive-vault");
    assert!(!json.to_string().contains("CEDAR VAULT"));

    let mut conflicting = vec![
        "-w",
        &workspace,
        "--json",
        "evidence",
        "Rescue Team",
        "--prompt",
    ];
    conflicting.extend(common);
    let refused = agfm(&conflicting);
    assert!(!refused.status.success());
    let refusal = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(refusal.contains("--prompt"));
}

#[test]
fn cli_evidence_query_variants_union_and_keep_the_original_query() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.remember(RememberRequest::new("originalterm alpha fact", "ops").doc_id("original-doc"))
            .unwrap();
        hub.remember(RememberRequest::new("expandedterm beta fact", "ops").doc_id("expanded-doc"))
            .unwrap();
    }
    let out = agfm(&[
        "-w",
        &workspace,
        "--json",
        "evidence",
        "originalterm",
        "--token-budget",
        "4000",
        "--top-k",
        "5",
        "--no-passages",
        "--no-episodes",
        "--no-graph",
        "--query-variant",
        "expandedterm",
        "--query-variant",
        "alpha",
    ]);
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let pack: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(pack["query"], "originalterm");
    let mut ids: Vec<_> = pack["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["citation"]["document_id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, vec!["expanded-doc", "original-doc"]);
    // original-doc appeared in the primary and "alpha" variant packs,
    // expanded-doc once. Fusion reports the 3 pack occurrences, not 2 raw hits.
    assert_eq!(pack["candidates_considered"], 3);
    assert_eq!(pack["omitted_duplicates"], 1);
    assert_eq!(pack["omitted_by_budget"], 0);
    assert_eq!(pack["omitted_by_limit"], 0);
}

#[test]
fn cli_evidence_emits_json_and_human_readable_pack_with_scores_reasons_and_budget() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.remember(
            RememberRequest::new("zenith deployment checklist", "ops")
                .doc_id("zenith-doc")
                .importance(5)
                .verified(true)
                .last_reinforced_at(900),
        )
        .unwrap();
        hub.record_episode(
            agfm_core::EpisodeRequest::new(950, "zenith incident review")
                .episode_id("zenith-episode"),
        )
        .unwrap();
        let preview = hub
            .recall_evidence(
                "zenith",
                &EvidenceOptions::new(2_000)
                    .include_passages(false)
                    .include_graph(false)
                    .now(1_000)
                    .recency_half_life(100),
            )
            .unwrap();
        assert_eq!(preview.items.len(), 2);
    }

    let out = agfm(&[
        "-w",
        &workspace,
        "--json",
        "evidence",
        "zenith",
        "--token-budget",
        "2000",
        "--no-passages",
        "--no-graph",
        "--now",
        "1000",
        "--recency-half-life",
        "100",
    ]);
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["query"], "zenith");
    assert_eq!(value["token_budget"], 2000);
    assert_eq!(value["items"].as_array().unwrap().len(), 2);
    assert_eq!(value["items"][0]["kind"], "knowledge");
    assert_eq!(value["items"][0]["citation"]["document_id"], "zenith-doc");
    assert_eq!(value["items"][0]["reasons"][0], "direct_knowledge_match");
    assert!(value["items"][0]["score"]["total"].is_number());
    assert_eq!(value["items"][1]["kind"], "episode");
    let used = value["used_tokens"].as_u64().unwrap();
    assert!(used > 0 && used <= 2000);
    assert_eq!(value["remaining_tokens"], 2000 - used);

    let out = agfm(&[
        "-w",
        &workspace,
        "evidence",
        "zenith",
        "--token-budget",
        "2000",
        "--no-passages",
        "--no-graph",
        "--now",
        "1000",
        "--recency-half-life",
        "100",
    ]);
    assert!(out.status.success());
    let plain = text(&out);
    assert!(plain.contains("证据包："), "{plain}");
    assert!(plain.contains("[knowledge]"), "{plain}");
    assert!(plain.contains("direct_knowledge_match"), "{plain}");
    assert!(plain.contains("raw="), "{plain}");
    assert!(plain.contains("tokens="), "{plain}");
    assert!(plain.contains("[episode]"), "{plain}");
}

#[test]
fn cli_evidence_accepts_scoped_token_and_rejects_bad_budget() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    let token = {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.create_namespace("alpha").unwrap();
        hub.create_namespace("beta").unwrap();
        hub.remember(
            RememberRequest::new("pulsar alpha note", "ops")
                .namespace("alpha")
                .doc_id("alpha-note"),
        )
        .unwrap();
        hub.remember(
            RememberRequest::new("pulsar BETA_CLI_SECRET note", "ops")
                .namespace("beta")
                .doc_id("beta-note"),
        )
        .unwrap();
        hub.grant_capability(
            GrantRequest::new("cli-evidence-reader")
                .right(AccessRight::Read)
                .namespace("alpha"),
        )
        .unwrap()
        .token
    };
    let out = Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args([
            "-w",
            &workspace,
            "--json",
            "evidence",
            "pulsar",
            "--token-budget",
            "1000",
            "--no-passages",
            "--no-episodes",
            "--no-graph",
        ])
        .env("AGFM_TOKEN", &token)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["items"].as_array().unwrap().len(), 1);
    assert_eq!(value["items"][0]["citation"]["namespace"], "alpha");
    assert!(!value.to_string().contains("BETA_CLI_SECRET"));

    let out = agfm(&[
        "-w",
        &workspace,
        "--json",
        "evidence",
        "pulsar",
        "--token-budget",
        "0",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert!(value["error"].as_str().unwrap().contains("token_budget"));
}

#[test]
fn cli_evidence_min_trust_filters_unverified_knowledge_and_neutral_episodes() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.remember(
            RememberRequest::new("nebula production port is 8443", "ops-verified")
                .doc_id("nebula-trusted")
                .verified(true),
        )
        .unwrap();
        hub.remember(
            RememberRequest::new("nebula production port is 9999 per model", "ops-note")
                .doc_id("nebula-unverified"),
        )
        .unwrap();
        hub.record_episode(agfm_core::EpisodeRequest::new(
            10,
            "nebula production incident",
        ))
        .unwrap();
    }

    let out = agfm(&[
        "-w",
        &workspace,
        "--json",
        "evidence",
        "nebula production port",
        "--token-budget",
        "2000",
        "--no-passages",
        "--no-graph",
        "--min-trust",
        "1.0",
    ]);
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    let items = value["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{value}");
    assert_eq!(items[0]["citation"]["document_id"], "nebula-trusted");
    assert_eq!(items[0]["score"]["trust"], 1.0);
    assert!(!value.to_string().contains("nebula-unverified"));
    assert!(!value.to_string().contains("nebula production incident"));

    let invalid = agfm(&[
        "-w",
        &workspace,
        "evidence",
        "nebula",
        "--token-budget",
        "100",
        "--min-trust",
        "1.1",
    ]);
    assert!(!invalid.status.success());
}
