mod common;

use std::fs;

use agfm_core::context::TRUNCATION_MARKER;
use agfm_core::{Config, MemoryError};
use serde_json::json;

use common::{open_hub, open_hub_with, temp_workspace};

#[test]
fn snapshot_roundtrip_with_state_metadata_list_restore_delete() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let state =
        json!({"theme": "dark", "page": "settings", "tabs": ["appearance", "notifications"]});
    let meta = hub
        .create_snapshot(
            "before_config_change",
            Some(state.clone()),
            false,
            Some(json!({"by": "test"})),
        )
        .unwrap();
    assert_eq!(meta.name, "before_config_change");
    assert_eq!(meta.state_size, 3);
    assert!(!meta.has_context);
    assert!(meta.snapshot_id.starts_with("before_config_change_"));
    assert!(meta.file_path.exists());
    assert!(meta.file_path.starts_with(dir.path().join("snapshots")));

    let snapshot = hub.load_snapshot(&meta.snapshot_id).unwrap().unwrap();
    assert_eq!(snapshot.state, state);
    assert_eq!(snapshot.metadata, Some(json!({"by": "test"})));
    assert!(snapshot.context.is_none());

    let listed = hub.list_snapshots().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].snapshot_id, meta.snapshot_id);

    assert_eq!(
        hub.restore_snapshot(&meta.snapshot_id).unwrap(),
        Some(state)
    );
    assert!(hub.delete_snapshot(&meta.snapshot_id).unwrap());
    assert!(!hub.delete_snapshot(&meta.snapshot_id).unwrap());
    assert!(hub.list_snapshots().unwrap().is_empty());
    assert_eq!(hub.restore_snapshot(&meta.snapshot_id).unwrap(), None);
}

#[test]
fn snapshot_name_lookup_returns_latest_and_same_second_gets_suffix() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let first = hub
        .create_snapshot("checkpoint", Some(json!({"step": 1})), false, None)
        .unwrap();
    let second = hub
        .create_snapshot("checkpoint", Some(json!({"step": 2})), false, None)
        .unwrap();
    assert_ne!(first.snapshot_id, second.snapshot_id);
    assert_eq!(hub.list_snapshots().unwrap().len(), 2);

    // 按名称解析到最新一个
    assert_eq!(
        hub.restore_snapshot("checkpoint").unwrap(),
        Some(json!({"step": 2}))
    );
    // 用第二个 ID 的前缀解析（只去掉最后 1 个字符）：
    // 若同秒创建则第二个 ID 形如 <base>_2，前缀 <base>_ 只匹配第二个；
    // 若跨秒创建，前缀也只可能匹配到更晚的第二个（或同时匹配两者时取最新）。
    let prefix = &second.snapshot_id[..second.snapshot_id.len() - 1];
    let restored = hub.restore_snapshot(prefix).unwrap().unwrap();
    assert_eq!(restored["step"], 2);
    // 精确 ID 仍然精确命中
    assert_eq!(
        hub.restore_snapshot(&first.snapshot_id).unwrap(),
        Some(json!({"step": 1}))
    );
    // 未知目标返回 None
    assert_eq!(hub.restore_snapshot("no-such-snapshot").unwrap(), None);
}

#[test]
fn snapshot_name_is_sanitized_and_cannot_escape_workspace() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    let meta = hub
        .create_snapshot("../../outside", Some(json!({"x": 1})), false, None)
        .unwrap();
    let snapshots_dir = dir.path().join("snapshots");
    assert_eq!(meta.file_path.parent().unwrap(), snapshots_dir);
    assert!(meta.file_path.exists());
    assert_eq!(meta.name, "../../outside");
    // 删除接口只接受精确、安全的 snapshot_id，路径穿越直接返回 false
    assert!(!hub.delete_snapshot("../../outside").unwrap());
    assert!(!hub.delete_snapshot("../snapshots").unwrap());
    assert!(meta.file_path.exists());
    // state 必须是 JSON 对象
    let err = hub
        .create_snapshot("bad", Some(json!([1, 2, 3])), false, None)
        .unwrap_err();
    assert!(matches!(err, MemoryError::InvalidInput(_)));
}

#[test]
fn context_clear_creates_snapshot_by_default_and_can_be_disabled() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.add_to_context("用户询问超时怎么处理", "user").unwrap();
    hub.add_to_context("先重试 3 次", "assistant").unwrap();
    let before = hub.context_info();
    assert_eq!(before.entry_count, 2);
    assert!(before.current_tokens > 0);
    assert!(before.usage_ratio > 0.0 && before.usage_ratio < 1.0);

    let cleared = hub.clear_context(None).unwrap();
    assert_eq!(cleared, before.current_tokens);
    assert_eq!(hub.context_info().current_tokens, 0);
    assert_eq!(hub.context_info().entry_count, 0);

    let snaps = hub.list_snapshots().unwrap();
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].name, "before_context_clear");
    assert!(snaps[0].has_context);

    hub.add_to_context("新的内容", "user").unwrap();
    let cleared = hub.clear_context(Some(false)).unwrap();
    assert!(cleared > 0);
    assert_eq!(hub.list_snapshots().unwrap().len(), 1, "禁用时不应新增快照");
}

#[test]
fn snapshot_with_context_restores_window_exactly() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    hub.add_to_context("我是用户，我的猫叫团子", "user")
        .unwrap();
    hub.add_to_context("记住了，团子", "assistant").unwrap();
    let info_before = hub.context_info();
    let text_before = hub.context_text();

    let meta = hub
        .create_snapshot("with_context", None, true, None)
        .unwrap();
    assert!(meta.has_context);
    assert_eq!(meta.state_size, 2);

    // 清空并写入别的内容
    hub.clear_context(Some(false)).unwrap();
    hub.add_to_context("别的内容", "user").unwrap();
    assert_ne!(hub.context_text(), text_before);

    let restored = hub.restore_snapshot(&meta.snapshot_id).unwrap().unwrap();
    assert_eq!(restored["context_tokens"], info_before.current_tokens);
    let info_after = hub.context_info();
    assert_eq!(info_after.current_tokens, info_before.current_tokens);
    assert_eq!(info_after.entry_count, info_before.entry_count);
    assert_eq!(hub.context_text(), text_before);
    assert!(hub.context_text().contains("团子"));
}

#[test]
fn restoring_snapshot_of_empty_context_clears_current_window() {
    let dir = temp_workspace();
    let mut hub = open_hub(&dir);
    // 捕获“空上下文”
    let meta = hub
        .create_snapshot("empty_state", Some(json!({"step": 0})), true, None)
        .unwrap();
    hub.add_to_context("后来写入的内容", "user").unwrap();
    assert!(hub.context_info().entry_count > 0);
    hub.restore_snapshot(&meta.snapshot_id).unwrap().unwrap();
    assert_eq!(hub.context_info().entry_count, 0);
    assert_eq!(hub.context_info().current_tokens, 0);
    assert_eq!(hub.context_text(), "");
}

#[test]
fn context_evicts_oldest_entries_when_exceeding_limit() {
    let dir = temp_workspace();
    let mut hub = open_hub_with(&dir, |config| {
        config
            .with_context_max_tokens(40)
            .with_context_eviction_ratio(0.5)
    });
    let first = "A".repeat(20);
    let last = "Z".repeat(20);
    hub.add_to_context(&first, "user").unwrap();
    for index in 0..12 {
        hub.add_to_context(&format!("{index:02} {}", "x".repeat(20)), "user")
            .unwrap();
        let info = hub.context_info();
        assert!(
            info.current_tokens <= info.max_tokens,
            "current_tokens={} 不应超过 max_tokens={}",
            info.current_tokens,
            info.max_tokens
        );
    }
    let info = hub.context_info();
    assert!(info.entry_count < 13, "应淘汰最旧内容");
    assert!(info.entry_count >= 1);
    hub.add_to_context(&last, "user").unwrap();
    let text = hub.context_text();
    assert!(text.contains(&last), "最新内容必须保留");
    assert!(!text.contains(&first), "最旧内容应已被淘汰");
    assert!(hub.context_info().current_tokens <= 40);
}

#[test]
fn oversized_single_entry_is_truncated_with_marker() {
    let dir = temp_workspace();
    let mut hub = open_hub_with(&dir, |config| config.with_context_max_tokens(12));
    hub.add_to_context(&"长".repeat(500), "agent").unwrap();
    let info = hub.context_info();
    assert_eq!(info.entry_count, 1);
    assert!(info.current_tokens <= 12);
    let text = hub.context_text();
    assert!(text.contains(TRUNCATION_MARKER));
    assert!(text.chars().count() < 60);
}

#[test]
fn empty_context_text_is_ignored_and_state_persists_across_reopen() {
    let dir = temp_workspace();
    let info_before = {
        let mut hub = open_hub(&dir);
        assert!(!hub.add_to_context("", "user").unwrap());
        assert_eq!(hub.context_info().entry_count, 0);
        hub.add_to_context("第一条", "user").unwrap();
        hub.add_to_context("第二条", "assistant").unwrap();
        let info = hub.context_info();
        assert_eq!(info.entry_count, 2);
        assert!(hub.context_text().contains("[assistant] 第二条"));
        info
    };
    let hub = open_hub(&dir);
    let info_after = hub.context_info();
    assert_eq!(info_after.current_tokens, info_before.current_tokens);
    assert_eq!(info_after.entry_count, 2);
    assert_eq!(info_after.max_tokens, info_before.max_tokens);
    assert!(hub.context_text().contains("第一条"));
}

#[test]
fn legacy_python_context_state_can_be_loaded() {
    let dir = temp_workspace();
    fs::write(
        dir.path().join("context_state.json"),
        r#"{"context_window": "[gui] 旧版第一条\n[gui] 旧版第二条\n", "context_tokens": 999}"#,
    )
    .unwrap();
    let hub = open_hub(&dir);
    let info = hub.context_info();
    assert_eq!(info.entry_count, 2);
    assert!(info.current_tokens > 0 && info.current_tokens != 999);
    assert!(hub.context_text().contains("旧版第一条"));
    assert!(hub.context_text().contains("旧版第二条"));
}

#[test]
fn context_survives_snapshot_roundtrip_after_reopen() {
    let dir = temp_workspace();
    let meta = {
        let mut hub = open_hub(&dir);
        hub.add_to_context("会保存的上下文", "user").unwrap();
        hub.create_snapshot("ctx", None, true, None).unwrap()
    };
    let mut hub = open_hub(&dir);
    assert_eq!(hub.context_info().entry_count, 1);
    hub.clear_context(Some(false)).unwrap();
    hub.restore_snapshot(&meta.snapshot_id).unwrap().unwrap();
    assert!(hub.context_text().contains("会保存的上下文"));
    drop(hub);

    let hub = open_hub(&dir);
    assert!(hub.context_text().contains("会保存的上下文"));
}

#[test]
fn context_limit_config_shapes_window() {
    let dir = temp_workspace();
    let mut hub = open_hub_with(&dir, |config| {
        config
            .with_context_max_tokens(200)
            .with_context_eviction_ratio(0.25)
    });
    assert_eq!(hub.context_info().max_tokens, 200);
    hub.add_to_context("x", "s").unwrap();
    assert_eq!(hub.config().context_eviction_ratio, 0.25);
    // 非法配置在打开时直接失败
    let bad_dir = temp_workspace();
    let err = open_with_ratio_error(&bad_dir, 0.0);
    assert!(matches!(err, MemoryError::Config(_)));
}

fn open_with_ratio_error(dir: &tempfile::TempDir, ratio: f64) -> MemoryError {
    let config = Config::new(dir.path()).with_context_eviction_ratio(ratio);
    match agfm_core::MemoryHub::with_config(config) {
        Ok(_) => panic!("expected config error"),
        Err(err) => err,
    }
}
