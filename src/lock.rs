//! 工作区独占锁。
//!
//! 同一个 workspace 只允许一个写者。`MemoryHub` 打开时取得操作系统级
//! 文件锁并持有到实例被 drop；第二个实例（同进程或跨进程）会得到
//! [`MemoryError::Locked`]。进程崩溃时由操作系统自动释放。

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use fs4::fs_std::FileExt;

use crate::error::{MemoryError, Result};

/// 持有 workspace 独占锁的守卫对象。
#[derive(Debug)]
pub(crate) struct WorkspaceLock {
    file: File,
    path: PathBuf,
}

impl WorkspaceLock {
    /// 尝试获取 `<workspace>/.agfm.lock` 的独占锁。
    pub fn acquire(workspace: &Path) -> Result<Self> {
        fs::create_dir_all(workspace)?;
        let path = workspace.join(".agfm.lock");
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)?;
        match file.try_lock_exclusive() {
            Ok(true) => Ok(Self { file, path }),
            Ok(false) => Err(MemoryError::Locked(workspace.to_path_buf())),
            Err(err) => Err(err.into()),
        }
    }
}

impl Drop for WorkspaceLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
        // 锁文件本身保留：删除它会引入“两个进程各自创建新 inode 并都拿到锁”的竞态。
        let _ = &self.path;
    }
}
