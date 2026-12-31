use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;

use agfm_core::{
    AccessRight, GrantRequest, HistoryLayer, HistoryScanIncomplete, MemoryError, MemoryHub,
    RawHistorySearchOptions, StageOptions, DEFAULT_HISTORY_MAX_RECORDS, DEFAULT_HISTORY_SCAN_BYTES,
};

fn files_under(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    for layer in ["staging", "archival"] {
        let directory = root.join(layer);
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_some_and(|extension| extension == "jsonl")
            {
                files.insert(
                    path.strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    files
}

fn append_line(path: &Path, line: &[u8]) {
    let mut file = OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(line).unwrap();
    file.write_all(b"\n").unwrap();
}

fn jsonl_files(directory: &Path) -> Vec<std::path::PathBuf> {
    let mut files: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .collect();
    files.sort();
    files
}

#[test]
fn raw_history_search_is_read_only_cited_deduped_and_survives_corrupt_lines() {
    let dir = tempfile::tempdir().unwrap();
    let first_record;
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        first_record = hub
            .stage_action(
                "orchid archived shared fact",
                StageOptions::default().source("host-test"),
            )
            .unwrap();
        hub.stage_action(
            "orchid archived second fact",
            StageOptions::default().source("host-test"),
        )
        .unwrap();
        assert_eq!(hub.process_archival(None).unwrap().archived, 2);
        hub.stage_action(
            "orchid staging-only fresh fact",
            StageOptions::default().source("host-test"),
        )
        .unwrap();
    }

    let staging_path = &jsonl_files(&dir.path().join("staging"))[0];
    let archival_path = &jsonl_files(&dir.path().join("archival"))[0];
    append_line(staging_path, b"{this is not valid json");
    append_line(
        archival_path,
        b"{\"type\":\"FUTURE_RECORD\",\"content\":\"orchid future\"}",
    );
    append_line(archival_path, b"[1,2,3]");

    // Valid records with an empty dedup_id must not collapse into one result.
    let wire = serde_json::to_value(&first_record).unwrap();
    for (index, content) in ["orchid blankid one", "orchid blankid two"]
        .into_iter()
        .enumerate()
    {
        let mut record = wire.clone();
        record["dedup_id"] = serde_json::Value::String(String::new());
        record["entry_index"] = serde_json::Value::from((100 + index) as u64);
        record["content"] = serde_json::Value::String(content.into());
        append_line(
            staging_path,
            serde_json::to_string(&record).unwrap().as_bytes(),
        );
    }

    let hub = MemoryHub::open(dir.path()).unwrap();
    let before = files_under(dir.path());
    let report = hub.search_raw_history("  orchid  ", 20).unwrap();
    assert_eq!(report.query, "orchid");
    assert_eq!(report.limit, 20);
    assert_eq!(report.scanned_records, 7); // 3 staging + 2 archived + 2 empty-ID records
    assert_eq!(report.searched_records, 5);
    assert_eq!(report.duplicates_skipped, 2);
    assert_eq!(report.match_count, 5);
    assert_eq!(report.items.len(), 5);
    assert_eq!(
        report
            .corrupt
            .iter()
            .map(|line| (line.layer, line.file.as_str(), line.line))
            .collect::<Vec<_>>()
            .len(),
        3
    );
    assert!(report.corrupt.iter().all(|line| !line.error.is_empty()));

    let archived = report
        .items
        .iter()
        .find(|hit| hit.content == "orchid archived shared fact")
        .unwrap();
    assert_eq!(archived.layer, HistoryLayer::Archival);
    assert_eq!(archived.category.as_deref(), Some("action_logs"));
    assert_eq!(archived.citation.dedup_id, first_record.dedup_id,);
    assert_eq!(
        archived.citation.original_source_file,
        first_record.source_file
    );
    assert_eq!(
        archived.citation.original_entry_index,
        first_record.entry_index
    );
    assert_eq!(archived.matched_terms, vec!["orchid"]);
    assert!(archived.score.is_finite() && archived.score > 0.0);
    assert!(!archived.timestamp.is_empty());
    assert!(archived.archived_at.is_some());

    // The citation points at the exact on-disk archival copy, not merely the
    // original staging location that may later be expired.
    assert!(archived.citation.file.starts_with("archival/"));
    let archived_bytes = fs::read(dir.path().join(&archived.citation.file)).unwrap();
    let cited_line = archived_bytes
        .split(|byte| *byte == b'\n')
        .nth(archived.citation.line - 1)
        .unwrap();
    let cited: serde_json::Value = serde_json::from_slice(cited_line).unwrap();
    assert_eq!(cited["dedup_id"], first_record.dedup_id);
    assert_eq!(cited["content"], "orchid archived shared fact");

    let fresh = report
        .items
        .iter()
        .find(|hit| hit.content == "orchid staging-only fresh fact")
        .unwrap();
    assert_eq!(fresh.layer, HistoryLayer::Staging);
    assert!(fresh.citation.file.starts_with("staging/"));
    assert!(fresh.archived_at.is_none());
    assert_eq!(
        report
            .items
            .iter()
            .filter(|hit| hit.content.starts_with("orchid blankid "))
            .count(),
        2
    );

    let limited = hub.search_raw_history("orchid", 1).unwrap();
    assert_eq!(limited.match_count, 5);
    assert_eq!(limited.items.len(), 1);
    assert_eq!(limited.items[0], report.items[0]);
    let missing = hub.search_raw_history("wombat-no-such-term", 5).unwrap();
    assert_eq!(missing.match_count, 0);
    assert!(missing.items.is_empty());
    assert_eq!(missing.corrupt.len(), 3);
    assert_eq!(hub.search_raw_history("orchid", 20).unwrap(), report);

    // Neither search nor reopen left log bytes modified.
    assert_eq!(before, files_under(dir.path()));
    assert!(matches!(
        hub.search_raw_history("   ", 5),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.search_raw_history("orchid", 0),
        Err(MemoryError::InvalidInput(_))
    ));
}

#[test]
fn cli_history_search_is_host_only_and_emits_citations_and_corruption() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_string_lossy().into_owned();
    let token;
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        hub.stage_action(
            "saffron historical handoff note",
            StageOptions::default().source("dialogue"),
        )
        .unwrap();
        hub.process_archival(None).unwrap();
        token = hub
            .grant_capability(
                GrantRequest::new("reader")
                    .right(AccessRight::Read)
                    .namespace("default"),
            )
            .unwrap()
            .token;
    }
    let archival_path = &jsonl_files(&dir.path().join("archival"))[0];
    append_line(archival_path, b"not-json-for-history");

    let out = Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args([
            "-w",
            &workspace,
            "--json",
            "history-search",
            "saffron",
            "--limit",
            "3",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["query"], "saffron");
    assert_eq!(report["match_count"], 1);
    assert_eq!(report["items"][0]["layer"], "archival");
    assert_eq!(report["items"][0]["citation"]["line"], 2);
    assert_eq!(
        report["items"][0]["citation"]["file"],
        "archival/action_logs.jsonl"
    );
    assert_eq!(report["corrupt"].as_array().unwrap().len(), 1);
    assert_eq!(report["corrupt"][0]["file"], "archival/action_logs.jsonl");
    assert_eq!(report["corrupt"][0]["line"], 3);

    // A CLI search must not open/write the workspace or repair a partial tail.
    let staging_path = &jsonl_files(&dir.path().join("staging"))[0];
    {
        let mut file = OpenOptions::new().append(true).open(staging_path).unwrap();
        file.write_all(b"{\"partial-tail\":true").unwrap();
    }
    let before = files_under(dir.path());
    let after_partial = Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args([
            "-w",
            &workspace,
            "--json",
            "history-search",
            "saffron",
            "--limit",
            "3",
        ])
        .output()
        .unwrap();
    assert!(after_partial.status.success());
    let report_after: serde_json::Value = serde_json::from_slice(&after_partial.stdout).unwrap();
    assert_eq!(report_after["match_count"], 1);
    assert_eq!(report_after["corrupt"].as_array().unwrap().len(), 2);
    assert!(report_after["corrupt"]
        .as_array()
        .unwrap()
        .iter()
        .any(|line| line["file"].as_str().unwrap().starts_with("staging/")));
    assert_eq!(before, files_under(dir.path()));

    let denied = Command::new(env!("CARGO_BIN_EXE_agfm"))
        .args([
            "-w",
            &workspace,
            "--token",
            &token,
            "history-search",
            "saffron",
        ])
        .output()
        .unwrap();
    assert!(!denied.status.success());
    let refusal = format!(
        "{}{}",
        String::from_utf8_lossy(&denied.stdout),
        String::from_utf8_lossy(&denied.stderr)
    );
    assert!(refusal.contains("宿主私有"));
    assert!(!refusal.contains("saffron"));
}

#[test]
fn raw_history_scan_budgets_stop_reading_and_never_report_the_cut_line_as_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut hub = MemoryHub::open(dir.path()).unwrap();
        for part in ["first", "second", "third"] {
            hub.stage_action(
                &format!("lantern budget {part} payload"),
                StageOptions::default().source("budget-test"),
            )
            .unwrap();
        }
        let staging_path = &jsonl_files(&dir.path().join("staging"))[0];
        let bytes = fs::read(staging_path).unwrap();
        let lines: Vec<_> = bytes.split_inclusive(|byte| *byte == b'\n').collect();
        assert_eq!(lines.len(), 3);
        let first_line_len = lines[0].len();
        assert!(lines[1].len() > 10);

        let defaults = RawHistorySearchOptions::new(7);
        assert_eq!(defaults.limit, 7);
        assert_eq!(defaults.max_scan_bytes, DEFAULT_HISTORY_SCAN_BYTES);
        assert_eq!(defaults.max_records, DEFAULT_HISTORY_MAX_RECORDS);

        // The byte budget ends inside the second JSON line. Only the complete
        // first line participates; the discarded partial line is not corrupt.
        let byte_budget = first_line_len + 10;
        let byte_limited = hub
            .search_raw_history_with_options(
                "lantern",
                &RawHistorySearchOptions::new(10).with_max_scan_bytes(byte_budget),
            )
            .unwrap();
        assert_eq!(byte_limited.bytes_read, byte_budget);
        assert_eq!(byte_limited.max_scan_bytes, byte_budget);
        assert_eq!(byte_limited.scanned_records, 1);
        assert_eq!(byte_limited.examined_lines, 1);
        assert_eq!(byte_limited.searched_records, 1);
        assert_eq!(byte_limited.match_count, 1);
        assert_eq!(byte_limited.items.len(), 1);
        assert_eq!(
            byte_limited.items[0].content,
            "lantern budget first payload"
        );
        assert!(!byte_limited.scan_complete);
        assert_eq!(
            byte_limited.incomplete_reason,
            Some(HistoryScanIncomplete::ByteBudget)
        );
        assert!(byte_limited.corrupt.is_empty());

        // A record budget stops on the next valid record. The unprocessed third
        // record must not inflate match_count, and there is no fake parse error.
        let record_limited = hub
            .search_raw_history_with_options(
                "lantern",
                &RawHistorySearchOptions::new(10).with_max_records(2),
            )
            .unwrap();
        assert_eq!(record_limited.bytes_read, bytes.len());
        assert_eq!(record_limited.scanned_records, 2);
        assert_eq!(record_limited.examined_lines, 2);
        assert_eq!(record_limited.searched_records, 2);
        assert_eq!(record_limited.match_count, 2);
        assert_eq!(record_limited.items.len(), 2);
        assert!(!record_limited.scan_complete);
        assert_eq!(
            record_limited.incomplete_reason,
            Some(HistoryScanIncomplete::RecordBudget)
        );
        assert!(record_limited.corrupt.is_empty());

        // Exact budgets that reach physical EOF are complete, not off-by-one.
        let exact = hub
            .search_raw_history_with_options(
                "lantern",
                &RawHistorySearchOptions::new(10)
                    .with_max_scan_bytes(bytes.len())
                    .with_max_records(3),
            )
            .unwrap();
        assert_eq!(exact.bytes_read, bytes.len());
        assert_eq!(exact.scanned_records, 3);
        assert_eq!(exact.examined_lines, 3);
        assert_eq!(exact.match_count, 3);
        assert!(exact.scan_complete);
        assert_eq!(exact.incomplete_reason, None);
        assert!(exact.corrupt.is_empty());

        for invalid in [
            RawHistorySearchOptions::new(0),
            RawHistorySearchOptions::new(5).with_max_scan_bytes(0),
            RawHistorySearchOptions::new(5).with_max_records(0),
        ] {
            assert!(matches!(
                hub.search_raw_history_with_options("lantern", &invalid),
                Err(MemoryError::InvalidInput(_))
            ));
        }

        drop(hub);
        let workspace = dir.path().to_string_lossy().into_owned();
        let json_cli = Command::new(env!("CARGO_BIN_EXE_agfm"))
            .args([
                "-w",
                &workspace,
                "--json",
                "history-search",
                "lantern",
                "--max-scan-bytes",
                &byte_budget.to_string(),
            ])
            .output()
            .unwrap();
        assert_eq!(json_cli.status.code(), Some(2));
        let report: serde_json::Value = serde_json::from_slice(&json_cli.stdout).unwrap();
        assert_eq!(report["scan_complete"], false);
        assert_eq!(report["incomplete_reason"], "byte_budget");
        assert_eq!(report["bytes_read"], byte_budget as u64);
        assert_eq!(report["scanned_records"], 1);
        assert_eq!(report["examined_lines"], 1);
        assert_eq!(report["corrupt"].as_array().unwrap().len(), 0);

        let record_cli = Command::new(env!("CARGO_BIN_EXE_agfm"))
            .args([
                "-w",
                &workspace,
                "--json",
                "history-search",
                "lantern",
                "--max-records",
                "1",
            ])
            .output()
            .unwrap();
        assert_eq!(record_cli.status.code(), Some(2));
        let report: serde_json::Value = serde_json::from_slice(&record_cli.stdout).unwrap();
        assert_eq!(report["scan_complete"], false);
        assert_eq!(report["incomplete_reason"], "record_budget");
        assert_eq!(report["scanned_records"], 1);
        assert_eq!(report["examined_lines"], 1);
        assert_eq!(report["match_count"], 1);
    }
}

#[test]
fn raw_history_line_budget_bounds_corruption_reports_not_only_valid_records() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("staging")).unwrap();
    fs::write(
        dir.path().join("staging/corrupt.jsonl"),
        b"not-json-one\nnot-json-two\nnot-json-three\n",
    )
    .unwrap();
    let report = agfm_core::search_raw_history_with_options(
        dir.path(),
        "anything",
        &RawHistorySearchOptions::new(5).with_max_records(2),
    )
    .unwrap();
    assert!(!report.scan_complete);
    assert_eq!(
        report.incomplete_reason,
        Some(HistoryScanIncomplete::RecordBudget)
    );
    assert_eq!(report.examined_lines, 2);
    assert_eq!(report.scanned_records, 0);
    assert_eq!(report.searched_records, 0);
    assert_eq!(report.items.len(), 0);
    assert_eq!(
        report.corrupt.len(),
        2,
        "third malformed line was never examined"
    );
    assert_eq!(report.bytes_read, 41);
}
