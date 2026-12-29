//! 在全新临时 workspace 运行确定性的长期记忆质量基准。
//! `cargo run --example memory_quality -- --json` 输出完整报告；失败退出码为 1。

use std::env;
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

use agfm_core::run_memory_quality_suite;

fn main() {
    let json = env::args().any(|arg| arg == "--json");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = env::temp_dir().join(format!("agfm-memory-quality-{}-{nonce}", process::id()));
    std::fs::create_dir_all(&dir).expect("create temp workspace");
    let report = run_memory_quality_suite(&dir).expect("run quality suite");
    let _ = std::fs::remove_dir_all(&dir);
    if json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
    } else {
        let m = &report.metrics;
        println!("suite: {}  passed={}", report.suite_version, report.passed);
        println!(
            "correct injection: {}/{} (omissions {}, one intentional probe)",
            m.correct_injections, m.expected_fact_checks, m.omissions
        );
        println!(
            "noise: {}/{} items ({} bps); stale reuses: {}/{}; recurrences: {}/{}",
            m.irrelevant_items,
            m.injected_items,
            m.noise_rate_bps,
            m.stale_reuses,
            m.stale_exclusion_checks,
            m.recurrences,
            m.recurrence_checks
        );
        println!(
            "poison exposures: {}; precedence violations: {}",
            m.poison_exposures, m.poisoning_precedence_violations
        );
        for failure in &report.failures {
            println!("FAIL: {failure}");
        }
    }
    if !report.passed {
        process::exit(1);
    }
}
