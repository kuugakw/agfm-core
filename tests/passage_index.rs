use std::fs;
use std::path::{Path, PathBuf};

use agfm_core::{
    BatchWrite, Config, MemoryError, MemoryHub, PassageIndexReport, RememberRequest, SearchMode,
    SearchOptions,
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
        .filter(|path| {
            path.is_file() && path.file_name().is_some_and(|name| name != "manifest.json")
        })
        .collect();
    paths.sort();
    paths
}

fn manifest_path(workspace: &Path) -> PathBuf {
    cache_dir(workspace).join("manifest.json")
}

fn cached_doc_ids(workspace: &Path) -> Vec<String> {
    let mut ids: Vec<String> = cache_files(workspace)
        .into_iter()
        .map(|path| {
            let value: serde_json::Value =
                serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            value["doc_id"].as_str().unwrap().to_string()
        })
        .collect();
    ids.sort();
    ids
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
    assert!(manifest_path(dir.path()).exists());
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
    // 已激活清单后，正常确认覆盖改正文会原子刷新单篇派生文件；检索只读加载新文件，不再改写它。
    hub.remember(
        RememberRequest::new("sigma tau sigma", "notes")
            .doc_id("a")
            .confirm(true),
    )
    .unwrap();
    assert_eq!(cache_files(dir.path()).len(), 1);
    assert!(!hub
        .search_passages("sigma", &options, 6, 2)
        .unwrap()
        .is_empty());
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (1, 0, 1));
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

#[test]
fn activated_passage_index_follows_mutations_and_rolls_back_with_batch() {
    let dir = tempfile::tempdir().unwrap();
    let mut hub = MemoryHub::open(dir.path()).unwrap();
    remember(&mut hub, "a", "alpha beta gamma alpha");
    remember(&mut hub, "b", "beta delta epsilon");
    assert_eq!(hub.build_passage_index(6, 2).unwrap().built, 2);
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(manifest_path(dir.path())).unwrap()).unwrap();
    assert_eq!(manifest["format"], "agfm-passage-index-manifest");
    assert_eq!(manifest["version"], 1);
    assert_eq!(manifest["passage_chars"], 6);
    assert_eq!(manifest["overlap_chars"], 2);

    // 新增文档自动按清单参数写索引；显式再构建全部复用，证明无需手工补建新文档。
    remember(&mut hub, "c", "omega sigma omega");
    assert_eq!(cached_doc_ids(dir.path()), vec!["a", "b", "c"]);
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (3, 0, 3));

    // 正文改写自动替换旧词频；再次构建仍全部有效。仅元数据变化的确认不重写同一正文的缓存。
    hub.remember(
        RememberRequest::new("alpha changed delta", "notes")
            .doc_id("a")
            .confirm(true),
    )
    .unwrap();
    assert_eq!(cached_doc_ids(dir.path()), vec!["a", "b", "c"]);
    let b_bytes = fs::read(find_cache_file(dir.path(), "b")).unwrap();
    hub.confirm_knowledge("b").unwrap();
    assert_eq!(fs::read(find_cache_file(dir.path(), "b")).unwrap(), b_bytes);
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (3, 0, 3));

    // 批内先成功新增（会触发自动索引），后项失败：整个 knowledge 目录回滚，缓存不能留下幽灵 d。
    let error = hub
        .write_batch(vec![
            BatchWrite::Remember(RememberRequest::new("zeta eta", "notes").doc_id("d")),
            BatchWrite::Remember(RememberRequest::new("", "notes").doc_id("invalid")),
        ])
        .unwrap_err();
    assert!(matches!(error, MemoryError::InvalidInput(_)), "{error:?}");
    assert!(hub.get_knowledge("d").is_none());
    assert_eq!(cached_doc_ids(dir.path()), vec!["a", "b", "c"]);
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (3, 0, 3));

    // 清单损坏只关闭自动维护，不影响知识写入和只读检索；显式重建修复并重新激活。
    fs::write(manifest_path(dir.path()), b"{broken manifest").unwrap();
    remember(&mut hub, "e", "theta iota theta");
    assert_eq!(cached_doc_ids(dir.path()), vec!["a", "b", "c"]);
    assert!(hub
        .search_passages(
            "theta",
            &SearchOptions::default().mode(SearchMode::Bm25),
            6,
            2,
        )
        .unwrap()
        .iter()
        .any(|hit| hit.doc_id == "e"));
    let report = hub.build_passage_index(6, 2).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (4, 1, 3));
    assert_eq!(cached_doc_ids(dir.path()), vec!["a", "b", "c", "e"]);

    // 删除清理对应件；显式换参数会改清单并重写全部，之后新增文档跟新参数。
    assert!(hub.remove_knowledge("c").unwrap());
    assert_eq!(cached_doc_ids(dir.path()), vec!["a", "b", "e"]);
    let report = hub.build_passage_index(8, 3).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (3, 3, 0));
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(manifest_path(dir.path())).unwrap()).unwrap();
    assert_eq!(manifest["passage_chars"], 8);
    assert_eq!(manifest["overlap_chars"], 3);
    remember(&mut hub, "f", "kappa lambda kappa");
    assert_eq!(cached_doc_ids(dir.path()), vec!["a", "b", "e", "f"]);
    let report = hub.build_passage_index(8, 3).unwrap();
    assert_eq!((report.documents, report.built, report.reused), (4, 0, 4));
}
