use std::fs;
use std::path::Path;

use agfm_core::{
    diagnose_workspace, EpisodeRequest, LifecycleStatus, MemoryHub, RememberRequest, SCHEMA_VERSION,
};
use serde_json::{json, Value};

fn remove_dir_if_present(path: &Path) {
    if path.exists() {
        fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn legacy_schema_3_4_6_shapes_gain_later_defaults_without_losing_existing_data() {
    for schema in [3_u64, 4, 6] {
        let dir = tempfile::tempdir().unwrap();
        let doc_id;
        {
            let mut hub = MemoryHub::open(dir.path()).unwrap();
            let mut request =
                RememberRequest::new("历史版本写入的知识", "lore").doc_id("legacy_doc");
            if schema >= 5 {
                request = request.concept("legacy_concept");
            }
            doc_id = hub.remember(request).unwrap().doc.unwrap().doc_id;
            if schema >= 4 {
                hub.record_episode(
                    EpisodeRequest::new(10, "历史版本记录的事件").episode_id("legacy_episode"),
                )
                .unwrap();
            }
            hub.close().unwrap();
        }

        // These layers did not exist yet in the respective schema. Remove their current
        // directories so loading cannot accidentally pass by reading today's empty layout.
        match schema {
            3 => {
                remove_dir_if_present(&dir.path().join("episodes"));
                remove_dir_if_present(&dir.path().join("graph"));
                remove_dir_if_present(&dir.path().join("checkpoints"));
            }
            4 => {
                remove_dir_if_present(&dir.path().join("graph"));
                remove_dir_if_present(&dir.path().join("checkpoints"));
            }
            6 => {}
            _ => unreachable!(),
        }

        let meta_path = dir.path().join("meta.json");
        let mut meta: Value = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();
        meta["schema_version"] = json!(schema);
        fs::write(&meta_path, serde_json::to_vec_pretty(&meta).unwrap()).unwrap();

        let knowledge_path = fs::read_dir(dir.path().join("knowledge"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .unwrap();
        let mut doc: Value = serde_json::from_slice(&fs::read(&knowledge_path).unwrap()).unwrap();
        let object = doc.as_object_mut().unwrap();
        // Schema 7 adds optional claim fields. Earlier data is ordinary timeless knowledge.
        for field in ["claim_key", "valid_from", "valid_until", "supersedes"] {
            object.remove(field);
            assert!(!object.contains_key(field), "fixture must omit {field}");
        }
        if schema < 5 {
            object.remove("concepts");
            assert!(!object.contains_key("concepts"));
        }
        fs::write(&knowledge_path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();

        let mut hub = MemoryHub::open(dir.path()).unwrap();
        let loaded = hub.get_knowledge(&doc_id).unwrap();
        assert_eq!(loaded.namespace, "default", "schema={schema}");
        assert_eq!(loaded.status, LifecycleStatus::Active, "schema={schema}");
        assert_eq!(loaded.text, "历史版本写入的知识", "schema={schema}");
        assert_eq!(
            loaded.concepts.len(),
            usize::from(schema >= 5),
            "schema={schema}"
        );
        assert_eq!(loaded.claim_key, None, "schema={schema}");
        assert_eq!(loaded.valid_from, None, "schema={schema}");
        assert_eq!(loaded.valid_until, None, "schema={schema}");
        assert_eq!(loaded.supersedes, None, "schema={schema}");
        assert_eq!(
            hub.get_episode("legacy_episode").is_some(),
            schema >= 4,
            "schema={schema}"
        );
        assert!(
            hub.remember(RememberRequest::new("升级后可继续写", "lore").doc_id("after_upgrade"))
                .unwrap()
                .doc
                .is_some(),
            "schema={schema}"
        );
        drop(hub);

        let upgraded: Value = serde_json::from_slice(&fs::read(&meta_path).unwrap()).unwrap();
        assert_eq!(
            upgraded["schema_version"],
            json!(SCHEMA_VERSION),
            "schema={schema}"
        );
        // Reopening the upgraded workspace must retain both the legacy and new records.
        let reopened = MemoryHub::open(dir.path()).unwrap();
        assert!(
            reopened.get_knowledge("legacy_doc").is_some(),
            "schema={schema}"
        );
        assert!(
            reopened.get_knowledge("after_upgrade").is_some(),
            "schema={schema}"
        );
        drop(reopened);
        let report = diagnose_workspace(dir.path());
        assert!(
            report.healthy,
            "schema={schema}, issues={:?}",
            report.issues
        );
    }
}
