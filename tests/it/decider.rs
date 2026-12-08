use crate::common;

use std::fs;
use std::path::Path;

use meada::engine::Engine;

use common::stub::{Reply, Stub};
use common::{HEALTH, TRACK, assert_golden, chain, fixture_repo, without_processes, written};

const KEY: &str = "sk-meada&test-5f0c1e2d9a";

const VARS: [&str; 4] = [
    "MEADA_DECIDER_PROTOCOL",
    "MEADA_DECIDER_URL",
    "MEADA_DECIDER_KEY",
    "MEADA_DECIDER_MODEL",
];

const PROXIES: [&str; 3] = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"];

fn meada(
    repo: &Path,
    args: &[&str],
    env: &[(&str, String)],
    stdin: &str,
    stub: Option<&Stub>,
) -> (String, String, bool) {
    let (stdout, stderr, ok) = common::meada(repo, args, stdin, |command| {
        command.env("LANG", "en_US.UTF-8");
        for var in VARS.iter().chain(&PROXIES) {
            command.env_remove(var);
            command.env_remove(var.to_ascii_lowercase());
        }
        command.envs(env.iter().map(|(k, v)| (k, v)));
    });
    let text = |text: String| {
        assert!(!text.contains(KEY), "the key leaked:\n{text}");
        match stub {
            Some(stub) => text.replace(&stub.url, "<stub>"),
            None => text,
        }
    };
    (text(stdout), text(stderr), ok)
}

fn chat(stub: &Stub) -> Vec<(&'static str, String)> {
    vec![
        ("MEADA_DECIDER_PROTOCOL", "chat".into()),
        ("MEADA_DECIDER_URL", format!("{}/v1", stub.url)),
        ("MEADA_DECIDER_KEY", KEY.into()),
        ("MEADA_DECIDER_MODEL", "local/test-model".into()),
    ]
}

#[test]
fn show_request_prints_the_golden_chat_requests_and_sends_nothing() {
    let (web, _, _) = chain("decider_show");
    let stub = Stub::start(vec![]);

    let env = chat(&stub);
    let (stdout, stderr, ok) = meada(
        &web,
        &["decide", "--decider", "--show-request"],
        &env,
        "",
        Some(&stub),
    );

    assert!(ok, "{stderr}");
    assert_golden("chain-web.decide.show-request.chat.txt", &stdout);
    assert!(stub.requests().is_empty());
    assert!(!web.join("meada.decisions.toml").exists());
}

#[test]
fn the_excerpt_sends_the_enclosing_function_but_never_a_whole_class() {
    let (web, _, _) = chain("decider_excerpt_class");
    let probe = "export class Probe {\n  ready = fetch(\"/api/health\");\n\n  check() {\n    \
                 return fetch(\"/api/health\");\n  }\n\n  secret = \"not for the model\";\n}\n";
    fs::write(web.join("src/probe.ts"), probe).unwrap();
    let stub = Stub::start(vec![]);
    let show = ["decide", "--decider", "--show-request"];

    let (stdout, stderr, ok) = meada(&web, &show, &chat(&stub), "", Some(&stub));

    assert!(ok, "{stderr}");
    let field = r#""content": "Call:\nfetch(\"/api/health\")\n\nCandidates:"#;
    let method = r#""content": "Call:\nfetch(\"/api/health\")\n\nIn:\ncheck() {\n    return"#;
    assert!(stdout.contains(field), "{stdout}");
    assert!(stdout.contains(method), "{stdout}");
    assert!(!stdout.contains("not for the model"), "{stdout}");
}

#[test]
fn the_excerpt_of_a_declarative_client_method_is_the_method() {
    let routes = ["app/api/catalog/route.ts"];
    let (_, api) = common::xlang_java_mirror("decider_excerpt_feign", &routes);
    let stub = Stub::start(vec![]);
    let show = ["decide", "--decider", "--show-request"];

    let (stdout, stderr, ok) = meada(&api, &show, &chat(&stub), "", Some(&stub));

    assert!(ok, "{stderr}");
    let method = r#""content": "Call:\n@GetMapping(\"/api/catalog\") String all();\n\nIn:\n@GetMapping(\"/api/catalog\")\n    String all();\n"#;
    assert!(stdout.contains(method), "{stdout}");
}

fn decisions(stub: &Stub) -> Vec<(&'static str, String)> {
    vec![
        ("MEADA_DECIDER_URL", stub.url.clone()),
        ("MEADA_DECIDER_KEY", KEY.into()),
    ]
}

#[test]
fn show_request_prints_the_golden_decisions_request_and_sends_nothing() {
    let (web, _, _) = chain("decider_show_decisions");
    let stub = Stub::start(vec![]);
    let show = ["decide", "--decider", "--show-request"];

    let (stdout, stderr, ok) = meada(&web, &show, &decisions(&stub), "", Some(&stub));

    assert!(ok, "{stderr}");
    assert_golden("chain-web.decide.show-request.decisions.txt", &stdout);
    let key = [("MEADA_DECIDER_KEY", KEY.to_string())];
    let (stdout, stderr, ok) = meada(&web, &show, &key, "", None);
    assert!(ok, "{stderr}");
    assert!(
        stdout.starts_with("POST https://openrouter.ai/api/alpha/decisions\n"),
        "{stdout}"
    );
    assert!(stub.requests().is_empty());
    assert!(!web.join("meada.decisions.toml").exists());
}

#[test]
fn the_url_must_use_https_except_to_a_loopback_host() {
    let (web, _, _) = chain("decider_urls");
    let stub = Stub::start(vec![]);
    let port = stub.url.rsplit(':').next().unwrap().to_string();
    let show = ["decide", "--decider", "--show-request"];
    let rejected = [
        "http://localhost@evil.com".to_string(),
        "http://127.0.0.1.evil.com".into(),
        "http://0.0.0.0".into(),
        "http://localhost.".into(),
        "http://[::ffff:127.0.0.1]".into(),
        "HTTP://example.com".into(),
    ];
    let accepted = [
        format!("http://[::1]:{port}"),
        format!("http://user@127.0.0.1:{port}"),
        format!("HTTP://127.0.0.1:{port}"),
        "HTTPS://example.com/v1".into(),
    ];

    for (urls, ok) in [(&rejected[..], false), (&accepted[..], true)] {
        for url in urls {
            let mut env = chat(&stub);
            env.retain(|(var, _)| *var != "MEADA_DECIDER_URL");
            env.push(("MEADA_DECIDER_URL", url.clone()));
            let (_, stderr, success) = meada(&web, &show, &env, "", Some(&stub));
            assert_eq!(success, ok, "{url}: {stderr}");
            if !ok {
                assert!(
                    stderr.starts_with("meada: `MEADA_DECIDER_URL` must use https"),
                    "{url}: {stderr}"
                );
            }
        }
    }
    assert!(stub.requests().is_empty());
}

#[test]
fn a_loopback_decider_is_reached_directly_whatever_the_proxy_variables_say() {
    let (web, _, _) = chain("decider_proxy");
    let answer = serde_json::json!({"choice": "1", "probability": 0.5});
    let stub = Stub::start(vec![
        Reply::chat("local/test-model", answer.clone()),
        Reply::chat("local/test-model", answer),
    ]);
    let proxy = Stub::start(vec![]);
    let mut env = chat(&stub);
    for var in PROXIES {
        env.push((var, proxy.url.clone()));
    }

    let (_, stderr, ok) = meada(&web, &["decide", "--decider"], &env, "", Some(&stub));

    assert!(ok, "{stderr}");
    assert_eq!(stub.requests().len(), 2);
    assert!(proxy.requests().is_empty());
}

#[test]
fn chat_sends_one_request_per_item_in_item_order_with_the_key_as_a_bearer_token() {
    let (web, _, _) = chain("decider_send");
    let answer = serde_json::json!({"choice": "2", "probability": 0.9});
    let stub = Stub::start(vec![
        Reply::chat("local/test-model", answer.clone()),
        Reply::chat("local/test-model", answer),
    ]);
    let env = chat(&stub);
    let (shown, _, _) = meada(
        &web,
        &["decide", "--decider", "--show-request"],
        &env,
        "",
        Some(&stub),
    );

    let (_, stderr, ok) = meada(&web, &["decide", "--decider"], &env, "", Some(&stub));

    assert!(ok, "{stderr}");
    let requests = stub.requests();
    assert_eq!(requests.len(), 2);
    for (request, function) in requests.iter().zip(["health", "track"]) {
        assert_eq!(
            (request.method.as_str(), request.path.as_str()),
            ("POST", "/v1/chat/completions")
        );
        let bearer = format!("Bearer {KEY}");
        assert_eq!(request.header("authorization"), Some(bearer.as_str()));
        let body = serde_json::to_string_pretty(&request.json()).unwrap();
        assert!(shown.contains(&body), "{body}");
        assert!(body.contains(&format!("function {function}(")), "{body}");
    }
}

#[test]
fn the_key_is_optional_for_chat() {
    let (web, _, _) = chain("decider_keyless");
    let stub = Stub::start(vec![]);
    let env: Vec<_> = (chat(&stub).into_iter())
        .filter(|(var, _)| *var != "MEADA_DECIDER_KEY")
        .collect();

    let (shown, stderr, ok) = meada(
        &web,
        &["decide", "--decider", "--show-request"],
        &env,
        "",
        Some(&stub),
    );
    assert!(ok, "{stderr}");
    assert!(!shown.contains("Authorization"), "{shown}");

    meada(&web, &["decide", "--decider"], &env, "", Some(&stub));
    let requests = stub.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|r| r.header("authorization").is_none()));
}

#[test]
fn a_failed_request_is_reported_with_its_item() {
    let (web, _, _) = chain("decider_fail");
    let stub = Stub::start(vec![
        Reply::status(500, KEY),
        Reply::status(401, "unauthorized"),
    ]);

    let (stdout, stderr, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&stub),
        "",
        Some(&stub),
    );

    assert!(!ok);
    assert!(stderr.contains("2 item(s) failed"), "{stderr}");
    assert!(
        stdout.contains(
            "example.com/chain/web::src/status.ts::health::fetch#0\n\
             request failed: http status: 500\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains("request failed: http status: 401\n"),
        "{stdout}"
    );
    assert!(!web.join("meada.decisions.toml").exists());
}

#[test]
fn a_missing_or_invalid_variable_is_an_error_naming_it_before_any_request() {
    let (web, _, _) = chain("decider_config");
    let stub = Stub::start(vec![]);
    let url = format!("{}/v1", stub.url);
    fn chat_to(url: &str) -> Vec<(&'static str, &str)> {
        vec![
            ("MEADA_DECIDER_PROTOCOL", "chat"),
            ("MEADA_DECIDER_URL", url),
            ("MEADA_DECIDER_MODEL", "m"),
        ]
    }
    let mut spaced = chat_to("http://localhost:1");
    spaced.push(("MEADA_DECIDER_KEY", "two words"));
    let cases: Vec<(Vec<(&str, &str)>, &str)> = vec![
        (
            vec![("MEADA_DECIDER_PROTOCOL", "grpc")],
            "`MEADA_DECIDER_PROTOCOL` must be `decisions` or `chat`",
        ),
        (
            vec![("MEADA_DECIDER_PROTOCOL", "chat")],
            "`MEADA_DECIDER_URL` is missing",
        ),
        (
            vec![
                ("MEADA_DECIDER_PROTOCOL", "chat"),
                ("MEADA_DECIDER_URL", &url),
            ],
            "`MEADA_DECIDER_MODEL` is missing",
        ),
        (
            chat_to("http://example.com/v1"),
            "`MEADA_DECIDER_URL` must use https",
        ),
        (
            chat_to("ftp://127.0.0.1/v1"),
            "`MEADA_DECIDER_URL` must use https",
        ),
        (spaced, "`MEADA_DECIDER_KEY` is not valid"),
        (vec![], "`MEADA_DECIDER_KEY` is missing"),
    ];

    for (env, error) in cases {
        let env: Vec<_> = env.iter().map(|(k, v)| (*k, v.to_string())).collect();
        for args in [
            &["decide", "--decider"][..],
            &["decide", "--decider", "--show-request"],
        ] {
            let (stdout, stderr, ok) = meada(&web, args, &env, "", Some(&stub));
            assert!(!ok, "{stdout}");
            assert!(stderr.starts_with(&format!("meada: {error}")), "{stderr}");
        }
    }
    assert!(stub.requests().is_empty());
}

#[test]
fn an_item_with_more_than_fifty_candidates_is_skipped_in_decider_mode_only() {
    let origin = Some("https://example.com/open/generated.git");
    let repo = fixture_repo("decider_many", "open-generated", origin);
    let stub = Stub::start(vec![]);

    let (stdout, stderr, ok) = meada(
        &repo,
        &["decide", "--decider", "--show-request"],
        &chat(&stub),
        "",
        Some(&stub),
    );

    assert!(ok, "{stderr}");
    assert_eq!(
        stdout,
        "example.com/open/generated::src/client.ts::item::fetch#0\n\
         55 candidates, more than 50; skipped in decider mode\n"
    );
    let (stdout, _, ok) = meada(&repo, &["decide"], &[], "s\n", None);
    assert!(ok);
    assert!(stdout.contains("  55) "), "{stdout}");
    assert!(stub.requests().is_empty());
}

#[test]
fn list_prune_and_human_mode_read_no_decider_variable_and_send_nothing() {
    let (web, _, _) = chain("decider_list");
    let stub = Stub::start(vec![]);
    let mut env = chat(&stub);
    let list = ["decide", "--decider", "--list"];
    let prune = ["decide", "--decider", "--prune"];

    for args in [list, prune] {
        let (_, stderr, ok) = meada(&web, &args, &env, "", Some(&stub));
        assert!(ok, "{stderr}");
    }

    env.push(("MEADA_DECIDER_PROTOCOL", "grpc".into()));
    for args in [list, prune] {
        let (_, stderr, ok) = meada(&web, &args, &env, "", Some(&stub));
        assert!(ok, "{stderr}");
    }
    let (_, stderr, ok) = meada(&web, &["decide", "--dry-run"], &env, "1\n1\n", Some(&stub));
    assert!(ok, "{stderr}");
    assert!(stub.requests().is_empty());
}

#[cfg(unix)]
#[test]
fn a_linked_decisions_file_is_refused_before_any_request() {
    let (web, _, _) = chain("decider_linked");
    let link = web.join("meada.decisions.toml");
    let target = web.with_file_name("shared.decisions.toml");
    fs::write(&target, "").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let stub = Stub::start(vec![
        Reply::chat("local/test-model", answer("2", 0.9)),
        Reply::chat("local/test-model", answer("1", 0.9)),
    ]);

    let (stdout, stderr, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&stub),
        "",
        Some(&stub),
    );

    assert!(!ok);
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "meada: <repo>/meada.decisions.toml: a symbolic link; Meada writes this file in the \
         repository root only\n"
    );
    assert!(stub.requests().is_empty());
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&target).unwrap(), b"");
    assert!(!web.join("meada.decisions.toml.tmp").exists());

    let show = ["decide", "--decider", "--show-request"];
    let (stdout, stderr, ok) = meada(&web, &show, &chat(&stub), "", Some(&stub));
    assert!(ok, "{stderr}");
    assert_golden("chain-web.decide.show-request.chat.txt", &stdout);
    assert!(stub.requests().is_empty());
}

#[test]
fn no_other_command_reaches_the_decider() {
    let (web, _, _) = chain("decider_boundary");
    let stub = Stub::start(vec![]);
    let env = chat(&stub);

    for command in ["index", "export", "status"] {
        let (_, stderr, ok) = meada(&web, &[command], &env, "", Some(&stub));
        assert!(ok, "{command}: {stderr}");
    }

    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn the_mcp_server_never_reaches_the_decider() {
    use rmcp::{
        ServiceExt,
        model::CallToolRequestParams,
        transport::{ConfigureCommandExt, TokioChildProcess},
    };
    let (web, _, _) = chain("decider_mcp");
    let stub = Stub::start(vec![]);
    let env = chat(&stub);
    let transport = TokioChildProcess::new(
        tokio::process::Command::new(env!("CARGO_BIN_EXE_meada")).configure(|c| {
            c.arg("mcp")
                .current_dir(&web)
                .envs(env.iter().map(|(k, v)| (k, v)));
        }),
    )
    .unwrap();
    let client = ().serve(transport).await.unwrap();

    let calls = [
        (
            "search",
            serde_json::json!({"query": "", "kind": "ambiguous"}),
        ),
        ("context", serde_json::json!({"symbol": "health"})),
        (
            "trace",
            serde_json::json!({"from": "health", "direction": "down"}),
        ),
    ];
    for (tool, arguments) in calls {
        let answer = client
            .call_tool(
                CallToolRequestParams::new(tool)
                    .with_arguments(arguments.as_object().unwrap().clone()),
            )
            .await
            .unwrap();
        let text = answer.content.first().and_then(|c| c.as_text()).unwrap();
        assert!(!text.text.contains(KEY), "{}", text.text);
    }
    client.cancel().await.unwrap();

    assert!(stub.requests().is_empty());
}

fn answer(choice: &str, probability: f64) -> serde_json::Value {
    serde_json::json!({"choice": choice, "probability": probability})
}

#[test]
fn chat_answers_are_written_with_the_response_model_and_p_and_replayed_as_suggested_links() {
    let (web, _, _) = chain("decider_write");
    let stub = Stub::start(vec![
        Reply::chat("local/test-model-2026", answer("2", 0.9)),
        Reply::chat("local/test-model-2026", answer("1", 0.62)),
    ]);

    let (stdout, stderr, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&stub),
        "",
        Some(&stub),
    );

    assert!(ok, "{stderr}");
    assert_golden("chain-web.decider.chat.en.txt", &stdout);
    let file = written(&web).expect("the file is written");
    assert_golden("chain-web.decisions.chat.toml", &file);
    let (cold, _, _) = chain("decider_write_cold");
    fs::write(cold.join("meada.decisions.toml"), &file).unwrap();
    let export = Engine::open(&cold).unwrap().export().unwrap();
    assert_golden(
        "chain-web.decided-chat.export.json",
        &without_processes(&export),
    );
}

#[test]
fn a_models_saved_answer_stays_open_for_a_person_and_leaves_the_deciders_queue() {
    let (web, _, _) = chain("decider_queue");
    let first = Stub::start(vec![
        Reply::chat("local/test-model", answer("2", 0.9)),
        Reply::chat("local/test-model", answer("1", 0.9)),
    ]);
    let decider = |stub: &Stub| meada(&web, &["decide", "--decider"], &chat(stub), "", Some(stub));
    let (out, err, ok) = decider(&first);
    assert!(ok, "{out}\n{err}");

    let second = Stub::start(vec![]);
    let (out, err, ok) = decider(&second);
    assert!(second.requests().is_empty(), "{out}\n{err}");
    assert!(ok && out == "no open items\n", "{out}\n{err}");

    let (list, err, ok) = meada(&web, &["decide", "--list"], &[], "", None);
    assert!(
        ok && list.contains(HEALTH) && list.contains(TRACK),
        "{list}\n{err}"
    );
    let open = || {
        let text = Engine::open(&web).unwrap().export().unwrap();
        let export: serde_json::Value = serde_json::from_str(&text).unwrap();
        let calls: Vec<String> = (export["open_items"].as_array().into_iter().flatten())
            .map(|i| i["call"].as_str().unwrap().to_owned())
            .collect();
        (calls, export)
    };
    assert_eq!(open().0, [HEALTH, TRACK]);

    let (out, err, ok) = meada(&web, &["decide"], &[], "2\n", None);
    assert!(ok, "{out}\n{err}");
    let (calls, export) = open();
    assert_eq!(calls, [TRACK]);
    let links = export["links"].as_array().unwrap();
    let health: Vec<_> = links.iter().filter(|l| l["consumer"] == HEALTH).collect();
    assert!(
        matches!(health.as_slice(), [l] if l["by"] == "human"
            && ["exact", "declared", "decided"].iter().any(|w| l["level"] == *w)),
        "{health:?}"
    );
}

#[test]
fn item_takes_an_item_a_models_saved_answer_left_out_of_the_deciders_queue() {
    let (web, _, _) = chain("decider_item_answered");
    let first = Stub::start(vec![
        Reply::chat("local/test-model", answer("2", 0.9)),
        Reply::chat("local/test-model", answer("1", 0.9)),
    ]);
    let (out, err, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&first),
        "",
        Some(&first),
    );
    assert!(ok && written(&web).is_some(), "{out}\n{err}");

    let stub = Stub::start(vec![]);
    let args = ["decide", "--decider", "--item", HEALTH, "--show-request"];
    let (out, err, ok) = meada(&web, &args, &chat(&stub), "", Some(&stub));
    assert!(ok, "{out}\n{err}");
    assert_eq!(
        out.matches("POST <stub>/v1/chat/completions").count(),
        1,
        "{out}"
    );
    assert!(
        out.contains("/api/health") && !out.contains("/api/events"),
        "{out}"
    );
    assert!(stub.requests().is_empty());
}

fn raw(content: &str) -> Reply {
    Reply::ok(serde_json::json!({
        "model": "local/test-model",
        "choices": [{"message": {"role": "assistant", "content": content}}],
    }))
}

#[test]
fn a_malformed_answer_fails_its_item_alone_and_the_others_are_still_written() {
    let valid = || Reply::chat("local/test-model", answer("1", 0.8));
    let cases = [
        ("not json", Reply::status(200, "<html>"), "unreadable"),
        (
            "no choices",
            Reply::ok(serde_json::json!({"choices": []})),
            "no choices",
        ),
        (
            "no content",
            Reply::ok(serde_json::json!({"choices": [{"message": {}}]})),
            "unreadable",
        ),
        ("prose", raw("I think the second one."), "unreadable"),
        (
            "no choice",
            raw(r#"{"probability": 0.9}"#),
            "missing field `choice`",
        ),
        (
            "no probability",
            raw(r#"{"choice": "1"}"#),
            "missing field `probability`",
        ),
        (
            "text probability",
            raw(r#"{"choice": "1", "probability": "high"}"#),
            "unreadable",
        ),
        (
            "unoffered key",
            Reply::chat("local/test-model", answer("3", 0.9)),
            "choice `3` is not one of the offered keys (1, 2)",
        ),
        (
            "probability above one",
            Reply::chat("local/test-model", answer("1", 1.5)),
            "probability 1.5 is not between 0 and 1",
        ),
        (
            "negative probability",
            Reply::chat("local/test-model", answer("1", -0.1)),
            "probability -0.1 is not between 0 and 1",
        ),
        (
            "model id human",
            Reply::chat("human", answer("1", 0.9)),
            "model id \"human\" cannot be recorded",
        ),
        (
            "model id with control characters",
            Reply::chat("evil\u{1b}[2J", answer("1", 0.9)),
            "model id \"evil[2J\" cannot be recorded",
        ),
    ];

    for (name, bad, reason) in cases {
        let (web, _, _) = chain(&format!("decider_bad_{}", name.replace(' ', "_")));
        let stub = Stub::start(vec![bad, valid()]);

        let (stdout, stderr, ok) = meada(
            &web,
            &["decide", "--decider"],
            &chat(&stub),
            "",
            Some(&stub),
        );

        assert!(!ok, "{name}");
        assert!(stderr.contains("1 item(s) failed"), "{name}: {stderr}");
        let report = format!("{HEALTH}\ninvalid answer: ");
        let at = stdout
            .find(&report)
            .unwrap_or_else(|| panic!("{name}: {stdout}"));
        assert!(
            stdout[at + report.len()..].contains(reason),
            "{name}: {stdout}"
        );
        let file = written(&web).unwrap_or_else(|| panic!("{name}: no file\n{stdout}"));
        assert!(!file.contains(HEALTH), "{name}: {file}");
        assert!(file.contains(TRACK), "{name}: {file}");
        assert!(
            stdout.contains("wrote 1 decision to meada.decisions.toml"),
            "{name}: {stdout}"
        );
    }
}

#[test]
fn a_response_with_no_model_id_is_recorded_under_the_configured_model() {
    let (web, _, _) = chain("decider_model_fallback");
    let content = answer("2", 0.7).to_string();
    let no_model =
        || Reply::ok(serde_json::json!({"choices": [{"message": {"content": content}}]}));
    let stub = Stub::start(vec![no_model(), no_model()]);

    let (_, stderr, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&stub),
        "",
        Some(&stub),
    );

    assert!(ok, "{stderr}");
    let file = written(&web).unwrap();
    assert_eq!(
        file.matches("by = \"local/test-model\"").count(),
        2,
        "{file}"
    );
}

#[test]
fn a_proposal_below_the_threshold_is_printed_as_a_suggestion_and_one_at_it_is_written() {
    let (web, _, _) = chain("decider_threshold");
    let stub = Stub::start(vec![
        Reply::chat("local/test-model", answer("2", 0.5)),
        Reply::chat("local/test-model", answer("1", 0.49)),
    ]);

    let (stdout, stderr, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&stub),
        "",
        Some(&stub),
    );

    assert!(ok, "{stderr}");
    assert_golden("chain-web.decider.chat.suggestion.en.txt", &stdout);
    let file = written(&web).unwrap();
    assert!(file.contains(HEALTH) && !file.contains(TRACK), "{file}");
}

#[test]
fn min_p_moves_the_threshold_and_values_outside_zero_to_one_are_errors() {
    let (web, _, _) = chain("decider_min_p");
    let stub = Stub::start(vec![
        Reply::chat("local/test-model", answer("2", 0.8)),
        Reply::chat("local/test-model", answer("1", 0.79)),
    ]);

    let mut args = vec!["decide", "--decider", "--min-p", "0.8"];
    let (stdout, stderr, ok) = meada(&web, &args, &chat(&stub), "", Some(&stub));
    assert!(ok, "{stderr}");
    assert!(stdout.contains("below --min-p 0.80"), "{stdout}");
    let file = written(&web).unwrap();
    assert!(file.contains(HEALTH) && !file.contains(TRACK), "{file}");

    let before = stub.requests().len();
    for value in ["1.1", "-0.1", "nan", "inf"] {
        args[3] = value;
        let (stdout, stderr, ok) = meada(&web, &args, &chat(&stub), "", Some(&stub));
        assert!(!ok && stdout.is_empty(), "{value}: {stdout}");
        assert!(
            stderr.starts_with("meada: `--min-p` must be a number from 0 to 1"),
            "{value}: {stderr}"
        );
    }
    assert_eq!(stub.requests().len(), before);
}

#[test]
fn dry_run_sends_and_prints_the_proposals_and_leaves_the_file_alone() {
    let (web, _, _) = chain("decider_dry");
    let stub = Stub::start(vec![
        Reply::chat("local/test-model", answer("2", 0.9)),
        Reply::chat("local/test-model", answer("1", 0.2)),
    ]);

    let (stdout, stderr, ok) = meada(
        &web,
        &["decide", "--decider", "--dry-run"],
        &chat(&stub),
        "",
        Some(&stub),
    );

    assert!(ok, "{stderr}");
    assert_eq!(stub.requests().len(), 2);
    assert!(
        stdout.contains("proposed: ") && stdout.contains("suggestion, not written: "),
        "{stdout}"
    );
    assert!(stdout.contains(&format!("call = \"{HEALTH}\"")), "{stdout}");
    assert!(!stdout.contains(&format!("call = \"{TRACK}\"")), "{stdout}");
    assert!(written(&web).is_none());
}

#[test]
fn a_key_reflected_in_a_success_answer_reaches_no_output_and_no_file() {
    let (web, _, _) = chain("decider_reflect");
    let stub = Stub::start(vec![
        Reply::chat(KEY, answer("2", 0.9)),
        Reply::ok(serde_json::json!({
            "model": "local/test-model",
            "choices": [{"message": {"content": format!(r#"{{"choice": "1", "probability": "{KEY}"}}"#)}}],
        })),
    ]);

    let (stdout, _, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&stub),
        "",
        Some(&stub),
    );

    assert!(!ok);
    assert!(stdout.contains("<hidden>"), "{stdout}");
    let file = written(&web).unwrap();
    assert!(
        !file.contains(KEY) && file.contains("by = \"<hidden>\""),
        "{file}"
    );
}

#[test]
fn min_p_is_validated_with_list_and_prune_too() {
    let (web, _, _) = chain("decider_min_p_list");
    for mode in ["--list", "--prune"] {
        let args = ["decide", "--decider", mode, "--min-p", "7"];
        let (_, stderr, ok) = meada(&web, &args, &[], "", None);
        assert!(!ok, "{mode}");
        assert!(
            stderr.starts_with("meada: `--min-p` must be a number from 0 to 1"),
            "{mode}: {stderr}"
        );
    }
}

fn choice(choice: &str, confidence: f64, probabilities: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "type": "choice",
        "choice": choice,
        "confidence": confidence,
        "probabilities": probabilities,
    })
}

fn verdict(answers: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "id": "gen-dec-stub",
        "model": "typesafe/jev-1.13-20260301",
        "provider": "TypeSafe",
        "answers": answers,
        "usage": {"input_tokens": 420, "output_tokens": 0, "cost": 0.0001},
    })
}

fn valid_answers() -> serde_json::Value {
    serde_json::json!({
        "item1": choice("2", 0.8, serde_json::json!({"1": 0.1, "2": 0.9})),
        "item2": choice("1", 0.4, serde_json::json!({"1": 0.62, "2": 0.38})),
    })
}

#[test]
fn decisions_asks_every_item_in_one_request_and_records_the_returned_model() {
    let (web, _, _) = chain("decider_decisions");
    let stub = Stub::start(vec![Reply::ok(verdict(valid_answers()))]);

    let args = ["decide", "--decider"];
    let (stdout, stderr, ok) = meada(&web, &args, &decisions(&stub), "", Some(&stub));

    assert!(ok, "{stderr}");
    assert_golden("chain-web.decider.decisions.en.txt", &stdout);
    let file = written(&web).expect("the file is written");
    assert_golden("chain-web.decisions.decisions.toml", &file);
    let requests = stub.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/api/alpha/decisions")
    );
    let bearer = format!("Bearer {KEY}");
    assert_eq!(request.header("authorization"), Some(bearer.as_str()));
    let body = request.json();
    assert_eq!(
        body["provider"],
        serde_json::json!({"zdr": true, "data_collection": "deny"})
    );
    let names: Vec<_> = body["questions"].as_object().unwrap().keys().collect();
    assert_eq!(names, ["item1", "item2"]);
    let (cold, _, _) = chain("decider_decisions_cold");
    fs::write(cold.join("meada.decisions.toml"), &file).unwrap();
    let export = Engine::open(&cold).unwrap().export().unwrap();
    assert_golden(
        "chain-web.decided-decisions.export.json",
        &without_processes(&export),
    );
}

#[test]
fn a_decisions_suggestion_below_the_threshold_prints_its_confidence_too() {
    let (web, _, _) = chain("decider_decisions_min_p");
    let stub = Stub::start(vec![Reply::ok(verdict(valid_answers()))]);

    let args = ["decide", "--decider", "--min-p", "0.7"];
    let (stdout, stderr, ok) = meada(&web, &args, &decisions(&stub), "", Some(&stub));

    assert!(ok, "{stderr}");
    assert!(
        stdout.contains(&format!(
            "{TRACK}\nsuggestion, not written: example.com/chain/catalog POST /api/events \
             (p=0.62, confidence 0.40, below --min-p 0.70)\n"
        )),
        "{stdout}"
    );
    assert!(!written(&web).unwrap().contains(TRACK));
}

#[test]
fn a_provider_refusal_of_the_data_retention_preferences_writes_nothing_and_is_not_retried() {
    let (web, _, _) = chain("decider_refusal");
    let refusal =
        r#"{"error": {"code": 404, "message": "No endpoints found matching your data policy"}}"#;
    let stub = Stub::start(vec![
        Reply::status(404, refusal),
        Reply::ok(verdict(valid_answers())),
    ]);

    let args = ["decide", "--decider"];
    let (stdout, stderr, ok) = meada(&web, &args, &decisions(&stub), "", Some(&stub));

    assert!(!ok);
    assert!(stderr.contains("2 item(s) failed"), "{stderr}");
    for item in [HEALTH, TRACK] {
        let report = format!(
            "{item}\nrequest failed: http status: 404: No endpoints found matching your data \
             policy\n"
        );
        assert!(stdout.contains(&report), "{stdout}");
    }
    assert!(written(&web).is_none());
    let requests = stub.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].json()["provider"],
        serde_json::json!({"zdr": true, "data_collection": "deny"})
    );
}

#[test]
fn a_key_escaped_in_an_error_message_reaches_no_output() {
    let (web, _, _) = chain("decider_escaped_key");
    let escaped = KEY.replace('&', "\\u0026");
    let body = format!(r#"{{"error": {{"code": 401, "message": "bad key {escaped}"}}}}"#);
    let stub = Stub::start(vec![Reply::status(401, &body)]);

    let args = ["decide", "--decider"];
    let (stdout, _, ok) = meada(&web, &args, &decisions(&stub), "", Some(&stub));

    assert!(!ok);
    assert!(
        stdout.contains("request failed: http status: 401: bad key <hidden>\n"),
        "{stdout}"
    );
}

#[test]
fn a_malformed_decisions_answer_fails_its_item_or_the_whole_response() {
    let item2 = || choice("1", 0.4, serde_json::json!({"1": 0.62, "2": 0.38}));
    let one =
        |item1: serde_json::Value| verdict(serde_json::json!({"item1": item1, "item2": item2()}));
    let mut no_confidence = choice("2", 0.8, serde_json::json!({"1": 0.1, "2": 0.9}));
    no_confidence.as_object_mut().unwrap().remove("confidence");
    let mut rationale = choice("2", 0.8, serde_json::json!({"1": 0.1, "2": 0.9}));
    rationale["rationale"] = "because".into();
    let mut warnings = verdict(valid_answers());
    warnings["warnings"] = serde_json::json!([]);
    let mut extra = valid_answers();
    extra["item3"] = item2();
    let mut no_model = verdict(valid_answers());
    no_model.as_object_mut().unwrap().remove("model");
    let mut scored = choice("2", 0.8, serde_json::json!({"1": 0.1, "2": 0.9}));
    scored["type"] = "score".into();

    let cases = [
        (
            "sum below one",
            one(choice("2", 0.8, serde_json::json!({"1": 0.2, "2": 0.7}))),
            "sum to 0.9",
            false,
        ),
        (
            "key outside the candidates",
            one(choice("2", 0.8, serde_json::json!({"2": 0.9, "3": 0.1}))),
            "`3` is not an offered key",
            false,
        ),
        (
            "choice outside the candidates",
            one(choice("3", 0.8, serde_json::json!({"1": 0.5, "2": 0.5}))),
            "choice `3` is not one of the offered keys",
            false,
        ),
        (
            "probability outside zero to one",
            one(choice("2", 0.8, serde_json::json!({"1": -0.1, "2": 1.1}))),
            "probability -0.1 is not between 0 and 1",
            false,
        ),
        (
            "confidence outside zero to one",
            one(choice("2", 1.5, serde_json::json!({"1": 0.1, "2": 0.9}))),
            "confidence 1.5 is not between 0 and 1",
            false,
        ),
        (
            "no probability for the choice",
            one(choice("2", 0.8, serde_json::json!({"1": 1.0}))),
            "no probability for the choice `2`",
            false,
        ),
        ("not a choice", one(scored), "type `score`", false),
        (
            "no answer for an item",
            verdict(serde_json::json!({"item2": item2()})),
            "no answer",
            false,
        ),
        (
            "missing field",
            one(no_confidence),
            "missing field `confidence`",
            true,
        ),
        (
            "unknown field in an answer",
            one(rationale),
            "unknown field `rationale`",
            true,
        ),
        (
            "unknown field in the response",
            warnings,
            "unknown field `warnings`",
            true,
        ),
        (
            "answer to an unknown question",
            verdict(extra),
            "`item3`",
            true,
        ),
        ("no model", no_model, "missing field `model`", true),
    ];

    for (name, response, reason, whole) in cases {
        let (web, _, _) = chain(&format!("decider_bad_decisions_{}", name.replace(' ', "_")));
        let stub = Stub::start(vec![Reply::ok(response)]);

        let args = ["decide", "--decider"];
        let (stdout, stderr, ok) = meada(&web, &args, &decisions(&stub), "", Some(&stub));

        assert!(!ok, "{name}");
        let failing = if whole {
            &[HEALTH, TRACK][..]
        } else {
            &[HEALTH]
        };
        let summary = format!("{} item(s) failed", failing.len());
        assert!(stderr.contains(&summary), "{name}: {stderr}");
        for item in failing {
            let report = format!("{item}\ninvalid answer: ");
            let at = (stdout.find(&report)).unwrap_or_else(|| panic!("{name}: {stdout}"));
            let line = stdout[at + report.len()..].lines().next().unwrap();
            assert!(line.contains(reason), "{name}: {stdout}");
        }
        let file = written(&web);
        assert!(
            !file.as_deref().unwrap_or_default().contains(HEALTH),
            "{name}"
        );
        assert_eq!(
            file.is_some_and(|f| f.contains(TRACK)),
            !whole,
            "{name}: {stdout}"
        );
    }
}

#[test]
fn the_next_request_sees_the_previous_answer_and_a_retry_only_sends_open_items() {
    let (web, _, _) = chain("decider_save_each");
    let file = web.join("meada.decisions.toml");
    let (seen, observed) = std::sync::mpsc::channel();
    let probe = file.clone();
    let stub = Stub::observed(
        vec![
            Reply::chat("local/test-model", answer("2", 0.9)),
            Reply::status(500, "stop"),
        ],
        move |n| {
            if n == 2 {
                seen.send(fs::read(&probe).ok()).unwrap();
            }
        },
    );
    let run = |stub: &Stub| meada(&web, &["decide", "--decider"], &chat(stub), "", Some(stub));
    let (out, error, ok) = run(&stub);
    assert!(!ok && error.contains("1 item(s) failed"), "{out}\n{error}");
    assert_eq!(stub.requests().len(), 2);
    let bytes = fs::read(&file).unwrap();
    let during = observed
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap()
        .unwrap();
    assert_eq!(during, bytes);
    let first = toml::from_str::<toml::Table>(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let rows = first["decision"].as_array().unwrap();
    assert!(matches!(rows.as_slice(), [only] if only["call"].as_str() == Some(HEALTH)));

    let next = Stub::start(vec![Reply::chat("local/test-model", answer("1", 0.9))]);
    let (out, error, ok) = run(&next);
    assert!(ok && error.is_empty(), "{out}\n{error}");
    let requests = next.requests();
    assert!(matches!(requests.as_slice(), [only] if only.body == stub.requests()[1].body));
    let resumed = fs::read(&file).unwrap();
    let (cold, _, _) = chain("decider_save_each_uninterrupted");
    let full = Stub::start(vec![
        Reply::chat("local/test-model", answer("2", 0.9)),
        Reply::chat("local/test-model", answer("1", 0.9)),
    ]);
    let (out, error, ok) = meada(
        &cold,
        &["decide", "--decider"],
        &chat(&full),
        "",
        Some(&full),
    );
    assert!(
        ok && error.is_empty() && out.contains("wrote 2 decisions"),
        "{out}\n{error}"
    );
    assert_eq!(
        resumed,
        fs::read(cold.join("meada.decisions.toml")).unwrap()
    );
    assert!(fs::read_dir(&web).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("decisions.toml.tmp")
    }));
}

#[cfg(unix)]
#[test]
fn an_unwritable_repository_fails_before_contacting_the_decider() {
    use std::os::unix::fs::PermissionsExt;
    let (web, _, _) = chain("decider_unwritable");
    Engine::open(&web).unwrap().refresh().unwrap();
    let mode = fs::metadata(&web).unwrap().permissions();
    fs::set_permissions(&web, fs::Permissions::from_mode(0o555)).unwrap();
    let probe = web.join("write-probe");
    if fs::File::create(&probe).is_ok() {
        fs::set_permissions(&web, mode).unwrap();
        fs::remove_file(probe).unwrap();
        return;
    }
    let stub = Stub::start(vec![]);
    let (out, error, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&stub),
        "",
        Some(&stub),
    );
    fs::set_permissions(&web, mode).unwrap();
    assert!(!ok && out.is_empty(), "{out}\n{error}");
    assert!(
        error.contains("<repo>/meada.decisions.toml.tmp."),
        "{error}"
    );
    assert!(stub.requests().is_empty());
    assert!(!web.join("meada.decisions.toml").exists());
}

#[test]
fn a_failed_second_save_keeps_the_first_answer() {
    let (web, _, _) = chain("decider_failed_second_save");
    let probe = web.join(".meada/decisions.lock");
    let file = web.join("meada.decisions.toml");
    let snapshot = file.clone();
    let (send, seen) = std::sync::mpsc::channel();
    let stub = Stub::observed(
        vec![
            Reply::chat("local/test-model", answer("2", 0.9)),
            Reply::chat("local/test-model", answer("1", 0.9)),
        ],
        move |n| {
            if n == 2 {
                send.send(fs::read(&snapshot).ok()).unwrap();
                fs::remove_file(&probe).unwrap();
                fs::create_dir(&probe).unwrap();
            }
        },
    );
    let (_, error, ok) = meada(
        &web,
        &["decide", "--decider"],
        &chat(&stub),
        "",
        Some(&stub),
    );
    assert!(
        !ok && error.contains("<repo>/.meada/decisions.lock"),
        "{error}"
    );
    assert_eq!(stub.requests().len(), 2);
    let during = seen
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap()
        .unwrap();
    assert_eq!(fs::read(file).unwrap(), during);
    assert!(std::str::from_utf8(&during).unwrap().contains(HEALTH));
}

#[test]
fn both_protocols_select_the_documented_operation_with_its_model_and_probability() {
    for protocol in ["chat", "decisions"] {
        let (web, _, catalog) = chain(&format!("decider_document_{protocol}"));
        fs::remove_file(catalog.join("app/api/health/route.ts")).unwrap();
        fs::write(catalog.join("openapi.yaml"), "openapi: 3.0.3\npaths:\n  /api/health:\n    get: {responses: {'200': {description: ok}}}\n").unwrap();
        let operation = "example.com/chain/catalog::openapi.yaml::GET /api/health";
        let graph: serde_json::Value =
            serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
        let item = graph["open_items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["call"] == HEALTH)
            .unwrap();
        assert_eq!(
            item["candidate_documents"]["example.com/chain/catalog::http::GET::/api/health"],
            serde_json::json!([operation])
        );
        let reply = if protocol == "chat" {
            Reply::chat("local/document-model", answer("1", 0.92))
        } else {
            Reply::ok(verdict(
                serde_json::json!({"item1": choice("1", 0.89, serde_json::json!({"1":0.92,"2":0.08}))}),
            ))
        };
        let stub = Stub::start(vec![reply]);
        let env = if protocol == "chat" {
            chat(&stub)
        } else {
            decisions(&stub)
        };
        let (preview, err, ok) = meada(
            &web,
            &["decide", "--decider", "--item", HEALTH, "--show-request"],
            &env,
            "",
            Some(&stub),
        );
        assert!(
            ok && preview.contains("documented HTTP contract") && preview.contains(operation),
            "{preview} {err}"
        );
        let (out, err, ok) = meada(
            &web,
            &["decide", "--decider", "--item", HEALTH],
            &env,
            "",
            Some(&stub),
        );
        assert!(ok, "{out} {err}");
        let file: toml::Value = toml::from_str(&written(&web).unwrap()).unwrap();
        let d = &file["decision"][0];
        let by = if protocol == "chat" {
            "local/document-model"
        } else {
            "typesafe/jev-1.13-20260301"
        };
        assert_eq!(d["document"].as_str(), Some(operation));
        assert!(d.get("site").is_none());
        assert_eq!(d["by"].as_str(), Some(by));
        assert_eq!(d["p"].as_float(), Some(0.92));
        let after: serde_json::Value =
            serde_json::from_str(&Engine::open(&web).unwrap().export().unwrap()).unwrap();
        let health = |graph: &serde_json::Value| {
            (graph["links"].as_array().unwrap().iter())
                .filter(|l| l["consumer"] == HEALTH)
                .cloned()
                .collect::<Vec<_>>()
        };
        let (chosen, others): (Vec<_>, Vec<_>) =
            (health(&after).into_iter()).partition(|l| l.get("by").is_some());
        assert!(
            matches!(chosen.as_slice(), [l] if l["document"] == operation && l["provider"] == operation && l["level"] == "suggested" && l["by"] == by && l["p"] == 0.92),
            "{chosen:?}"
        );
        let mut before = health(&graph);
        before.retain(|l| l["provider"] != operation);
        assert_eq!(others, before, "a model's choice takes nothing out");
    }
}

#[test]
fn both_protocols_bind_each_number_to_its_handler_and_model_tier() {
    for protocol in ["chat", "decisions"] {
        for pick in [1, 2] {
            let repo = fixture_repo(
                &format!("decider_same_target_{protocol}_{pick}"),
                "base-url-mono",
                Some("https://example.com/acme/mono.git"),
            );
            std::fs::write(
                repo.join("web/src/probe.ts"),
                "import {runJob} from './api';\nexport function probe() { return runJob(); }\n",
            )
            .unwrap();
            let id = "example.com/acme/mono::web/src/api.ts::runJob::fetch#0";
            let (file, provider) = if pick == 1 {
                ("svc-b/routes.go", "Routes.run")
            } else {
                ("svc-c/main.go", "run")
            };
            let selected = format!("example.com/acme/mono::{file}::{provider}");
            let reply = if protocol == "chat" {
                Reply::chat("local/offer-model", answer(&pick.to_string(), 0.92))
            } else {
                let probabilities = if pick == 1 {
                    serde_json::json!({"1":0.92,"2":0.08})
                } else {
                    serde_json::json!({"1":0.08,"2":0.92})
                };
                Reply::ok(verdict(
                    serde_json::json!({"item1":choice(&pick.to_string(),0.89,probabilities)}),
                ))
            };
            let stub = Stub::start(vec![reply]);
            let env = if protocol == "chat" {
                chat(&stub)
            } else {
                decisions(&stub)
            };
            let (preview, err, ok) = meada(
                &repo,
                &["decide", "--decider", "--item", id, "--show-request"],
                &env,
                "",
                Some(&stub),
            );
            assert!(
                ok && preview.contains("svc-b/routes.go")
                    && preview.contains("svc-c/main.go")
                    && preview.contains("Compose service"),
                "{preview} {err}"
            );
            let (out, err, ok) = meada(
                &repo,
                &["decide", "--decider", "--item", id],
                &env,
                "",
                Some(&stub),
            );
            assert!(ok, "{out} {err}");
            let saved: toml::Value = toml::from_str(&written(&repo).unwrap()).unwrap();
            let d = &saved["decision"][0];
            let by = if protocol == "chat" {
                "local/offer-model"
            } else {
                "typesafe/jev-1.13-20260301"
            };
            assert_eq!(d["site"].as_str(), Some(selected.as_str()));
            assert_eq!(d["by"].as_str(), Some(by));
            assert_eq!(d["p"].as_float(), Some(0.92));
            let e: serde_json::Value =
                serde_json::from_str(&Engine::open(&repo).unwrap().export().unwrap()).unwrap();
            let links: Vec<_> = e["links"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|l| l["consumer"] == id)
                .collect();
            assert_eq!(links.len(), 2, "{links:?}");
            let (chosen, others): (Vec<_>, Vec<_>) =
                links.into_iter().partition(|l| l["provider"] == selected);
            assert_eq!(chosen[0]["level"], "suggested");
            assert_eq!(chosen[0]["by"], by);
            assert_eq!(chosen[0]["p"], 0.92);
            assert_eq!(others[0]["level"], "ambiguous");
            assert!(others[0].get("by").is_none(), "{others:?}");
            let affected = crate::common::of_files(&repo, &[file]);
            let dependent =
                crate::common::in_repo(&affected, "example.com/acme/mono", "web/src/probe.ts")
                    .unwrap();
            assert_eq!(dependent["tier"], "model", "{dependent}");
            assert!(
                e["open_items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|i| i["call"] == id),
                "a model's choice leaves the item open"
            );
        }
    }
}
