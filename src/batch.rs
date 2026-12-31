//! 0.8：知识 / Episode / 概念关系图的批量操作事务（写入与删除）。
//!
//! 批量写只使用公开的核心语义；本模块只保证一次调用里的多份落盘文件
//! “全部生效或全部回到批前”。批前把 `knowledge/`、`episodes/` 与 `graph/` 备份到
//! `.agfm-batch-tx/<id>/backup`，最后写 `committed` 清单；中断后下次 `open`
//! 在加载 Store 前按清单回滚未提交事务或清理已提交事务的备份。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::episode::{Episode, EpisodeRequest};
use crate::error::{MemoryError, Result};
use crate::graph::{Concept, ConceptRequest, Relation, RelationRequest};
use crate::knowledge::{RememberRequest, RememberResult};
use crate::util;

const BATCH_TX_ROOT: &str = ".agfm-batch-tx";
const BATCH_TX_FORMAT: &str = "agfm-batch-transaction";
/// v2 起额外备份 `graph/`；v1 的待恢复事务仍按旧的两个目标处理。
const BATCH_TX_VERSION: u32 = 2;
const BATCH_TARGETS: [&str; 3] = ["knowledge", "episodes", "graph"];
const LEGACY_BATCH_TARGETS: [&str; 2] = ["knowledge", "episodes"];

/// 一条批量操作；批内按输入顺序执行，执行成功的结果按同一顺序返回。
#[derive(Debug, Clone)]
// 公开变体可以被构造与模式匹配；为消除 MSRV Clippy 提示而装箱会破坏 API。
#[allow(clippy::large_enum_variant)]
pub enum BatchWrite {
    /// 走核心冲突闸门与配额的知识写入。
    Remember(RememberRequest),
    /// 走核心因果校验与配额的 Episode 记录。
    RecordEpisode(EpisodeRequest),
    /// 按 doc_id 删除一条知识；不存在是成功的 `removed: false`，损坏 / 受保护路径等错误会回滚整批。
    RemoveKnowledge {
        /// 要删除的知识 ID。
        doc_id: String,
    },
    /// 按 episode_id 硬删除一条 Episode；不存在是成功的 `removed: false`。
    RemoveEpisode {
        /// 要删除的事件 ID。
        episode_id: String,
    },
    /// 创建或替换一个概念；批内按顺序生效，之后的关系操作可见此前同批新增的概念。
    UpsertConcept(ConceptRequest),
    /// 新增或更新一条关系（`RelationRequest` 的端点必须在同一命名空间）。
    Relate(RelationRequest),
    /// 删除一个概念并级联其关系；不存在是成功的 `removed: false`。
    RemoveConcept {
        /// 要删除的概念 ID。
        concept_id: String,
    },
    /// 按 relation_id 删除一条关系；不存在是成功的 `removed: false`。
    Unrelate {
        /// 要删除的关系 ID。
        relation_id: String,
    },
}

impl From<RememberRequest> for BatchWrite {
    fn from(request: RememberRequest) -> Self {
        Self::Remember(request)
    }
}

impl From<EpisodeRequest> for BatchWrite {
    fn from(request: EpisodeRequest) -> Self {
        Self::RecordEpisode(request)
    }
}

/// 批内一条成功结果。
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
// 公开结果变体保留原字段形状；装箱是破坏性 API 变更，不能只为降低枚举体积而做。
#[allow(clippy::large_enum_variant)]
pub enum BatchOutcome {
    /// 知识写入结果（含 `needs_confirmation` / `unchanged` 等业务状态）。
    Remembered {
        /// 核心写入结果。
        result: RememberResult,
    },
    /// 已记录的事件。
    EpisodeRecorded {
        /// 新事件。
        episode: Episode,
    },
    /// 知识删除结果。
    KnowledgeRemoved {
        /// 请求删除的知识 ID。
        doc_id: String,
        /// 是否确实删除了已加载知识；不存在 / 未加载时为 `false`。
        removed: bool,
    },
    /// Episode 删除结果。
    EpisodeRemoved {
        /// 请求删除的事件 ID。
        episode_id: String,
        /// 是否确实删除了已加载事件或磁盘文件；都不存在时为 `false`。
        removed: bool,
    },
    /// 概念已创建或替换。
    ConceptUpserted {
        /// 写入后的概念。
        concept: Concept,
    },
    /// 关系已新增或更新。
    RelationRelated {
        /// 写入后的关系。
        relation: Relation,
    },
    /// 概念删除结果（含级联删除的关系）。
    ConceptRemoved {
        /// 请求删除的概念 ID。
        concept_id: String,
        /// 是否确实删除了已加载概念；不存在时为 `false`。
        removed: bool,
    },
    /// 关系删除结果。
    RelationUnrelated {
        /// 请求删除的关系 ID。
        relation_id: String,
        /// 是否确实删除了已加载关系；不存在时为 `false`。
        removed: bool,
    },
}

/// `MemoryHub::write_batch` 的成功报告；只有整批提交后才返回。
#[derive(Debug, Clone, Default, Serialize)]
pub struct BatchReport {
    /// 与输入顺序一致的成功结果。
    pub outcomes: Vec<BatchOutcome>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum BatchTxState {
    Preparing,
    Committed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BatchTxManifest {
    format: String,
    version: u32,
    state: BatchTxState,
    created_at: String,
    /// 与对应版本的批目标对齐：批前每个目标是否存在（v1：knowledge / episodes；v2：再加 graph）。
    had_original: Vec<bool>,
}

/// 一个已把批前业务文件复制到备份、尚未提交的批量事务。
pub(crate) struct BatchTransaction {
    tx_dir: PathBuf,
    manifest_path: PathBuf,
    manifest: BatchTxManifest,
}

impl BatchTransaction {
    /// 复制批前 `knowledge/`、`episodes/` 与 `graph/` 并写入 `preparing` 清单。
    ///
    /// 清单写入前不会改 live 数据；复制或清单写入失败会清理事务目录并原样返回错误。
    pub(crate) fn prepare(workspace: &Path) -> Result<Self> {
        let root = workspace.join(BATCH_TX_ROOT);
        fs::create_dir_all(&root)?;
        let tx_dir = loop {
            let candidate = root.join(util::unique_hex(16));
            if !candidate.try_exists()? {
                break candidate;
            }
        };
        fs::create_dir_all(tx_dir.join("backup"))?;
        let result = (|| -> Result<Self> {
            let mut had_original = Vec::with_capacity(BATCH_TARGETS.len());
            for target in BATCH_TARGETS {
                let source = workspace.join(target);
                match fs::symlink_metadata(&source) {
                    Ok(_) => {
                        had_original.push(true);
                        copy_tree(&source, &tx_dir.join("backup").join(target))?;
                    }
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {
                        had_original.push(false);
                    }
                    Err(err) => return Err(err.into()),
                }
            }
            let manifest = BatchTxManifest {
                format: BATCH_TX_FORMAT.to_string(),
                version: BATCH_TX_VERSION,
                state: BatchTxState::Preparing,
                created_at: util::now_timestamp(),
                had_original,
            };
            let manifest_path = tx_dir.join("manifest.json");
            util::write_json_atomic(&manifest_path, &manifest)?;
            Ok(Self {
                tx_dir: tx_dir.clone(),
                manifest_path,
                manifest,
            })
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&tx_dir);
            let _ = fs::remove_dir(&root);
        }
        result
    }

    /// 写 `committed` 清单；此前 live 上的所有新写入都还不能视为成功提交。
    pub(crate) fn mark_committed(&mut self) -> Result<()> {
        self.manifest.state = BatchTxState::Committed;
        util::write_json_atomic(&self.manifest_path, &self.manifest)
    }

    /// 把 live 的业务路径恢复到批前（或删除批前不存在的目标）。
    pub(crate) fn rollback(&mut self, workspace: &Path) -> Result<()> {
        rollback_tx_dir(workspace, &self.tx_dir, &self.manifest)
    }

    /// 提交后清理备份；失败时下一次 `open` 按 `committed` 清单继续清理。
    pub(crate) fn cleanup_after_commit(&self) {
        cleanup_tx_dir(&self.tx_dir);
    }
}

fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        return Err(MemoryError::Corrupt(format!(
            "{} 是符号链接；拒绝进入批量事务备份",
            source.display()
        )));
    }
    if metadata.is_dir() {
        fs::create_dir_all(destination)?;
        let mut entries: Vec<_> = fs::read_dir(source)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            copy_tree(&entry.path(), &destination.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if !metadata.is_file() {
        return Err(MemoryError::Corrupt(format!(
            "{} 不是普通文件或目录，不能进入批量事务备份",
            source.display()
        )));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = fs::read(source)?;
    util::write_atomic(destination, &bytes)?;
    Ok(())
}

fn remove_path(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

fn cleanup_tx_dir(tx_dir: &Path) {
    let _ = fs::remove_dir_all(tx_dir);
    if let Some(root) = tx_dir.parent() {
        let _ = fs::remove_dir(root);
    }
}

fn rollback_tx_dir(workspace: &Path, tx_dir: &Path, manifest: &BatchTxManifest) -> Result<()> {
    let targets = targets_for(manifest.version).ok_or_else(|| {
        MemoryError::Corrupt(format!(
            "批量事务 {} 的版本 {} 不受支持",
            tx_dir.display(),
            manifest.version
        ))
    })?;
    let mut first_error: Option<io::Error> = None;
    let backup = tx_dir.join("backup");
    for (index, target) in targets.iter().enumerate() {
        let live = workspace.join(target);
        let saved = backup.join(target);
        let result = if manifest.had_original[index] {
            match fs::symlink_metadata(&saved) {
                Ok(_) => remove_path(&live).and_then(|()| {
                    if let Some(parent) = live.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::rename(&saved, &live)
                }),
                // 上一次恢复已经把这个备份移回 live；再次打开时保持它。
                Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(err),
            }
        } else {
            remove_path(&live)
        };
        if let Err(err) = result {
            if first_error.is_none() {
                first_error = Some(err);
            }
        }
    }
    if let Some(err) = first_error {
        return Err(MemoryError::Io(err));
    }
    // 数据已恢复；事务目录清理失败必须报告，否则调用方可能继续写入并
    // 让下一次恢复误删这些新写入。调用方会把该失败升级为 poisoned。
    remove_path(tx_dir)?;
    if let Some(root) = tx_dir.parent() {
        let _ = fs::remove_dir(root);
    }
    Ok(())
}

/// 打开 workspace 时在加载 Store 前恢复中断的批量操作事务。
///
/// `preparing`：恢复批前 `knowledge/`、`episodes/` 与 `graph/`；`committed`：保留批次结果，只清理备份。
/// 没有清单的目录只可能是备份尚未完成（live 尚未被修改）留下的空壳，可安全清理。
pub(crate) fn recover_batch_transactions(workspace: &Path) -> Result<()> {
    let root = workspace.join(BATCH_TX_ROOT);
    let entries = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    let mut dirs = Vec::new();
    for entry in entries {
        let entry = entry?;
        // 类型查询失败不能当成“不是目录”跳过，否则可能留下延迟回滚的 preparing 事务。
        if entry.file_type()?.is_dir() {
            dirs.push(entry.path());
        }
    }
    dirs.sort();
    for tx_dir in dirs {
        let manifest_path = tx_dir.join("manifest.json");
        let bytes = match fs::read(&manifest_path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                remove_path(&tx_dir)?;
                continue;
            }
            Err(err) => return Err(err.into()),
        };
        let manifest: BatchTxManifest = serde_json::from_slice(&bytes).map_err(|err| {
            MemoryError::Corrupt(format!(
                "解析批量事务 {} 失败: {err}",
                manifest_path.display()
            ))
        })?;
        let targets = targets_for(manifest.version);
        if manifest.format != BATCH_TX_FORMAT
            || targets.is_none()
            || manifest.had_original.len() != targets.map_or(0, <[&str]>::len)
        {
            return Err(MemoryError::Corrupt(format!(
                "{} 不是受支持的批量操作事务",
                manifest_path.display()
            )));
        }
        match manifest.state {
            BatchTxState::Preparing => rollback_tx_dir(workspace, &tx_dir, &manifest)?,
            BatchTxState::Committed => remove_path(&tx_dir)?,
        }
    }
    let _ = fs::remove_dir(&root);
    Ok(())
}

/// 事务版本对应的恢复 / 清理目标；v1 没有 graph 备份，不能拿 v2 的三项目标去恢复它。
fn targets_for(version: u32) -> Option<&'static [&'static str]> {
    match version {
        1 => Some(&LEGACY_BATCH_TARGETS),
        BATCH_TX_VERSION => Some(&BATCH_TARGETS),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(root: &Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn preparing_batch_recovers_old_files_and_removes_new_ones() {
        let dir = tempfile::tempdir().unwrap();
        write_file(dir.path(), "knowledge/old.json", b"old knowledge");
        write_file(dir.path(), "episodes/old.json", b"old episode");
        write_file(dir.path(), "graph/graph.json", b"old graph");
        let transaction = BatchTransaction::prepare(dir.path()).unwrap();

        // 模拟批内已经写入部分新文件、然后在提交前进程退出。
        write_file(dir.path(), "knowledge/old.json", b"new knowledge");
        write_file(dir.path(), "episodes/extra.json", b"partial episode");
        write_file(dir.path(), "graph/graph.json", b"new graph");
        drop(transaction);
        recover_batch_transactions(dir.path()).unwrap();

        assert_eq!(
            fs::read(dir.path().join("knowledge/old.json")).unwrap(),
            b"old knowledge"
        );
        assert_eq!(
            fs::read(dir.path().join("episodes/old.json")).unwrap(),
            b"old episode"
        );
        assert!(!dir.path().join("episodes/extra.json").exists());
        assert_eq!(
            fs::read(dir.path().join("graph/graph.json")).unwrap(),
            b"old graph"
        );
        assert!(!dir.path().join(BATCH_TX_ROOT).exists());
    }

    #[test]
    fn committed_batch_keeps_new_files_and_cleans_backups() {
        let dir = tempfile::tempdir().unwrap();
        write_file(dir.path(), "knowledge/old.json", b"old knowledge");
        let mut transaction = BatchTransaction::prepare(dir.path()).unwrap();
        write_file(dir.path(), "knowledge/old.json", b"new knowledge");
        write_file(dir.path(), "episodes/new.json", b"new episode");
        transaction.mark_committed().unwrap();
        drop(transaction);
        recover_batch_transactions(dir.path()).unwrap();

        assert_eq!(
            fs::read(dir.path().join("knowledge/old.json")).unwrap(),
            b"new knowledge"
        );
        assert_eq!(
            fs::read(dir.path().join("episodes/new.json")).unwrap(),
            b"new episode"
        );
        assert!(!dir.path().join(BATCH_TX_ROOT).exists());
    }

    #[test]
    fn legacy_v1_batch_recovery_still_uses_two_targets_and_keeps_graph() {
        let dir = tempfile::tempdir().unwrap();
        let tx = dir.path().join(BATCH_TX_ROOT).join("legacy");
        write_file(
            &tx,
            "manifest.json",
            br#"{"format":"agfm-batch-transaction","version":1,"state":"preparing","created_at":"legacy","had_original":[true,false]}"#,
        );
        write_file(&tx, "backup/knowledge/old.json", b"old knowledge");
        write_file(dir.path(), "knowledge/old.json", b"new knowledge");
        write_file(dir.path(), "episodes/extra.json", b"partial episode");
        write_file(dir.path(), "graph/graph.json", b"current graph");

        recover_batch_transactions(dir.path()).unwrap();
        assert_eq!(
            fs::read(dir.path().join("knowledge/old.json")).unwrap(),
            b"old knowledge"
        );
        assert!(!dir.path().join("episodes/extra.json").exists());
        assert_eq!(
            fs::read(dir.path().join("graph/graph.json")).unwrap(),
            b"current graph"
        );
        assert!(!dir.path().join(BATCH_TX_ROOT).exists());
    }
}
