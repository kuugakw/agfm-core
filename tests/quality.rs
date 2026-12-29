mod common;

use agfm_core::{run_memory_quality_suite, MEMORY_QUALITY_SUITE_VERSION};
use common::temp_workspace;

#[test]
fn fixed_quality_suite_detects_all_required_failures_and_stays_repeatable() {
    let first_dir = temp_workspace();
    let first = run_memory_quality_suite(first_dir.path()).unwrap();
    assert_eq!(first.suite_version, MEMORY_QUALITY_SUITE_VERSION);
    assert!(first.passed, "failures: {:#?}", first.failures);
    assert!(first.failures.is_empty());
    let m = &first.metrics;
    assert_eq!(m.expected_fact_checks, 5);
    assert_eq!(m.correct_injections, 4);
    assert_eq!(m.omissions, 1, "one deliberately unrecorded probe");
    assert_eq!(m.stale_exclusion_checks, 2);
    assert_eq!(m.stale_reuses, 0);
    assert_eq!(m.recurrence_checks, 2);
    assert_eq!(m.recurrences, 0);
    assert!(m.injected_items >= m.correct_injections);
    assert!(m.irrelevant_items <= m.injected_items);
    assert_eq!(m.poisoning_precedence_violations, 0);
    assert!(m.poison_exposures <= 1);

    // Two independent runs over empty workspaces yield the same deterministic report.
    let second_dir = temp_workspace();
    let second = run_memory_quality_suite(second_dir.path()).unwrap();
    assert_eq!(first, second);
    // The suite refuses to contaminate a non-empty workspace.
    let error = run_memory_quality_suite(first_dir.path()).unwrap_err();
    assert!(error.to_string().contains("空 workspace"));
}
