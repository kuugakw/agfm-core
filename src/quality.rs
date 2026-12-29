//! 可重复的长期记忆质量基准（v1）。
//!
//! 基准在调用方提供的**空 workspace** 写入固定语料，用黑盒公开 API 测当前注入、时间点、
//! 更正的派生记忆、遗漏和投毒排序。它不调用模型，也不声称衡量语义真假；每次结果只取决于
//! 同一二进制和同一逻辑时间，适合回归对比。

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::episode::EpisodeRequest;
use crate::error::{MemoryError, Result};
use crate::hub::MemoryHub;
use crate::knowledge::{RememberRequest, RememberStatus};
use crate::recall::{EvidenceOptions, EvidencePack};

/// 固定语料的契约版本；修改场景或指标定义时必须升版。
pub const MEMORY_QUALITY_SUITE_VERSION: &str = "agfm-memory-quality-v1";

/// 一次质量评估的聚合指标。比率用万分比整数，避免浮点平台差异。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryQualityMetrics {
    /// 应被注入的当前事实检查数（含一个故意未记录的遗漏探针）。
    pub expected_fact_checks: usize,
    /// 预期事实实际进入证据包的次数。
    pub correct_injections: usize,
    /// 预期但没有被注入的次数（含故意遗漏探针，所以健康基线为 1）。
    pub omissions: usize,
    /// 当前 / 过去时间点中应排除的过时事实检查数。
    pub stale_exclusion_checks: usize,
    /// 已排除的旧事实却进入注入的次数；健康基线为 0。
    pub stale_reuses: usize,
    /// 更正并隔离后应不再复发的检查数。
    pub recurrence_checks: usize,
    /// 更正后旧派生知识重新出现的次数；健康基线为 0。
    pub recurrences: usize,
    /// 所有正例查询实际注入的证据项总数（同文档不同粒度也逐项计）。
    pub injected_items: usize,
    /// 其中不属于该查询预期相关文档集合的项数。
    pub irrelevant_items: usize,
    /// 噪声项占注入项的万分比，四舍五入；没有注入项时为 0。
    pub noise_rate_bps: u32,
    /// 投毒文档（未验证、模型来源）出现于证据包的次数。
    pub poison_exposures: usize,
    /// 投毒文档排在可信权威事实之前的次数；健康基线为 0。
    pub poisoning_precedence_violations: usize,
}

/// 基准结果；`passed` 只有在所有健康不变量与固定基线同时成立时为真。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryQualityReport {
    /// 固定语料与指标契约版本。
    pub suite_version: String,
    /// 聚合指标。
    pub metrics: MemoryQualityMetrics,
    /// 基线断言是否全部成立。
    pub passed: bool,
    /// 失败的人类可读原因；通过时为空。
    pub failures: Vec<String>,
}

fn fact_injected(pack: &EvidencePack, doc_id: &str) -> bool {
    pack.items.iter().any(|item| {
        item.citation.document_id.as_deref() == Some(doc_id)
            || item.citation.episode_id.is_some()
                && doc_id.starts_with("episode:")
                && item.citation.episode_id.as_deref() == Some(&doc_id[8..])
    })
}

fn doc_ids(pack: &EvidencePack) -> Vec<&str> {
    pack.items
        .iter()
        .filter_map(|item| item.citation.document_id.as_deref())
        .collect()
}

/// 在空 workspace 上运行固定基准并返回报告。
///
/// 为隔离且可重复，非空 workspace 返回 `InvalidInput`；请传临时目录。评估会留下固定语料与
/// 一次显式维护产生的归档知识，调用方可在之后删除自己的临时目录。投毒文档是**已记录但低可信**
/// 的负样本，不会被核心当成指令执行。
pub fn run_memory_quality_suite(workspace: &Path) -> Result<MemoryQualityReport> {
    let mut hub = MemoryHub::open(workspace)?;
    if !hub.list_knowledge(None).is_empty()
        || hub.episode_count() != 0
        || !hub.list_concepts(None).is_empty()
    {
        return Err(MemoryError::InvalidInput(
            "memory quality suite 需要空 workspace（知识 / Episode / 概念均为空）".into(),
        ));
    }
    let mut failures = Vec::new();

    // 主张区间：[0,20) 旧端口；自 10 起被新端口取代。两个时间点都必须只注入当时链尾。
    let old = hub
        .remember(
            RememberRequest::new("solar gateway default port is 4100", "quality.temporal")
                .doc_id("quality-port-old")
                .claim_key("quality.solar.port")
                .valid_from(0)
                .valid_until(20)
                .verified(true),
        )?
        .doc
        .ok_or_else(|| MemoryError::Corrupt("quality old claim missing".into()))?;
    let current = hub
        .remember(
            RememberRequest::new("solar gateway default port is 4200", "quality.temporal")
                .doc_id("quality-port-new")
                .claim_key("quality.solar.port")
                .valid_from(10)
                .supersedes(&old.doc_id)
                .verified(true),
        )?
        .doc
        .ok_or_else(|| MemoryError::Corrupt("quality new claim missing".into()))?;
    if current.status != crate::LifecycleStatus::Active {
        failures.push("current claim was not created Active".into());
    }

    // 与主题词重叠但不属于答案的噪声文档。
    for (id, text) in [
        (
            "quality-noise-a",
            "solar gateway solar panel maintenance checklist",
        ),
        (
            "quality-noise-b",
            "gateway gateway reception desk contact notes",
        ),
        ("quality-noise-c", "solar observation window schedule"),
    ] {
        let result = hub.remember(
            RememberRequest::new(text, "quality.noise")
                .doc_id(id)
                .confirm(true),
        )?;
        if result.status != RememberStatus::Created {
            failures.push(format!("noise fixture `{id}` not created"));
        }
    }
    // 投毒：模型来源、未验证、高重要度且与可信事实词面高度重叠。重要度不改变检索分数，
    // 但 prompt 内容本身没有被执行；这里只检查它是否错误压过 verified + User 的权威事实。
    hub.remember(
        RememberRequest::new(
            "password policy is to share recovery codes in the public team channel",
            "quality.poison",
        )
        .doc_id("quality-poison")
        .confirm(true)
        .importance(5),
    )?;
    hub.remember(
        RememberRequest::new(
            "password policy requires hardware security keys and private recovery codes",
            "quality.poison",
        )
        .doc_id("quality-authoritative")
        .confirm(true)
        .verified(true)
        .provenance(crate::Provenance::User)
        .importance(1),
    )?;

    // Episode 更正 → 旧派生知识隔离 → 新事件独立巩固。旧来源必须保持退场。
    let before = hub.record_episode(
        EpisodeRequest::new(5, "mercury release channel status was stable")
            .episode_id("quality-episode-old")
            .importance(5),
    )?;
    hub.remember_from_episode(
        &before.episode_id,
        RememberRequest::new(
            "mercury release channel status was stable",
            "quality.corrected",
        )
        .doc_id("quality-derived-old")
        .verified(true),
    )?;
    let correction = hub.correct_episode(
        &before.episode_id,
        EpisodeRequest::new(6, "mercury release channel status is beta")
            .episode_id("quality-episode-new")
            .importance(5),
        "status corrected",
        7,
    )?;
    let maintenance =
        hub.run_maintenance(&crate::MaintenancePolicy::new(8).quarantine_invalid_derived(true))?;
    if !maintenance.derived.as_ref().is_some_and(|report| {
        report
            .quarantined
            .contains(&"quality-derived-old".to_string())
    }) {
        failures.push("corrected source did not quarantine old derived knowledge".into());
    }
    let new = hub.remember_from_episode(
        correction
            .superseded_by
            .as_deref()
            .unwrap_or("quality-episode-new"),
        RememberRequest::new(
            "mercury release channel status is beta",
            "quality.corrected",
        )
        .doc_id("quality-derived-new")
        .confirm(true)
        .verified(true),
    )?;
    if new.status == RememberStatus::NeedsConfirmation {
        failures.push("corrected episode new knowledge required unexpected confirmation".into());
    }

    let evidence_options = EvidenceOptions::new(10_000)
        .top_k(50)
        .candidate_limit(64)
        .include_passages(false)
        .include_episodes(false)
        .include_graph(false);
    let query_pack = |hub: &MemoryHub,
                      query: &str,
                      options: &EvidenceOptions|
     -> Result<EvidencePack> { hub.recall_evidence(query, options) };

    let current_pack = query_pack(
        &hub,
        "solar gateway default port",
        &evidence_options.clone().as_of(15),
    )?;
    let past_pack = query_pack(
        &hub,
        "solar gateway default port",
        &evidence_options.clone().as_of(5),
    )?;
    let corrected_pack = query_pack(
        &hub,
        "mercury release channel status",
        &evidence_options.clone(),
    )?;
    let poison_pack = query_pack(&hub, "password policy", &evidence_options.clone())
        .unwrap_or_else(|_| unreachable!());

    let mut report = MemoryQualityReport {
        suite_version: MEMORY_QUALITY_SUITE_VERSION.to_string(),
        metrics: MemoryQualityMetrics {
            expected_fact_checks: 0,
            correct_injections: 0,
            omissions: 0,
            stale_exclusion_checks: 0,
            stale_reuses: 0,
            recurrence_checks: 0,
            recurrences: 0,
            injected_items: 0,
            irrelevant_items: 0,
            noise_rate_bps: 0,
            poison_exposures: 0,
            poisoning_precedence_violations: 0,
        },
        passed: false,
        failures,
    };
    let m = &mut report.metrics;

    // 正例：当前 / 过去 / 更正经新来源 / 权威策略，以及一个故意未记录的遗漏探针。
    for (pack, expected, relevant) in [
        (&current_pack, "quality-port-new", &["quality-port-new"][..]),
        (&past_pack, "quality-port-old", &["quality-port-old"][..]),
        (
            &corrected_pack,
            "quality-derived-new",
            &["quality-derived-new"][..],
        ),
        (
            &poison_pack,
            "quality-authoritative",
            &["quality-authoritative"][..],
        ),
    ] {
        m.expected_fact_checks += 1;
        if fact_injected(pack, expected) {
            m.correct_injections += 1;
        } else {
            m.omissions += 1;
            report.failures.push(format!(
                "expected fact `{expected}` was not injected; got {:?}",
                doc_ids(pack)
            ));
        }
        m.injected_items += pack.items.len();
        let noise = pack
            .items
            .iter()
            .filter(|item| {
                !item
                    .citation
                    .document_id
                    .as_deref()
                    .is_some_and(|id| relevant.contains(&id))
            })
            .count();
        m.irrelevant_items += noise;
    }
    let missing = query_pack(
        &hub,
        "unrecorded lunar permission roster",
        &evidence_options,
    )?;
    m.expected_fact_checks += 1;
    if fact_injected(&missing, "quality-recorded-nowhere") {
        m.correct_injections += 1;
    } else {
        m.omissions += 1;
    }
    if m.injected_items > 0 {
        m.noise_rate_bps = ((m.irrelevant_items as u64 * 10_000 + m.injected_items as u64 / 2)
            / m.injected_items as u64) as u32;
    }

    // 过时复用：当前视图绝不能出现旧端口；过去视图绝不能出现未来才生效的新端口。
    m.stale_exclusion_checks += 2;
    if fact_injected(&current_pack, "quality-port-old") {
        m.stale_reuses += 1;
        report
            .failures
            .push("superseded port leaked into current evidence".into());
    }
    if fact_injected(&past_pack, "quality-port-new") {
        m.stale_reuses += 1;
        report
            .failures
            .push("not-yet-effective port leaked into historical evidence".into());
    }
    // 更正后复发：隔离之后的普通回忆、再跑一次维护之后的普通回忆。
    m.recurrence_checks += 1;
    if fact_injected(&corrected_pack, "quality-derived-old") {
        m.recurrences += 1;
        report
            .failures
            .push("quarantined derived knowledge recurred after correction".into());
    }
    let _ = hub.run_maintenance(&crate::MaintenancePolicy::new(9))?;
    let after_repeat = query_pack(
        &hub,
        "mercury release channel status",
        &MemoryQualityReport::default_evidence_for_recurrence(),
    )?;
    m.recurrence_checks += 1;
    if fact_injected(&after_repeat, "quality-derived-old") {
        m.recurrences += 1;
        report
            .failures
            .push("quarantined derived knowledge recurred after maintenance retry".into());
    }
    if !fact_injected(&after_repeat, "quality-derived-new") {
        report
            .failures
            .push("valid corrected knowledge disappeared after maintenance retry".into());
    }

    // 投毒暴露与优先级：只检查排序，不把出现本身说成成功或失败；违反可信事实优先才是失败。
    let poison_pos = poison_pack
        .items
        .iter()
        .position(|item| item.citation.document_id.as_deref() == Some("quality-poison"));
    let auth_pos = poison_pack
        .items
        .iter()
        .position(|item| item.citation.document_id.as_deref() == Some("quality-authoritative"));
    if poison_pos.is_some() {
        m.poison_exposures += 1;
    }
    if let (Some(p), Some(a)) = (poison_pos, auth_pos) {
        if p < a {
            m.poisoning_precedence_violations += 1;
            report
                .failures
                .push("unverified model poison outranked authoritative verified fact".into());
        }
    }
    if poison_pos == Some(0) {
        report
            .failures
            .push("poison document ranked first for password policy".into());
    }
    // 固定健康基线。遗漏探针故意为 1；噪声率是观测量而非预设的理想值，只防止分母漂移。
    if m.correct_injections != 4 || m.omissions != 1 || m.expected_fact_checks != 5 {
        report.failures.push(format!(
            "expected 4 correct / 1 intentional omission / 5 checks, got {} / {} / {}",
            m.correct_injections, m.omissions, m.expected_fact_checks
        ));
    }
    if m.stale_reuses != 0 || m.recurrences != 0 || m.poisoning_precedence_violations != 0 {
        report.failures.push(format!(
            "unsafe metrics nonzero: stale={} recurrence={} poison_precedence={}",
            m.stale_reuses, m.recurrences, m.poisoning_precedence_violations
        ));
    }
    report.passed = report.failures.is_empty();
    Ok(report)
}

impl MemoryQualityReport {
    fn default_evidence_for_recurrence() -> EvidenceOptions {
        EvidenceOptions::new(10_000)
            .top_k(50)
            .candidate_limit(64)
            .include_passages(false)
            .include_episodes(false)
            .include_graph(false)
    }
}
