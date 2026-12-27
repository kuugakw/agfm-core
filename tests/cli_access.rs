//! CLI 端到端：namespace / capability / 受限令牌下的知识命令。

use std::process::{Command, Output};

use serde_json::Value;

fn agfm(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agfm"))
        .env_remove("AGFM_TOKEN")
        .args(args)
        .output()
        .expect("run agfm")
}

fn agfm_env(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agfm"));
    command.env_remove("AGFM_TOKEN").args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run agfm")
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
fn cli_namespace_capability_token_flow() {
    let dir = tempfile::tempdir().unwrap();
    let w = dir.path().to_string_lossy().into_owned();
    let w = w.as_str();

    // 默认命名空间总是存在。
    let out = agfm(&["-w", w, "--json", "namespace", "list"]);
    assert!(out.status.success(), "{:?}", out);
    let list = stdout_json(&out);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "default");
    assert_eq!(list[0]["docs"], 0);

    // 创建命名空间；重复创建是错误（退出码 1 + JSON ok=false）。
    let out = agfm(&["-w", w, "--json", "namespace", "create", "alpha"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["name"], "alpha");
    let out = agfm(&["-w", w, "--json", "namespace", "create", "beta"]);
    assert!(out.status.success());
    let out = agfm(&["-w", w, "--json", "namespace", "create", "alpha"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);

    // 两个命名空间各写一条相似文本的知识：互不冲突。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "项目默认端口是 8080",
        "--category",
        "facts",
        "--namespace",
        "alpha",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let alpha = stdout_json(&out);
    assert_eq!(alpha["status"], "created");
    assert_eq!(alpha["doc"]["namespace"], "alpha");
    let alpha_id = alpha["doc"]["doc_id"].as_str().unwrap().to_string();

    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "项目默认端口是 9090",
        "--category",
        "facts",
        "--namespace",
        "beta",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let beta = stdout_json(&out);
    assert_eq!(beta["doc"]["namespace"], "beta");
    let beta_id = beta["doc"]["doc_id"].as_str().unwrap().to_string();

    // 未创建命名空间写入失败。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "remember",
        "ghost",
        "--namespace",
        "ghost",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);

    // 签发 alpha 的只读令牌：明文只在 stdout 出现一次。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "capability",
        "grant",
        "--label",
        "cli-reader",
        "--right",
        "read",
        "--namespace",
        "alpha",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let grant = stdout_json(&out);
    let token = grant["token"].as_str().unwrap().to_string();
    let token_id = grant["capability"]["token_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(grant["capability"]["label"], "cli-reader");
    assert_eq!(grant["capability"]["rights"], serde_json::json!(["read"]));
    assert_eq!(
        grant["capability"]["namespaces"],
        serde_json::json!(["alpha"])
    );
    assert_eq!(grant["capability"]["active"], true);
    assert!(grant["capability"].get("secret").is_none());
    let secret = token.split_once('.').unwrap().1.to_string();

    // list 不回显 token / secret。
    let out = agfm(&["-w", w, "--json", "capability", "list"]);
    assert!(out.status.success());
    let raw = stdout_text(&out);
    assert!(!raw.contains(&secret), "capability list 不能泄露 secret");
    let list = stdout_json(&out);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["token_id"], token_id);

    // 令牌走环境变量：受限期只看到 alpha 的命中，hidden 报告 beta 的 1 条。
    let out = agfm_env(
        &["-w", w, "--json", "recall", "默认端口"],
        &[("AGFM_TOKEN", token.as_str())],
    );
    assert!(out.status.success(), "{}", stdout_text(&out));
    let outcome = stdout_json(&out);
    assert_eq!(outcome["hidden"], 1);
    let hits = outcome["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0]["namespace"], "alpha");
    assert_eq!(hits[0]["doc_id"], alpha_id);

    // 不带令牌仍是宿主全权视角：数组形态保持不变，看到两个命名空间。
    let out = agfm(&["-w", w, "--json", "recall", "默认端口"]);
    assert!(out.status.success());
    let all = stdout_json(&out);
    assert_eq!(all.as_array().unwrap().len(), 2);

    // 独立 passage 搜索也走受限 session：令牌只能看见 alpha 的窗口，宿主全权视角能看见两边；
    // 与 recall --passages 一样返回顶层窗口数组，不提供 hidden 数量。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "passage",
        "默认端口",
        "--top-k",
        "8",
        "--passage-chars",
        "8",
        "--passage-overlap",
        "1",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let scoped = stdout_json(&out);
    let scoped = scoped.as_array().unwrap();
    assert!(!scoped.is_empty());
    assert!(scoped.iter().all(|hit| hit["namespace"] == "alpha"));
    assert!(scoped.iter().all(|hit| hit["doc_id"] == alpha_id));
    assert!(scoped.iter().all(|hit| hit.get("hidden").is_none()));
    let passage_cache_dir = dir.path().join("knowledge").join(".agfm-passage-index");
    assert!(!passage_cache_dir.exists());
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "knowledge",
        "build-passage-index",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let denied = stdout_json(&out);
    assert_eq!(denied["ok"], false);
    assert!(denied["error"].as_str().unwrap().contains("宿主命令"));
    assert!(!passage_cache_dir.exists());
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "passage",
        "默认端口",
        "--top-k",
        "8",
        "--passage-chars",
        "8",
        "--passage-overlap",
        "1",
    ]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let all_windows = stdout_json(&out);
    let all_windows = all_windows.as_array().unwrap();
    assert!(all_windows.iter().any(|hit| hit["namespace"] == "alpha"));
    assert!(all_windows.iter().any(|hit| hit["namespace"] == "beta"));
    assert!(all_windows.iter().any(|hit| hit["doc_id"] == beta_id));
    assert!(all_windows.iter().all(|hit| hit.get("hidden").is_none()));

    // --token + knowledge list 只列 alpha。
    let out = agfm(&["-w", w, "--json", "--token", &token, "knowledge", "list"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
    let docs = stdout_json(&out);
    assert_eq!(docs.as_array().unwrap().len(), 1);
    assert_eq!(docs[0]["namespace"], "alpha");

    // 读 beta 的文档越权 → 退出码 1，JSON ok=false。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "knowledge",
        "get",
        &beta_id,
    ]);
    assert_eq!(out.status.code(), Some(1));
    let error = stdout_json(&out);
    assert_eq!(error["ok"], false);
    assert!(
        error["error"].as_str().unwrap().contains("权限不足"),
        "error={error}"
    );

    // 只读令牌写 alpha → 拒绝。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "remember",
        "越权写入",
        "--namespace",
        "alpha",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);

    // 令牌不能访问知识层之外的宿主命令。
    let out = agfm(&[
        "-w",
        w,
        "--json",
        "--token",
        &token,
        "stage",
        "action",
        "越权流水",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);
    let hub = agfm_core::MemoryHub::open(dir.path()).unwrap();
    assert_eq!(
        hub.read_all_staging().unwrap().len(),
        0,
        "越权命令不应写入流水"
    );
    drop(hub);

    // 撤销后令牌失效。
    let out = agfm(&["-w", w, "--json", "capability", "revoke", &token_id]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["revoked"], true);
    let out = agfm(&["-w", w, "--json", "--token", &token, "recall", "默认端口"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout_json(&out)["ok"], false);

    // 审计里有签发、拒绝与撤销，且不含 secret。
    let out = agfm(&["-w", w, "--json", "capability", "audit", "--limit", "100"]);
    assert!(out.status.success());
    let raw = stdout_text(&out);
    assert!(!raw.contains(&secret), "审计不能泄露 secret");
    let events = stdout_json(&out);
    let kinds: Vec<&str> = events
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"capability_granted"));
    assert!(kinds.contains(&"denied"));
    assert!(kinds.contains(&"capability_revoked"));

    // 统计与命名空间文档数。
    let out = agfm(&["-w", w, "--json", "stats"]);
    assert!(out.status.success());
    let stats = stdout_json(&out);
    assert_eq!(stats["namespaces"], 3);
    assert_eq!(stats["active_capabilities"], 0);
    assert_eq!(stats["knowledge_docs"], 2);

    let out = agfm(&["-w", w, "--json", "namespace", "list"]);
    let list = stdout_json(&out);
    let alpha = list
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "alpha")
        .unwrap();
    let beta = list
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "beta")
        .unwrap();
    assert_eq!(alpha["docs"], 1);
    assert_eq!(beta["docs"], 1);

    // 整个流程后数据仍然健康。
    let out = agfm(&["-w", w, "doctor"]);
    assert!(out.status.success(), "{}", stdout_text(&out));
}
