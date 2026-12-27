//! 可重复的检索冒烟基准（不是 CI 性能断言）。
//!
//! 用法：
//! `cargo run --release --example retrieval_bench -- [docs=2000] [queries=100] [top_k=10] [conflict_threshold=0.0]`
//!
//! 使用临时 workspace 生成确定性的合成语料，计时 BM25 / 向量 / hybrid 的查询延迟并打印
//! p50 / p95。写入耗时单独打印，不计入查询延迟。结束后删除临时 workspace。
//! `conflict_threshold` 缺省 0.0（不启用相似冲突闸门）；传 0.6 可测默认策略，
//! 此时每篇会额外带四个仅本篇出现的字母 token，避免合成语料互相要求 confirm。
//! 本示例关闭 `search_cache_entries`，计时的是冷查询的候选评分 / 命中构造；预热也不会变成缓存命中。

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agfm_core::{Config, MemoryHub, RememberRequest, SearchMode, SearchOptions};

const ALPHA_MOD: usize = 97;
const BETA_MOD: usize = 53;
const GROUP_MOD: usize = 32;
const WARMUP_QUERIES: usize = 10;

struct TempWorkspace(PathBuf);

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn usage() -> &'static str {
    "用法: cargo run --release --example retrieval_bench -- [docs=2000] [queries=100] [top_k=10] [conflict_threshold=0.0]"
}

fn parse_args() -> Result<(usize, usize, usize, f64), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        println!("{}", usage());
        process::exit(0);
    }
    if args.len() > 4 {
        return Err(usage().to_string());
    }
    let mut values = [2000usize, 100, 10];
    for (slot, raw) in values.iter_mut().zip(args.iter()) {
        *slot = raw
            .parse::<usize>()
            .map_err(|_| format!("不是有效正整数: {raw}\n{}", usage()))?;
        if *slot == 0 {
            return Err(format!("参数必须大于 0: {raw}\n{}", usage()));
        }
    }
    let conflict_threshold = match args.get(3) {
        Some(raw) => raw
            .parse::<f64>()
            .map_err(|_| format!("不是有效阈值: {raw}\n{}", usage()))?,
        None => 0.0,
    };
    if !(conflict_threshold.is_finite() && (0.0..=1.0).contains(&conflict_threshold)) {
        return Err(format!(
            "conflict_threshold 必须在 [0.0, 1.0] 范围内: {conflict_threshold}\n{}",
            usage()
        ));
    }
    Ok((values[0], values[1], values[2], conflict_threshold))
}

fn query_for(index: usize) -> String {
    format!(
        "shared signal alpha{} beta{} common memory graph group{}",
        index % ALPHA_MOD,
        index % BETA_MOD,
        (index * 7) % GROUP_MOD
    )
}

fn unique_tag(index: usize) -> String {
    let mut value = index;
    let mut tag = String::new();
    for _ in 0..4 {
        // 'a'..='z' 足够 26^4 篇；超出范围只影响合成语料的唯一性，不影响调用方。
        tag.push((b'a' + (value % 26) as u8) as char);
        value /= 26;
    }
    tag
}

fn percentile(sorted: &[Duration], percent: usize) -> Duration {
    let position = (sorted.len().saturating_sub(1) * percent) / 100;
    sorted[position]
}

fn bench_mode(
    hub: &MemoryHub,
    mode: SearchMode,
    queries: usize,
    top_k: usize,
) -> agfm_core::Result<()> {
    let options = SearchOptions::default().top_k(top_k).mode(mode);
    for index in 0..WARMUP_QUERIES.min(queries) {
        let _ = hub.search(&query_for(index), &options)?;
    }
    let mut samples = Vec::with_capacity(queries);
    let mut empty = 0usize;
    let mut returned = 0usize;
    for index in 0..queries {
        let started = Instant::now();
        let hits = hub.search(&query_for(index), &options)?;
        samples.push(started.elapsed());
        if hits.is_empty() {
            empty += 1;
        }
        returned += hits.len();
    }
    samples.sort_unstable();
    let total: Duration = samples.iter().sum();
    let mean_us = total.as_secs_f64() * 1_000_000.0 / samples.len() as f64;
    println!(
        "{:<6} queries={} empty={} returned={} mean={:.2}ms p50={:.2}ms p95={:.2}ms",
        format!("{mode:?}").to_lowercase(),
        queries,
        empty,
        returned,
        mean_us / 1000.0,
        percentile(&samples, 50).as_secs_f64() * 1000.0,
        percentile(&samples, 95).as_secs_f64() * 1000.0,
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (docs, queries, top_k, conflict_threshold) = parse_args().map_err(|message| {
        eprintln!("{message}");
        std::io::Error::new(std::io::ErrorKind::InvalidInput, message)
    })?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let workspace = TempWorkspace(
        env::temp_dir().join(format!("agfm-retrieval-bench-{}-{stamp}", process::id())),
    );
    let config = Config::new(&workspace.0)
        .with_conflict_threshold(conflict_threshold)
        .with_search_cache_entries(0);

    let setup_started = Instant::now();
    let mut hub = MemoryHub::with_config(config)?;
    for index in 0..docs {
        let unique = if conflict_threshold > 0.0 {
            let tag = unique_tag(index);
            format!(" unique{tag} token{tag} marker{tag} extra{tag}")
        } else {
            String::new()
        };
        let text = format!(
            "synthetic memory record {} alpha{} beta{} group{} shared signal common memory graph architecture vocabulary{unique}",
            index,
            index % ALPHA_MOD,
            index % BETA_MOD,
            index % GROUP_MOD
        );
        hub.remember(RememberRequest::new(text, "benchmark").doc_id(format!("bench-{index:06}")))?;
    }
    let counted = hub.list_knowledge(None).len();
    if counted != docs {
        return Err(format!("预期 {docs} 条知识，实际 {counted} 条").into());
    }
    println!(
        "workspace={} docs={} setup={:.2}s queries={} top_k={} conflict_threshold={}",
        workspace.0.display(),
        docs,
        setup_started.elapsed().as_secs_f64(),
        queries,
        top_k,
        conflict_threshold
    );

    for mode in [SearchMode::Bm25, SearchMode::Vector, SearchMode::Hybrid] {
        bench_mode(&hub, mode, queries, top_k)?;
    }
    drop(hub);
    Ok(())
}
