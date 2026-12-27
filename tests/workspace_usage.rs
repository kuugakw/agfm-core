use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use agfm_core::{
    ConceptRequest, EpisodeRequest, MemoryHub, RememberRequest, StageOptions, WorkspaceUsage,
};

const AREAS: [&str; 13] = [
    "knowledge",
    "episodes",
    "graph",
    "staging",
    "archival",
    "snapshots",
    "checkpoints",
    "workflow",
    "access",
    "context",
    "metadata",
    "transactions",
    "other",
];

fn walk(dir: &Path, total: &mut u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file_type = entry.file_type().unwrap();
        if file_type.is_dir() {
            walk(&entry.path(), total);
        } else if file_type.is_file() {
            *total += entry.metadata().unwrap().len();
        }
    }
}

fn tree_bytes(root: &Path) -> u64 {
    let mut total = 0;
    walk(root, &mut total);
    total
}

fn dir_bytes(root: &Path) -> u64 {
    tree_bytes(root)
}

fn file_bytes(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

fn assert_stable_usage(usage: &WorkspaceUsage, workspace: &Path) {
    assert_eq!(usage.by_area.len(), AREAS.len());
    for area in AREAS {
        assert!(usage.by_area.contains_key(area), "missing area {area}");
    }
    assert_eq!(
        usage.total_bytes,
        usage.by_area.values().copied().sum::<u64>(),
        "total must equal the sum of areas"
    );
    assert_eq!(
        usage.total_bytes,
        tree_bytes(workspace),
        "reported total must match a fresh recursive scan"
    );
}

#[test]
fn workspace_usage_matches_actual_files_across_areas() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    let initial = hub.workspace_usage().unwrap();
    assert_stable_usage(&initial, dir.path());
    assert!(initial.total_bytes > 0);
    assert_eq!(initial.by_area["knowledge"], 0);

    hub.remember(RememberRequest::new("占用观测知识", "lore").doc_id("usage_k"))
        .unwrap();
    hub.record_episode(EpisodeRequest::new(1, "占用观测事件").episode_id("usage_e"))
        .unwrap();
    hub.upsert_concept(ConceptRequest::new("usage_concept", "Usage Concept"))
        .unwrap();
    hub.stage_action("占用观测流水", StageOptions::default())
        .unwrap();
    hub.process_archival(None).unwrap();
    hub.add_to_context("占用观测上下文", "usage_test").unwrap();
    hub.create_namespace("usage_ns").unwrap();
    hub.create_memory_checkpoint("usage_snapshot", None)
        .unwrap();

    let usage = hub.workspace_usage().unwrap();
    assert_stable_usage(&usage, dir.path());
    for (area, sub) in [
        ("knowledge", "knowledge"),
        ("episodes", "episodes"),
        ("graph", "graph"),
        ("staging", "staging"),
        ("archival", "archival"),
        ("snapshots", "snapshots"),
        ("checkpoints", "checkpoints"),
        ("workflow", "workflow"),
        ("access", "access"),
    ] {
        assert_eq!(
            usage.by_area[area],
            dir_bytes(&dir.path().join(sub)),
            "area {area} should match its directory"
        );
    }
    assert_eq!(
        usage.by_area["context"],
        file_bytes(&dir.path().join("context_state.json"))
    );
    assert_eq!(
        usage.by_area["metadata"],
        file_bytes(&dir.path().join("meta.json")) + file_bytes(&dir.path().join(".agfm.lock"))
    );
    assert_eq!(usage.by_area["transactions"], 0);
    assert_eq!(usage.by_area["other"], 0);
    assert!(usage.by_area["knowledge"] > 0);
    assert!(usage.by_area["episodes"] > 0);
    assert!(usage.by_area["graph"] > 0);
    assert!(usage.by_area["checkpoints"] > 0);
    assert!(usage.by_area["context"] > 0);
    assert!(usage.total_bytes > initial.total_bytes);
}

#[test]
fn workspace_usage_classifies_transactions_and_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let hub = MemoryHub::open(dir.path()).unwrap();
    let before = hub.workspace_usage().unwrap();
    assert_eq!(before.by_area["transactions"], 0);
    assert_eq!(before.by_area["other"], 0);

    let transactions: BTreeMap<&str, usize> = [
        (".agfm-batch-tx", 3usize),
        (".agfm-restore-tx", 4usize),
        (".agfm-clear-tx", 5usize),
    ]
    .into_iter()
    .collect();
    for (root, bytes) in &transactions {
        let leaf = dir.path().join(root).join("leftover");
        fs::create_dir_all(&leaf).unwrap();
        fs::write(leaf.join("data.bin"), vec![b't'; *bytes]).unwrap();
    }
    fs::create_dir_all(dir.path().join("notes")).unwrap();
    fs::write(dir.path().join("notes").join("extra.bin"), vec![b'o'; 7]).unwrap();

    let after = hub.workspace_usage().unwrap();
    assert_stable_usage(&after, dir.path());
    assert_eq!(after.by_area["transactions"], 12);
    assert_eq!(after.by_area["other"], 7);
    assert_eq!(after.total_bytes, before.total_bytes + 19);
}
