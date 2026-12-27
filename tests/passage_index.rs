use std::fs;
use std::path::{Path, PathBuf};

use agfm_core::{
    Config, MemoryError, MemoryHub, PassageIndexReport, RememberRequest, SearchMode, SearchOptions,
};

fn remember(hub: &mut MemoryHub, doc_id: &str, text: &str) {
    hub.remember(
        RememberRequest::new(text, "notes")
            .doc_id(doc_id)
            .confirm(true),
    )
    .unwrap();
}

fn knowledge_dir(workspace: &Path) -> PathBuf {
    workspace.join("knowledge")
}

fn cache_dir(workspace: &Path) -> PathBuf {
    knowledge_dir(workspace).join(".agfm-passage-index")
}

fn cache_files(workspace: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(cache_dir(workspace)) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    paths
}

fn find_knowledge_file(workspace: &Path, doc_id: &str) -> PathBuf {
    for entry in fs::read_dir(knowledge_dir(workspace)).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() {
            continue;
        }
        let value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        if value["doc_id"] == doc_id {
            return path;
        }
    }
    panic!("knowledge doc {doc_id} not found");
}

fn find_cache_file(workspace: &Path, doc_id: &str) -> PathBuf {
    for path in cache_files(workspace) {
        let value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        if value["doc_id"] == doc_id {
            return path;
        }
    }
    panic!("passage index for {doc_id} not found");
}

#[test]
fn persistent_passage_index_is_explicit_reused_repaired_and_cleaned() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    remember(&mut hub, "a", "alpha beta gamma alpha");
    remember(&mut hub, "b", "beta delta epsilon");
    let options = SearchOptions::default().mode(SearchMode::Bm25).top_k(10);
    let baseline = hub.search_passages("alpha", &options, 6, 2).unwrap();
    assert!(!baseline.is_empty());
    // 普通检索只使用内存窗口索引，不产生持久化文件。
    assert!(!cache_dir(dir.path()).exists());

    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!(
        report,
        PassageIndexReport {
            passage_chars: 6,
            overlap_chars: 2,
            documents: 2,
            built: 2,
            reused: 0,
        }
    );
    assert_eq!(cache_files(dir.path()).len(), 2);
    assert_eq!(
        hub.search_passages("alpha", &options, 6, 2).unwrap(),
        baseline
    );
    drop(hub);

    // 新进程 / 新 Hub：首次 passage 查询可直接复用已校验的磁盘词频，结果不变；显式再构建全部复用。
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    assert_eq!(
        hub.search_passages("alpha", &options, 6, 2).unwrap(),
        baseline
    );
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (2, 0, 2));
    drop(hub);

    // 绕过 API 改正文：旧索引的正文 SHA-256 不符，必须被忽略并回退到当前正文的内存索引。
    let doc_path = find_knowledge_file(dir.path(), "a");
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(&doc_path).unwrap()).unwrap();
    value["text"] = serde_json::json!("omega theta omega");
    fs::write(&doc_path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    let current = hub.search_passages("omega", &options, 6, 2).unwrap();
    assert!(!current.is_empty());
    assert!(current.iter().all(|hit| hit.doc_id == "a"));
    assert!(hub
        .search_passages("alpha", &options, 6, 2)
        .unwrap()
        .is_empty());
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!(
        (report.documents, report.built, report.reused),
        (2, 1, 1),
        "a 的正文指纹已变需重建，b 的有效索引应复用"
    );
    drop(hub);

    // 损坏缓存不破坏检索：忽略坏文件、按正文在内存重建；显式重建修复，随后又可复用。
    let bad_cache = find_cache_file(dir.path(), "b");
    fs::write(&bad_cache, b"not a passage index").unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    let hits = hub.search_passages("beta", &options, 6, 2).unwrap();
    assert!(hits.iter().any(|hit| hit.doc_id == "b"));
    assert_eq!(fs::read(&bad_cache).unwrap(), b"not a passage index");
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (2, 1, 1));
    drop(hub);
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (2, 0, 2));

    // 删除文档清理它的派生文件；清空知识也会删掉隐藏缓存目录。
    assert!(hub.remove_knowledge("b").unwrap());
    assert_eq!(cache_files(dir.path()).len(), 1);
    assert!(!hub.remove_knowledge("b").unwrap());
    // 走正常确认覆盖改正文也会立刻删旧派生文件；随后的检索只读，不自动把它写回来。
    hub.remember(
        RememberRequest::new("sigma tau sigma", "notes")
            .doc_id("a")
            .confirm(true),
    )
    .unwrap();
    assert!(cache_files(dir.path()).is_empty());
    assert!(!hub
        .search_passages("sigma", &options, 6, 2)
        .unwrap()
        .is_empty());
    assert!(cache_files(dir.path()).is_empty());
    hub.clear_all().unwrap();
    assert!(!cache_dir(dir.path()).exists());
}

#[test]
fn passage_index_build_is_gated_but_search_does_not_write_under_admission() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    remember(&mut hub, "a", "alpha beta gamma alpha");
    drop(hub);

    // 高水位以上仍可读，普通 passage 查询不写缓存；显式预构建按增长性操作被拒且不创建目录。
    let mut limited =
        MemoryHub::with_config(Config::new(dir.path()).with_workspace_admission_bytes(1)).unwrap();
    let options = SearchOptions::default().mode(SearchMode::Bm25);
    assert!(!limited
        .search_passages("alpha", &options, 6, 2)
        .unwrap()
        .is_empty());
    assert!(matches!(
        limited.build_passage_index(6, 2),
        Err(MemoryError::QuotaExceeded(_))
    ));
    assert!(!cache_dir(dir.path()).exists());
    drop(limited);

    let mut hub = MemoryHub::open(dir.path()).unwrap();
    assert!(matches!(
        hub.build_passage_index(6, 6),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(matches!(
        hub.build_passage_index(0, 0),
        Err(MemoryError::InvalidInput(_))
    ));
    assert!(!cache_dir(dir.path()).exists());
    assert_eq!(hub.build_passage_index(6, 2).unwrap().built, 1);
    assert_eq!(cache_files(dir.path()).len(), 1);
}
