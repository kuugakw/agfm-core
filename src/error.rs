//! 错误类型。
//!
//! 这是库，不是原型：所有可恢复的失败都以 `Result` 返回，不再打印后静默吞掉。

use std::path::PathBuf;

/// `agfm_core` 的统一错误类型。
#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    /// 底层 I/O 失败。
    #[error("I/O 错误: {0}")]
    Io(#[from] std::io::Error),

    /// JSON 序列化 / 反序列化失败。
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),

    /// 配置不合法。
    #[error("配置无效: {0}")]
    Config(String),

    /// 调用方传入了不合法的参数。
    #[error("输入无效: {0}")]
    InvalidInput(String),

    /// 同一个 workspace 已被另一个 `MemoryHub` / 进程独占。
    #[error("工作区已被另一个实例锁定: {}", .0.display())]
    Locked(PathBuf),

    /// 找不到指定的对象。
    #[error("未找到: {0}")]
    NotFound(String),

    /// 能力令牌无效、已撤销 / 已过期，或缺少执行该操作所需的权利 / 命名空间。
    #[error("权限不足: {0}")]
    PermissionDenied(String),

    /// 磁盘上的数据无法解析或已损坏。
    #[error("数据损坏: {0}")]
    Corrupt(String),

    /// 工作区使用了当前版本不支持的新格式。
    #[error("不支持的数据格式: {0}")]
    UnsupportedFormat(String),

    /// 0.8 配额：新写入或更新会超过显式资源上限，已拒绝且未写入。
    #[error("超出配额: {0}")]
    QuotaExceeded(String),
}

/// 库的 `Result` 别名。
pub type Result<T> = std::result::Result<T, MemoryError>;
