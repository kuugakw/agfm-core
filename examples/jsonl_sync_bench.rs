//! Non-gating, machine-specific latency probe for the default JSONL `sync_data` barrier.
//!
//! Usage: jsonl_sync_bench [--out FILE] [--rounds N] [--append-ops N] [--stage-ops N]
//! It alternates durable and flush-only order between rounds and measures fresh workspaces.

use std::env;
use std::error::Error;
use std::fs;
use std::hint::black_box;
use std::time::Instant;

use agfm_core::{util, Config, MemoryHub, StageOptions};
use serde_json::json;

fn percentile(sorted_nanos: &[u64], fraction: f64) -> f64 {
    let rank = ((sorted_nanos.len() as f64 * fraction).ceil() as usize)
        .saturating_sub(1)
        .min(sorted_nanos.len().saturating_sub(1));
    sorted_nanos[rank] as f64 / 1_000.0
}

fn stats(mut samples_nanos: Vec<u64>) -> serde_json::Value {
    samples_nanos.sort_unstable();
    let total_nanos: u64 = samples_nanos.iter().sum();
    json!({
        "operations": samples_nanos.len(),
        "total_ms": total_nanos as f64 / 1_000_000.0,
        "ops_per_second": samples_nanos.len() as f64 / (total_nanos as f64 / 1_000_000_000.0),
        "mean_us": total_nanos as f64 / samples_nanos.len() as f64 / 1_000.0,
        "p50_us": percentile(&samples_nanos, 0.50),
        "p95_us": percentile(&samples_nanos, 0.95),
        "p99_us": percentile(&samples_nanos, 0.99),
        "min_us": samples_nanos[0] as f64 / 1_000.0,
        "max_us": *samples_nanos.last().unwrap() as f64 / 1_000.0,
    })
}

fn measure_append(
    round: usize,
    durable: bool,
    ops: usize,
    warmup: usize,
) -> Result<serde_json::Value, Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let file = root.path().join("durable.jsonl");
    let line = r#"{"seq":0,"payload":"jsonl-sync-benchmark"}"#.to_string();
    for _ in 0..warmup {
        if durable {
            util::append_json_lines_durable(&file, std::slice::from_ref(&line))?;
        } else {
            util::append_json_lines(&file, std::slice::from_ref(&line))?;
        }
    }
    let mut samples = Vec::with_capacity(ops);
    for _ in 0..ops {
        let started = Instant::now();
        if durable {
            util::append_json_lines_durable(&file, std::slice::from_ref(&line))?;
        } else {
            util::append_json_lines(&file, std::slice::from_ref(&line))?;
        }
        samples.push(started.elapsed().as_nanos() as u64);
    }
    let mut result = stats(samples);
    result["round"] = json!(round);
    result["durable"] = json!(durable);
    Ok(result)
}

fn measure_stage(
    round: usize,
    durable: bool,
    ops: usize,
    warmup: usize,
) -> Result<serde_json::Value, Box<dyn Error>> {
    let root = tempfile::tempdir()?;
    let config = Config::new(root.path())
        .with_sync_jsonl_writes(durable)
        .with_context_max_tokens(1_000_000);
    let mut hub = MemoryHub::with_config(config)?;
    for index in 0..warmup {
        hub.stage_action(
            &format!("jsonl sync benchmark warmup {index}"),
            StageOptions::default(),
        )?;
    }
    let mut samples = Vec::with_capacity(ops);
    for index in 0..ops {
        let content = format!("jsonl sync benchmark stage {index}");
        let started = Instant::now();
        let record = hub.stage_action(
            black_box(&content),
            StageOptions::default().source("jsonl-sync-bench"),
        )?;
        black_box(record.dedup_id);
        samples.push(started.elapsed().as_nanos() as u64);
    }
    let mut result = stats(samples);
    result["round"] = json!(round);
    result["durable"] = json!(durable);
    Ok(result)
}

fn median_and_ratio(rounds: &[serde_json::Value], durable: bool) -> serde_json::Value {
    let mut means: Vec<f64> = rounds
        .iter()
        .filter(|row| row["durable"] == json!(durable))
        .map(|row| row["mean_us"].as_f64().unwrap())
        .collect();
    let mut throughput: Vec<f64> = rounds
        .iter()
        .filter(|row| row["durable"] == json!(durable))
        .map(|row| row["ops_per_second"].as_f64().unwrap())
        .collect();
    means.sort_by(|a, b| a.total_cmp(b));
    throughput.sort_by(|a, b| a.total_cmp(b));
    let median = |values: &[f64]| {
        if values.len() % 2 == 0 {
            (values[values.len() / 2 - 1] + values[values.len() / 2]) / 2.0
        } else {
            values[values.len() / 2]
        }
    };
    json!({
        "durable": durable,
        "rounds": means.len(),
        "median_of_round_mean_us": median(&means),
        "median_of_round_ops_per_second": median(&throughput),
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let mut out: Option<String> = None;
    let mut rounds = 5_usize;
    let mut append_ops = 200_usize;
    let mut stage_ops = 80_usize;
    while let Some(arg) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {arg}"))?;
        match arg.as_str() {
            "--out" => out = Some(value),
            "--rounds" => rounds = value.parse()?,
            "--append-ops" => append_ops = value.parse()?,
            "--stage-ops" => stage_ops = value.parse()?,
            other => return Err(format!("unknown argument {other}").into()),
        }
    }
    if rounds == 0 || append_ops == 0 || stage_ops == 0 {
        return Err("rounds and operation counts must be positive".into());
    }

    let mut append_rounds = Vec::new();
    let mut stage_rounds = Vec::new();
    for round in 0..rounds {
        let order = if round % 2 == 0 {
            [true, false]
        } else {
            [false, true]
        };
        for durable in order {
            append_rounds.push(measure_append(round, durable, append_ops, 10)?);
            stage_rounds.push(measure_stage(round, durable, stage_ops, 5)?);
        }
    }
    let appended = json!({
        "flush_only": median_and_ratio(&append_rounds, false),
        "durable": median_and_ratio(&append_rounds, true),
        "rounds_detail": append_rounds,
    });
    let staged = json!({
        "flush_only": median_and_ratio(&stage_rounds, false),
        "durable": median_and_ratio(&stage_rounds, true),
        "rounds_detail": stage_rounds,
    });
    let append_ratio = appended["durable"]["median_of_round_mean_us"]
        .as_f64()
        .unwrap()
        / appended["flush_only"]["median_of_round_mean_us"]
            .as_f64()
            .unwrap();
    let stage_ratio = staged["durable"]["median_of_round_mean_us"]
        .as_f64()
        .unwrap()
        / staged["flush_only"]["median_of_round_mean_us"]
            .as_f64()
            .unwrap();
    let report = json!({
        "schema": "agfm-jsonl-sync-cost-v1",
        "generated_at": chrono::Utc::now().to_rfc3339(),
        "environment": {
            "os": env::consts::OS,
            "arch": env::consts::ARCH,
            "processor_identifier": env::var("PROCESSOR_IDENTIFIER").ok(),
            "logical_cpu_count": std::thread::available_parallelism().map(|n| n.get()).ok(),
            "release_build": !cfg!(debug_assertions),
            "workspace_storage": "fresh directory under OS temp",
            "note": "machine-specific observation, not a cross-device SLA; hub stage also includes atomic context-state sync in both modes"
        },
        "method": {
            "rounds": rounds,
            "append_ops_per_mode_per_round": append_ops,
            "stage_ops_per_mode_per_round": stage_ops,
            "warmup_append": 10,
            "warmup_stage": 5,
            "order": "alternating durable/flush order across rounds; new temp directory per mode and round",
            "stats": "pXX uses nearest-rank ceil(n*p), one-based converted to zero-based; summary is the median of per-round values"
        },
        "direct_jsonl_append": appended,
        "hub_stage_action": staged,
        "ratios": {
            "direct_durable_over_flush_only_mean_latency": append_ratio,
            "hub_stage_durable_over_flush_only_mean_latency": stage_ratio,
            "direct_durable_over_flush_only_throughput": 1.0 / append_ratio,
            "hub_stage_durable_over_flush_only_throughput": 1.0 / stage_ratio
        }
    });
    let text = serde_json::to_string_pretty(&report)?;
    if let Some(path) = out {
        fs::write(path, text + "\n")?;
    } else {
        println!("{text}");
    }
    Ok(())
}
