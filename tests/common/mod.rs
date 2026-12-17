#![allow(dead_code)]

use ai_game_for_memory::{Config, MemoryHub};
use tempfile::TempDir;

/// 每个测试一个独立的临时 workspace。
pub fn temp_workspace() -> TempDir {
    tempfile::tempdir().expect("create temp dir")
}

/// 用默认配置打开一个 hub。
pub fn open_hub(dir: &TempDir) -> MemoryHub {
    MemoryHub::open(dir.path()).expect("open hub")
}

/// 用给定配置打开一个 hub。
pub fn open_hub_with(dir: &TempDir, configure: impl FnOnce(Config) -> Config) -> MemoryHub {
    let config = configure(Config::new(dir.path()));
    MemoryHub::with_config(config).expect("open hub with config")
}
