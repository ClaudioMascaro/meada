//! The integration tests, one module per subject (`docs/agents/map/tests.md`), in one binary so
//! `cargo test` links it once instead of once per subject.

mod common;

mod affected;
mod alerts;
mod asyncapi;
mod aws;
mod aws_sdk;
mod aws_workloads;
mod azure;
mod azure_sdk;
mod base_url;
mod benchmark;
mod builders;
mod cargo;
mod channel_clients;
mod channel_queries;
mod channels;
mod channels_jobs;
mod chart_code;
mod ci;
mod ci_calls;
mod ci_orphans;
mod ci_owned;
mod ci_permissions;
mod ci_program;
mod ci_run;
mod ci_served;
mod ci_uses;
mod cli;
mod community_queries;
mod config_uses;
mod config_values;
mod conformance;
mod crossplane;
mod custom_iac;
mod decide;
mod decider;
mod decisions;
mod decorations;
mod deploy_fetch;
mod docs;
mod documents;
mod drift;
mod duplicates;
mod environment;
mod field_flow;
mod freshness;
mod gateway;
mod gcp;
mod gcp_sdk;
mod generations;
mod github_app;
mod gopkg;
mod grammar;
mod helm_env;
mod helm_images;
mod hostile;
mod http_bases;
mod http_iac;
mod iac;
mod iac_http_routes;
mod image_code;
mod images;
mod index;
mod indexed_commit;
mod items;
mod jvmpkg;
mod kafka_env;
mod kafka_lock;
mod kafkajs_classes;
mod kotlinpkg;
mod kubernetes;
mod lockfile;
mod manifest;
mod mcp;
mod nugetpkg;
mod oidc;
mod overloads;
mod packages;
mod partial;
mod patterns;
mod postgres;
mod processes;
mod provision;
mod pypi;
mod query;
mod refresh_lock;
mod resources;
mod self_index;
mod server;
mod serving;
mod snapshot;
mod stale;
mod swiftpkg;
mod test_routes;
mod test_services;
mod trace;
mod ts_library_receivers;
mod ts_receivers;
mod ui;
mod urls;
mod uses;
mod wide;
mod workspace;
mod xlang;

/// A file or directory here left out of the list above would never compile or run.
#[test]
fn every_file_here_is_a_module() {
    let main = std::fs::read_to_string("tests/it/main.rs").unwrap();
    for entry in std::fs::read_dir("tests/it").unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let module = name.strip_suffix(".rs").unwrap_or(&name);
        if module != "main" {
            assert!(main.contains(&format!("\nmod {module};\n")), "{name}");
        }
    }
}
