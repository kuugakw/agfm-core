//! 定向硬擦除与残留报告（0.11.0）。
//!
//! `MemoryHub::erase_knowledge` 清除活知识文档、其它文档对它的证据引用，以及包含它的
//! 快照 / 全量检查点副本。隐私优先的保护性策略还会在标识命中时整类清除 staging、archival、
//! 访问审计、上下文、Episode、图和 workflow 记录，并由 [`ErasureReport`] 逐项报告。
//! 擦除末尾扫描 workspace 常规文件，未命中范围之外的备份 / 导出 / 系统日志不在保证内。

use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// 一次定向硬擦除的结果。重复调用是安全的；`doc_removed` 表示本次之前是否存在。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErasureReport {
    /// 被擦除的知识文档 ID。
    pub doc_id: String,
    /// 本次是否删除了活知识文件。
    pub doc_removed: bool,
    /// 从其它知识证据链中移除的、引用该 ID 的证据条数。
    pub evidence_references_scrubbed: usize,
    /// 从后续版本 / 其它知识中清空的、指向被擦除版本的 `supersedes` 引用条数。
    pub supersedes_references_cleared: usize,
    /// 因包含目标标识而整批清除的 staging 临时流水文件数。
    pub staging_files_cleared: usize,
    /// 因包含目标标识而整批清除的 archival 归档文件数。
    pub archival_files_cleared: usize,
    /// 因自由文本含目标标识而整份删除的访问审计事件数。
    pub access_audit_events_cleared: usize,
    /// 因目标标识出现在上下文持久化文件而清空的上下文条目数。
    pub context_entries_cleared: usize,
    /// Episode 历史含目标标识时是否保护性清空全部 Episode；`false` 表示未触发。
    pub episodes_history_cleared: bool,
    /// 清空 Episode 时一并脱去的知识证据引用条数。
    pub episode_evidence_references_scrubbed: usize,
    /// 图历史含目标标识时是否保护性清空全部概念 / 关系；`false` 表示未触发。
    pub graph_history_cleared: bool,
    /// 因含目标标识而清除的决策审查文件数。
    pub review_files_cleared: usize,
    /// 因含目标标识而清除的行为文件数。
    pub behavior_files_cleared: usize,
    /// 因包含该 ID 的副本而被整份删除的快照 ID。
    pub snapshots_deleted: Vec<String>,
    /// 是否清空了全量检查点历史（任一检查点含目标时采取的保护性策略）。
    pub checkpoint_history_cleared: bool,
    /// 清空前存在的检查点 ID；没有清空则为空。
    pub checkpoints_deleted: Vec<String>,
    /// 擦除后仍包含目标标识的 workspace 常规文件或目录相对路径；名称命中目录或文件也会报告，健康完成时应为空。
    pub residual_files: Vec<String>,
    /// 擦除后的进程内复核：活知识、证据引用、staging / archival / 访问审计、快照与检查点副本均未再发现目标 ID。
    pub verified_clean: bool,
}

/// 扫描 workspace 常规文件中仍含目标标识的路径（相对路径、正斜杠）。
/// 锁文件被当前进程独占，不读取；其内容为空且承载锁状态，不是记忆副本。
pub(crate) fn residual_files(workspace: &Path, identifier: &str) -> std::io::Result<Vec<String>> {
    fn walk(
        root: &Path,
        dir: &Path,
        identifier: &str,
        out: &mut Vec<String>,
    ) -> std::io::Result<()> {
        let entries = match std::fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err),
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let name_hit = text_contains_identifier(&name, identifier);
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if name_hit {
                    let relative = path.strip_prefix(root).unwrap_or(&path);
                    out.push(relative.to_string_lossy().replace('\\', "/"));
                }
                walk(root, &path, identifier, out)?;
            } else if kind.is_file()
                && entry.file_name() != ".agfm.lock"
                && (name_hit || file_contains_identifier(&path, identifier)?)
            {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(workspace, workspace, identifier, &mut out)?;
    out.sort();
    Ok(out)
}

pub(crate) fn file_contains_identifier(path: &Path, identifier: &str) -> std::io::Result<bool> {
    reader_contains_identifier(std::fs::File::open(path)?, identifier)
}

fn text_contains_identifier(text: &str, identifier: &str) -> bool {
    let quote = serde_json::to_string(identifier).unwrap_or_default();
    let escaped = quote
        .get(1..quote.len().saturating_sub(1))
        .unwrap_or_default();
    text.contains(identifier) || text.contains(escaped)
}

const SCAN_CHUNK_BYTES: usize = 64 * 1024;

/// KMP state for one byte pattern; only O(pattern length) memory is retained
/// while a potentially multi-gigabyte file is consumed one chunk at a time.
struct ByteNeedle {
    pattern: Vec<u8>,
    failure: Vec<usize>,
    matched: usize,
}

impl ByteNeedle {
    fn new(pattern: &[u8]) -> Self {
        let mut failure = vec![0usize; pattern.len()];
        for index in 1..pattern.len() {
            let mut prefix = failure[index - 1];
            while prefix > 0 && pattern[index] != pattern[prefix] {
                prefix = failure[prefix - 1];
            }
            if pattern[index] == pattern[prefix] {
                prefix += 1;
            }
            failure[index] = prefix;
        }
        Self {
            pattern: pattern.to_vec(),
            failure,
            matched: 0,
        }
    }

    fn feed(&mut self, bytes: &[u8]) -> bool {
        for &byte in bytes {
            while self.matched > 0 && self.pattern[self.matched] != byte {
                self.matched = self.failure[self.matched - 1];
            }
            if self.pattern[self.matched] == byte {
                self.matched += 1;
                if self.matched == self.pattern.len() {
                    return true;
                }
            }
        }
        false
    }
}

/// Stream either the literal UTF-8 identifier or its JSON-string-escaped form.
/// Match state crosses read boundaries, so chunking cannot hide an identifier.
fn reader_contains_identifier<R: Read>(mut reader: R, identifier: &str) -> std::io::Result<bool> {
    if identifier.is_empty() {
        return Ok(true);
    }
    let quote = serde_json::to_string(identifier).unwrap_or_default();
    let escaped = quote
        .get(1..quote.len().saturating_sub(1))
        .unwrap_or_default();
    let raw = identifier.as_bytes();
    let mut needles = vec![ByteNeedle::new(raw)];
    if !escaped.is_empty() && escaped.as_bytes() != raw {
        needles.push(ByteNeedle::new(escaped.as_bytes()));
    }
    let mut buffer = vec![0u8; SCAN_CHUNK_BYTES];
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if count == 0 {
            return Ok(false);
        }
        if needles
            .iter_mut()
            .any(|needle| needle.feed(&buffer[..count]))
        {
            return Ok(true);
        }
    }
}

pub(crate) fn dir_contains_identifier(dir: &Path, identifier: &str) -> std::io::Result<bool> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if text_contains_identifier(&entry.file_name().to_string_lossy(), identifier) {
            return Ok(true);
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if dir_contains_identifier(&path, identifier)? {
                return Ok(true);
            }
        } else if kind.is_file() && file_contains_identifier(&path, identifier)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Chunks<'a> {
        bytes: &'a [u8],
        width: usize,
    }

    impl Read for Chunks<'_> {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            let count = self.width.min(self.bytes.len()).min(output.len());
            output[..count].copy_from_slice(&self.bytes[..count]);
            self.bytes = &self.bytes[count..];
            Ok(count)
        }
    }

    fn assert_all_chunkings(content: &[u8], identifier: &str, expected: bool) {
        assert_eq!(
            reader_contains_identifier(Cursor::new(content), identifier).unwrap(),
            expected
        );
        for width in [1, 2, 3, 7, 31, 127] {
            let chunks = Chunks {
                bytes: content,
                width,
            };
            assert_eq!(
                reader_contains_identifier(chunks, identifier).unwrap(),
                expected,
                "chunk width {width}"
            );
        }
    }

    #[test]
    fn identifier_scan_matches_raw_and_json_escaped_forms_across_any_chunk_boundary() {
        let identifier = "秘密-\"quoted\"-\\path-\u{0007}-end";
        let raw = format!("prefix {identifier} suffix");
        assert_all_chunkings(raw.as_bytes(), identifier, true);

        let rendered = serde_json::to_string(identifier).unwrap();
        let json = format!("{{\"doc_id\":{rendered},\"other\":1}}");
        assert!(
            !json.contains(identifier),
            "escaped form must differ from raw"
        );
        assert_all_chunkings(json.as_bytes(), identifier, true);

        let unrelated = "prefix 秘密-\\\"quoted\\\"-\\\\path-\\u0007-en suffix";
        assert_all_chunkings(unrelated.as_bytes(), identifier, false);
        assert!(reader_contains_identifier(Cursor::new(b"anything"), "").unwrap());
        assert!(reader_contains_identifier(Cursor::new(Vec::<u8>::new()), "").unwrap());
    }

    #[test]
    fn file_identifier_scan_crosses_its_64k_buffer_boundary_and_ignores_large_unrelated_files() {
        let directory = tempfile::tempdir().unwrap();
        let identifier = "边界-\"quoted\"-\\identifier";
        let rendered = serde_json::to_string(identifier).unwrap();
        let escaped_body = rendered
            .get(1..rendered.len().saturating_sub(1))
            .unwrap()
            .as_bytes();

        let path = directory.path().join("large-match.json");
        let mut matching = vec![b'x'; SCAN_CHUNK_BYTES - escaped_body.len() / 2];
        matching.extend_from_slice(escaped_body);
        matching.extend_from_slice(&vec![b'y'; SCAN_CHUNK_BYTES + 17]);
        std::fs::write(&path, &matching).unwrap();
        assert!(file_contains_identifier(&path, identifier).unwrap());

        let unrelated_path = directory.path().join("large-unrelated.bin");
        let unrelated = vec![b'z'; SCAN_CHUNK_BYTES * 2 + 123];
        std::fs::write(&unrelated_path, unrelated).unwrap();
        assert!(!file_contains_identifier(&unrelated_path, identifier).unwrap());
    }
}
