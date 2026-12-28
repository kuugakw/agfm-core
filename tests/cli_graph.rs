//! CLI 端到端：概念关系图（概念 / 关系 / 多跳联想 / 知识引用 / 令牌边界）。

use std::process::{Command, Output};

use serde_json::Value;

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .env_remove("AGFM_TOKEN")
        .args(args)
        .output()
        .expect("run agfm")
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON: {err}\nstdout={}\nstderr={}",
            stdout_text(output),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[test]
fn cli_graph_concepts_relations_associate_and_knowledge_concepts() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    // 概念 upsert：别名 / 描述 / 命名空间。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "concept",
        "upsert",
        "deploy",
        "Deploy Service",
        "--alias",
        "deploy",
        "--alias",
        "发布",
        "--description",
        "ship window",
        "--namespace",
        "default",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let deploy = stdout_json(&out);
    assert_eq!(deploy["concept_id"], "deploy");
    assert_eq!(deploy["namespace"], "default");
    assert_eq!(deploy["name"], "Deploy Service");
    assert_eq!(deploy["aliases"], serde_json::json!(["deploy", "发布"]));
    assert_eq!(deploy["description"], "ship window");
    assert!(deploy["created_at"].is_string());

    let out = agfm(&[
        "-w", w, "--json", "graph", "concept", "upsert", "server", "Server",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["name"], "Server");

    let out = agfm(&["-w", w, "--json", "graph", "concept", "get", "deploy"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["name"], "Deploy Service");
    let out = agfm(&["-w", w, "--json", "graph", "concept", "list"]);
    let concepts = stdout_json(&out);
    assert_eq!(concepts.as_array().unwrap().len(), 2);
    assert_eq!(concepts[0]["concept_id"], "deploy");
    assert_eq!(concepts[1]["concept_id"], "server");

    // 关系 add：默认权重 1.0 之外显式权重 / 备注。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "relation",
        "add",
        "deploy",
        "server",
        "--kind",
        "runs_on",
        "--weight",
        "0.8",
        "--note",
        "prod path",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let relation = stdout_json(&out);
    let relation_id = relation["relation_id"].as_str().unwrap().to_string();
    assert!(relation_id.starts_with("rel_"));
    assert_eq!(relation["namespace"], "default");
    assert_eq!(relation["from"], "deploy");
    assert_eq!(relation["to"], "server");
    assert_eq!(relation["kind"], "runs_on");
    assert_eq!(relation["weight"], 0.8);
    assert_eq!(relation["note"], "prod path");

    let out = agfm(&["-w", w, "--json", "graph", "relation", "get", &relation_id]);
    assert_eq!(stdout_json(&out)["kind"], "runs_on");
    let out = agfm(&["-w", w, "--json", "graph", "relation", "list"]);
    let relations = stdout_json(&out);
    assert_eq!(relations.as_array().unwrap().len(), 1);
    assert_eq!(relations[0]["relation_id"], relation_id.as_str());

    // remember --concept 把文档接入图；add / clear 之外未传概念不改变。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "Deploy service runs on server",
        "--category",
        "ops",
        "--concept",
        "deploy",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let remembered = stdout_json(&out);
    assert_eq!(remembered["status"], "created");
    let doc_id = remembered["doc"]["doc_id"].as_str().unwrap().to_string();
    assert_eq!(remembered["doc"]["concepts"], serde_json::json!(["deploy"]));

    // 关联：概念带路径 / 分数，最终知识带命中概念。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "associate",
        "Deploy",
        "--top-k",
        "10",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let result = stdout_json(&out);
    assert_eq!(result["seed_concepts"], serde_json::json!(["deploy"]));
    let deploy_hit = result["concepts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|hit| hit["concept"]["concept_id"] == "deploy")
        .unwrap();
    assert_eq!(deploy_hit["score"], 1.0);
    assert_eq!(deploy_hit["hops"], 0);
    assert_eq!(deploy_hit["path"], serde_json::json!(["deploy"]));
    let server_hit = result["concepts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|hit| hit["concept"]["concept_id"] == "server")
        .unwrap();
    assert_eq!(server_hit["hops"], 1);
    assert_eq!(server_hit["score"], 0.4);
    assert_eq!(server_hit["path"], serde_json::json!(["deploy", "server"]));
    assert_eq!(result["knowledge"].as_array().unwrap().len(), 1);
    assert_eq!(result["knowledge"][0]["doc"]["doc_id"], doc_id.as_str());
    assert_eq!(
        result["knowledge"][0]["matched_concepts"],
        serde_json::json!(["deploy"])
    );
    assert_eq!(result["knowledge"][0]["score"], 1.0);

    // 选项：max-hops 只留种子；namespace 不匹配时无种子；min-score 剪枝。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "associate",
        "Deploy",
        "--max-hops",
        "0",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "associate",
        "Deploy",
        "--max-hops",
        "1",
        "--relation-kind",
        "runs_on",
        "--namespace",
        "default",
    ]);
    let result = stdout_json(&out);
    assert_eq!(result["concepts"].as_array().unwrap().len(), 2);
    assert_eq!(
        result["knowledge"][0]["matched_concepts"],
        serde_json::json!(["deploy"])
    );
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "associate",
        "Deploy",
        "--min-score",
        "0.9",
    ]);
    let result = stdout_json(&out);
    assert_eq!(result["concepts"].as_array().unwrap().len(), 1);
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "associate",
        "Deploy",
        "--namespace",
        "other",
    ]);
    let result = stdout_json(&out);
    assert_eq!(result["seed_concepts"].as_array().unwrap().len(), 0);

    // 归档过滤：默认不要 Archived，--include-archived 才返回。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "knowledge",
        "update",
        &doc_id,
        "--archive",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["status"], "archived");
    let out = agfm(&["-w", w, "--json", "graph", "associate", "Deploy"]);
    let result = stdout_json(&out);
    assert_eq!(result["knowledge"].as_array().unwrap().len(), 0);
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "associate",
        "Deploy",
        "--include-archived",
    ]);
    let result = stdout_json(&out);
    assert_eq!(result["knowledge"].as_array().unwrap().len(), 1);
    assert_eq!(result["knowledge"][0]["doc"]["status"], "archived");

    // knowledge update --concept 完整替换；激活后通过 server 概念（0.4 分）命中。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "knowledge",
        "update",
        &doc_id,
        "--activate",
        "--concept",
        "server",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let doc = stdout_json(&out);
    assert_eq!(doc["status"], "active");
    assert_eq!(doc["concepts"], serde_json::json!(["server"]));
    let out = agfm(&["-w", w, "--json", "graph", "associate", "Deploy"]);
    let result = stdout_json(&out);
    assert_eq!(
        result["knowledge"][0]["matched_concepts"],
        serde_json::json!(["server"])
    );
    assert_eq!(result["knowledge"][0]["score"], 0.4);

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "knowledge",
        "update",
        &doc_id,
        "--clear-concepts",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert!(stdout_json(&out).get("concepts").is_none());
    let out = agfm(&["-w", w, "--json", "graph", "associate", "Deploy"]);
    assert_eq!(stdout_json(&out)["knowledge"].as_array().unwrap().len(), 0);

    // 删除关系后只能到达种子；删除概念后 get 返回 NotFound（退出码 1）。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "relation",
        "remove",
        &relation_id,
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["deleted"], true);
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "associate",
        "Deploy",
        "--relation-kind",
        "nope",
    ]);
    assert_eq!(stdout_json(&out)["concepts"].as_array().unwrap().len(), 1);
    let out = agfm(&["-w", w, "--json", "graph", "concept", "remove", "server"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["deleted"], true);
    let out = agfm(&["-w", w, "--json", "graph", "concept", "get", "server"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);

    // 错误路径：不存在命名空间 / 自环关系 / 非法 hop_decay。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "concept",
        "upsert",
        "ghost-c",
        "Ghost",
        "--namespace",
        "ghost",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
    let out = agfm(&[
        "-w", w, "--json", "graph", "relation", "add", "deploy", "deploy", "--kind", "self",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "associate",
        "Deploy",
        "--hop-decay",
        "0",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
}

#[test]
fn cli_graph_token_access_is_namespace_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    let out = agfm(&["-w", w, "--json", "namespace", "create", "alpha"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    for (id, name, namespace, alias) in [
        (
            "alpha-deploy",
            "Alpha Deploy",
            Some("alpha"),
            Some("shared-alias"),
        ),
        ("alpha-server", "Alpha Server", Some("alpha"), None),
        (
            "default-deploy",
            "Default Deploy",
            None,
            Some("shared-alias"),
        ),
        ("default-server", "Default Server", None, None),
    ] {
        let mut args = vec!["-w", w, "--json", "graph", "concept", "upsert", id, name];
        if let Some(alias) = alias {
            args.extend(["--alias", alias]);
        }
        if let Some(namespace) = namespace {
            args.extend(["--namespace", namespace]);
        }
        let out = agfm(&args);
        assert!(out.status.success(), "{}", stdout_text(&out));
    }
    for (from, to) in [
        ("alpha-deploy", "alpha-server"),
        ("default-deploy", "default-server"),
    ] {
        let out = agfm(&[
            "-w", w, "--json", "graph", "relation", "add", from, to, "--kind", "runs_on",
            "--weight", "0.8",
        ]);
        assert!(out.status.success(), "{}", stdout_text(&out));
    }
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "alpha deploy evidence",
        "--category",
        "ops",
        "--namespace",
        "alpha",
        "--concept",
        "alpha-deploy",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let alpha_doc = stdout_json(&out)["doc"]["doc_id"]
        .as_str()
        .unwrap()
        .to_string();
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "default deploy evidence",
        "--category",
        "ops",
        "--concept",
        "default-deploy",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let default_doc = stdout_json(&out)["doc"]["doc_id"]
        .as_str()
        .unwrap()
        .to_string();

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "capability",
        "grant",
        "--label",
        "graph-reader",
        "--right",
        "read",
        "--namespace",
        "alpha",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let reader = stdout_json(&out)["token"].as_str().unwrap().to_string();

    // 受限联想：同名别名只命中 alpha 的种子 / 关系 / 知识。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &reader,
        "graph",
        "associate",
        "shared-alias",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let result = stdout_json(&out);
    assert_eq!(result["seed_concepts"], serde_json::json!(["alpha-deploy"]));
    assert!(result["concepts"]
        .as_array()
        .unwrap()
        .iter()
        .all(|hit| hit["concept"]["namespace"] == "alpha"));
    assert!(result["concepts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|hit| hit["concept"]["concept_id"] == "alpha-server"));
    assert_eq!(result["knowledge"].as_array().unwrap().len(), 1);
    assert_eq!(result["knowledge"][0]["doc"]["doc_id"], alpha_doc.as_str());
    assert!(result["knowledge"][0]["doc"]["doc_id"] != default_doc.as_str());

    let out = agfm(&[
        "-w", w, "--json", "--token", &reader, "graph", "concept", "list",
    ]);
    let concepts = stdout_json(&out);
    assert_eq!(concepts.as_array().unwrap().len(), 2);
    assert!(concepts
        .as_array()
        .unwrap()
        .iter()
        .all(|concept| concept["namespace"] == "alpha"));
    let out = agfm(&[
        "-w", w, "--json", "--token", &reader, "graph", "relation", "list",
    ]);
    let relations = stdout_json(&out);
    assert_eq!(relations.as_array().unwrap().len(), 1);
    assert_eq!(relations[0]["namespace"], "alpha");

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &reader,
        "graph",
        "concept",
        "get",
        "default-deploy",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_json(&out)["error"]
        .as_str()
        .unwrap()
        .contains("权限不足"));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &reader,
        "graph",
        "associate",
        "shared-alias",
        "--namespace",
        "default",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_json(&out)["error"]
        .as_str()
        .unwrap()
        .contains("权限不足"));

    // 只读令牌不能写图。
    for args in [
        vec![
            "-w",
            w,
            "--json",
            "--token",
            &reader,
            "graph",
            "concept",
            "upsert",
            "read-only",
            "Read Only",
            "--namespace",
            "alpha",
        ],
        vec![
            "-w",
            w,
            "--json",
            "--token",
            &reader,
            "graph",
            "relation",
            "add",
            "alpha-deploy",
            "alpha-server",
            "--kind",
            "other",
        ],
        vec![
            "-w",
            w,
            "--json",
            "--token",
            &reader,
            "graph",
            "concept",
            "remove",
            "alpha-server",
        ],
    ] {
        let out = agfm(&args);
        assert_eq!(out.status.code(), Some(1));
        assert!(stdout_json(&out)["error"]
            .as_str()
            .unwrap()
            .contains("权限不足"));
    }

    // alpha 的写令牌可以写 alpha 的图，不能写 default，也不能把边接到 default 概念。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "capability",
        "grant",
        "--label",
        "graph-writer",
        "--right",
        "write",
        "--namespace",
        "alpha",
    ]);
    let writer = stdout_json(&out)["token"].as_str().unwrap().to_string();
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &writer,
        "graph",
        "concept",
        "upsert",
        "writer-concept",
        "Writer Concept",
        "--namespace",
        "alpha",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    assert_eq!(stdout_json(&out)["namespace"], "alpha");
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &writer,
        "graph",
        "concept",
        "upsert",
        "denied-concept",
        "Denied Concept",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_json(&out)["error"]
        .as_str()
        .unwrap()
        .contains("权限不足"));
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &writer,
        "graph",
        "relation",
        "add",
        "alpha-deploy",
        "default-server",
        "--kind",
        "uses",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let error = stdout_json(&out)["error"].as_str().unwrap().to_string();
    assert!(error.contains("权限不足"), "{error}");
    assert!(
        !error.contains("default"),
        "hidden namespace leaked: {error}"
    );

    // default 的文档 / 关系 / 概念没有被越权操作改动。
    let out = agfm(&["-w", w, "--json", "knowledge", "get", &default_doc]);
    let doc = stdout_json(&out);
    assert_eq!(doc["status"], "active");
    assert_eq!(doc["namespace"], "default");
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "graph",
        "concept",
        "get",
        "default-deploy",
    ]);
    assert_eq!(stdout_json(&out)["name"], "Default Deploy");
}
