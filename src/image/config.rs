use super::evaluated;

// ponytail: a file's repeated long key paths cannot expand its stored image facts without bound.
const IMAGE_STORED_MAX: usize = 4 * crate::lang::MAX_BYTES;
use crate::config_values;
use crate::document::events::{self, Step, Syntax};
use crate::iac::actions::run;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Summary {
    pub builders: Vec<Builder>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub built: Vec<Built>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<Refused>,
    pub runners: Vec<Runner>,
    #[serde(default)]
    pub code: Vec<super::code::Code>,
    /// Compose builder locations whose Dockerfile reads no local inputs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_only: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub envs: Vec<ChartEnv>,
    /// Sibling environments of the chart this values file belongs to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chart: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_chart_status: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete_routes: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete_images: bool,
    #[serde(skip)]
    bytes: usize,
}

#[derive(Serialize, Deserialize)]
pub(super) struct ChartEnv {
    pub key: String,
    pub line: usize,
    pub entries: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Built {
    pub at: String,
    pub dockerfile: String,
    pub paths: Vec<String>,
    pub inferred: bool,
    pub reason: String,
    pub missing: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Refused {
    pub at: String,
    pub why: Why,
}
#[derive(Serialize, Deserialize)]
pub(super) enum Why {
    NoImageInput(String),
    NoDockerfile(String),
}

#[derive(Serialize, Deserialize)]
pub(super) struct Builder {
    /// Index in the same summary's shared Dockerfile footprints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint: Option<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub template: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dockerfile: Option<String>,
    pub image: String,
    pub at: String,
    pub inferred: bool,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Runner {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared: Option<String>,
    pub image: String,
    pub key: String,
    pub line: usize,
}

pub(super) fn is_file(path: &str) -> bool {
    legacy_file(path) || crate::iac::is_source(path) || crate::iac::cloudformation::is_source(path)
}

fn legacy_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    named_file(path)
        || (crate::config_values::helm_values(name)
            && (name.ends_with(".yaml") || name.ends_with(".yml")))
}

pub(crate) fn named_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    (path.starts_with(".github/workflows/") && (path.ends_with(".yml") || path.ends_with(".yaml")))
        || crate::iac::compose::is_file(path)
        || matches!(
            name,
            "skaffold.yaml" | "skaffold.yml" | "pom.xml" | "build.gradle" | "build.gradle.kts"
        )
}

fn builder(out: &mut Summary, image: &str, at: &str, inferred: bool) {
    let cost = image
        .len()
        .saturating_add(at.len().saturating_mul(2))
        .saturating_add(128);
    if out.bytes.saturating_add(cost) > IMAGE_STORED_MAX {
        return;
    }
    if let Some(image) = evaluated(image) {
        out.bytes += cost;
        out.builders.push(Builder {
            footprint: None,
            template: false,
            context: None,
            dockerfile: None,
            inferred: inferred || image.contains('*'),
            image,
            at: at.into(),
        });
    }
}

pub(super) fn read(
    path: &str,
    src: &[u8],
    root: &Path,
    facts: &crate::contract::ConfigFacts<'_>,
) -> Summary {
    let mut out = Summary::default();
    if src.len() > crate::lang::MAX_BYTES {
        return out;
    }
    for node in facts.nodes {
        let room = IMAGE_STORED_MAX - out.bytes;
        let codes = match super::code::checked(root, node, room) {
            Some(code) => vec![code],
            None => match super::dockerfile::executions(root, node, room) {
                super::dockerfile::Compose::Code(codes) => codes,
                super::dockerfile::Compose::ImageOnly => {
                    let at = format!("{}#{}.image", node.path, node.block);
                    if at.len() <= room {
                        out.bytes += at.len();
                        out.image_only.push(at);
                    }
                    continue;
                }
            },
        };
        for code in codes {
            out.bytes += code.address.len() + code.root.len() + code.path.len() + code.reason.len();
            out.code.push(code);
        }
    }
    let templates = &facts.declared.builders;
    let yaml = path.ends_with(".yaml") || path.ends_with(".yml");
    if !legacy_file(path) && (templates.is_empty() || !yaml) {
        return out;
    }
    if path.ends_with("pom.xml") {
        maven(path, src, &mut out);
        return out;
    }
    if path.ends_with("build.gradle") || path.ends_with("build.gradle.kts") {
        for image in super::jib::gradle(src) {
            builder(&mut out, &image, &format!("{path}#jib.to.image"), false);
        }
        return out;
    }
    let values = config_values::helm_values(path.rsplit('/').next().unwrap_or(path));
    let mut image_lines = std::collections::BTreeMap::new();
    let mut line_budget = IMAGE_STORED_MAX;
    let mut key_lines = std::collections::BTreeMap::new();
    let prefixes = prefixes(&facts.declared.helm_env);
    let longest = facts
        .declared
        .helm_env
        .iter()
        .map(String::len)
        .max()
        .unwrap_or(0);
    let Ok(docs) = events::read(Syntax::of(path), src, |s| {
        if values && line_budget > 0 {
            let key = config_values::key_path(s.path);
            let cost = key.len() + 64;
            if cost <= line_budget {
                line_budget -= cost;
                image_lines.entry((s.document, key)).or_insert(s.line);
            }
        }
        if s.document == 0 && !prefixes.is_empty() {
            key_line((&prefixes, longest), s.path, s.line, &mut key_lines);
        }
    }) else {
        return out;
    };
    if yaml && !templates.is_empty() {
        for call in super::builder::calls(
            path,
            &docs,
            templates,
            IMAGE_STORED_MAX.saturating_sub(out.bytes),
        ) {
            out.bytes += 128
                + call.at.len() * 2
                + call.image.as_ref().map_or_else(String::len, String::len)
                + call.context.as_ref().map_or(0, String::len)
                + call.dockerfile.as_ref().map_or(0, String::len);
            match call.image {
                Ok(image) => out.builders.push(Builder {
                    footprint: None,
                    image,
                    at: call.at,
                    inferred: call.inferred,
                    template: true,
                    context: call.context,
                    dockerfile: call.dockerfile,
                }),
                Err(name) => out.refused.push(Refused {
                    at: call.at,
                    why: Why::NoImageInput(name),
                }),
            }
        }
    }
    if values {
        chart_values(
            root,
            path,
            &docs,
            facts.declared,
            &key_lines,
            &image_lines,
            &mut out,
        );
    }
    let Some(doc) = docs.first() else {
        return out;
    };
    let name = path.rsplit('/').next().unwrap_or(path);
    if path.starts_with(".github/workflows/") {
        workflow(path, doc, &mut out);
    }
    if matches!(name, "skaffold.yaml" | "skaffold.yml") {
        for (document, doc) in docs.iter().enumerate() {
            let prefix = if docs.len() > 1 {
                format!("[{document}].")
            } else {
                String::new()
            };
            for (i, artifact) in doc
                .get("build")
                .and_then(|v| v.get("artifacts"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                if let Some(image) = artifact.get("image").and_then(Value::as_str) {
                    builder(
                        &mut out,
                        image,
                        &format!("{path}#{prefix}build.artifacts[{i}].image"),
                        false,
                    );
                }
            }
        }
    }
    let mut footprints = std::collections::HashMap::new();
    for b in &mut out.builders {
        let (Some(context), Some(file)) = (&b.context, &b.dockerfile) else {
            continue;
        };
        let input = (&b.at, context, file);
        if let Some(index) = footprints.get(&input) {
            b.footprint = *index;
            continue;
        }
        match super::dockerfile::built(root, &b.at, context, file) {
            Ok(row) => {
                let cost: usize = row
                    .paths
                    .iter()
                    .chain(&row.missing)
                    .map(|s| s.len() + 8)
                    .sum::<usize>()
                    + row.at.len()
                    + row.dockerfile.len()
                    + row.reason.len()
                    + 128;
                if cost <= IMAGE_STORED_MAX.saturating_sub(out.bytes) {
                    out.bytes += cost;
                    b.footprint = Some(out.built.len());
                    out.built.push(row);
                }
            }
            Err(why) => out.refused.push(Refused {
                at: b.at.clone(),
                why,
            }),
        }
        footprints.insert(input, b.footprint);
    }
    out
}

fn prefixes(keys: &[String]) -> std::collections::HashMap<&str, bool> {
    let mut out = std::collections::HashMap::new();
    for key in keys {
        for (at, _) in key.match_indices('.') {
            out.entry(&key[..at]).or_insert(false);
        }
        out.insert(key.as_str(), true);
    }
    out
}

fn key_line(
    (prefixes, longest): (&std::collections::HashMap<&str, bool>, usize),
    steps: &[Step],
    line: usize,
    lines: &mut std::collections::BTreeMap<String, usize>,
) {
    let mut prefix = String::new();
    for step in &steps[..steps.len().saturating_sub(1)] {
        let Step::Key(key) = step else {
            return;
        };
        if !prefix.is_empty() {
            prefix.push('.');
        }
        if prefix.len() + key.len() > longest {
            return;
        }
        prefix.push_str(key);
        match prefixes.get(prefix.as_str()) {
            None => return,
            Some(true) => {
                lines.entry(prefix.clone()).or_insert(line);
            }
            Some(false) => {}
        }
    }
}

pub(super) fn environment(name: &str) -> Option<Option<&str>> {
    let stem = name
        .strip_suffix(".yaml")
        .or_else(|| name.strip_suffix(".yml"))?;
    match stem.strip_prefix("values-") {
        Some(env) if !env.is_empty() => Some(Some(env)),
        Some(_) => None,
        None => (stem == "values").then_some(None),
    }
}

fn chart_values(
    root: &Path,
    path: &str,
    docs: &[Value],
    declared: &crate::contract::Declared,
    key_lines: &std::collections::BTreeMap<String, usize>,
    image_lines: &std::collections::BTreeMap<(usize, String), usize>,
    out: &mut Summary,
) {
    use super::chart;
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let at = |n: &str| {
        if dir.is_empty() {
            n.to_owned()
        } else {
            format!("{dir}/{n}")
        }
    };
    let yaml = |f: &str| {
        let bytes = crate::contract::read(root, f)?;
        let docs = events::read(Syntax::of(f), &bytes, |_| {}).ok()?;
        Some(
            docs.into_iter()
                .next()
                .unwrap_or_else(|| Value::Object(Default::default())),
        )
    };
    let chart_file = at("Chart.yaml");
    let chart_doc = environment(name).and_then(|_| yaml(&chart_file));
    let scopes = chart_doc.as_ref().map(chart::scopes).unwrap_or_default();
    let parent = dir
        .rsplit_once("/charts/")
        .map(|(parent, _)| format!("{parent}/Chart.yaml"))
        .or_else(|| dir.strip_prefix("charts/").map(|_| "Chart.yaml".to_owned()));
    let vendored = parent
        .as_ref()
        .is_some_and(|p| crate::contract::probe(root, p) == crate::contract::Probe::File);
    let library = chart_doc.as_ref().is_some_and(|c| c["type"] == "library");
    let active = chart_doc.is_some() && !vendored && !library;
    let mut base = None;
    if chart_doc.is_some() {
        let listed = crate::contract::list(root, dir).unwrap_or_default();
        let files = listed
            .iter()
            .filter(|(_, kind)| *kind == crate::contract::Probe::File);
        let base_path = files
            .clone()
            .find(|(n, _)| environment(n) == Some(None))
            .map(|(n, _)| at(n));
        out.chart = files
            .filter(|(n, _)| environment(n).is_some_and(|e| e.is_some()))
            .map(|(n, _)| at(n))
            .collect();
        if out.chart.is_empty() {
            out.chart.extend(base_path.clone());
        }
        if !out.chart.iter().any(|f| f == path) {
            out.chart.clear();
        } else if let Some(f) = base_path.filter(|p| p != path) {
            base = yaml(&f);
            if base.is_none() {
                out.chart.clear();
            }
        }
    }
    let listing_bytes = out.chart.iter().map(|p| p.len() * 2 + 16).sum::<usize>();
    if listing_bytes > IMAGE_STORED_MAX.saturating_sub(out.bytes) {
        out.incomplete_routes = active;
        out.chart.clear();
    } else {
        out.bytes += listing_bytes;
    }
    let empty = Value::Object(Default::default());
    let doc = docs.first().unwrap_or(&empty);
    let over = (!out.chart.is_empty() && base.is_some()).then(|| chart::merged(base.as_ref(), doc));
    if active && !out.chart.is_empty() {
        chart_envs(
            over.as_ref().unwrap_or(doc),
            &scopes,
            &declared.helm_env,
            key_lines,
            out,
        );
    }
    out.skip_chart_status = !out.chart.is_empty() && !active;
    let keys = if active {
        declared.helm_image.as_slice()
    } else {
        &[]
    };
    if !out.chart.is_empty() && active {
        match chart::hosts(
            over.as_ref().unwrap_or(doc),
            &scopes,
            &declared.helm_host,
            IMAGE_STORED_MAX.saturating_sub(out.bytes),
        ) {
            Some(hosts) => out.hosts = hosts,
            None => out.incomplete_routes = true,
        }
        out.bytes += out
            .hosts
            .iter()
            .map(|(scope, host)| chart::host_bytes(scope, host))
            .sum::<usize>();
    }
    for (n, value) in docs
        .iter()
        .chain((docs.is_empty()).then_some(&empty))
        .enumerate()
    {
        let value = if n == 0 {
            over.as_ref().unwrap_or(value)
        } else {
            value
        };
        let (images, truncated) = chart::images(
            value,
            &scopes,
            keys,
            IMAGE_STORED_MAX.saturating_sub(out.bytes),
        );
        out.incomplete_images |= truncated;
        for row in images {
            let key = if docs.len() > 1 {
                config_values::prefixed(n, &row.key)
            } else {
                row.key.clone()
            };
            let line = image_lines.get(&(n, row.key)).copied().unwrap_or(1);
            let cost = 192
                + key.len() * 2
                + row.image.len()
                + row.scope.len()
                + row.declared.as_ref().map_or(0, String::len);
            if cost > IMAGE_STORED_MAX.saturating_sub(out.bytes) {
                out.incomplete_images = true;
                break;
            }
            out.bytes += cost;
            out.runners.push(Runner {
                image: row.image,
                key,
                line,
                scope: row.scope,
                declared: row.declared,
            });
        }
    }
}

fn chart_envs(
    doc: &Value,
    scopes: &[String],
    keys: &[String],
    lines: &std::collections::BTreeMap<String, usize>,
    out: &mut Summary,
) {
    let (mut envs, mut bytes) = (Vec::new(), out.bytes);
    for key in keys {
        let mut vars = std::collections::BTreeMap::new();
        let mut present = false;
        for (_, val) in super::chart::at_key(doc, scopes, key) {
            if let Some(entries) = entries(val) {
                present = true;
                for (name, value) in entries {
                    vars.entry(name)
                        .and_modify(|v: &mut Option<String>| {
                            if v.as_ref() != Some(&value) {
                                *v = None;
                            }
                        })
                        .or_insert(Some(value));
                }
            }
        }
        if !present {
            continue;
        }
        let entries: Vec<_> = vars
            .into_iter()
            .filter_map(|(n, v)| Some((n, v?)))
            .collect();
        let cost: usize = (entries.iter())
            .map(|(name, value)| name.len() + value.len() + 8)
            .sum::<usize>()
            + key.len();
        bytes = bytes.saturating_add(cost);
        if bytes > IMAGE_STORED_MAX {
            out.incomplete_routes = true;
            return;
        }
        envs.push(ChartEnv {
            key: key.clone(),
            line: lines.get(key).copied().unwrap_or(1),
            entries,
        });
    }
    if !envs.is_empty() {
        (out.bytes, out.envs) = (bytes, envs);
    }
}

fn entries(val: &Value) -> Option<Vec<(String, String)>> {
    let scalar = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    };
    if let Some(map) = val.as_object() {
        return Some(
            map.iter()
                .filter_map(|(k, v)| Some((k.clone(), scalar(v)?)))
                .collect(),
        );
    }
    let mut values = std::collections::BTreeMap::new();
    for item in val.as_array()? {
        let Some(name) = item["name"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let value = item
            .get("valueFrom")
            .is_none()
            .then(|| scalar(&item["value"]))
            .flatten();
        values
            .entry(name)
            .and_modify(|v| *v = None)
            .or_insert(value);
    }
    Some(
        values
            .into_iter()
            .filter_map(|(n, v)| Some((n.into(), v?)))
            .collect(),
    )
}

fn workflow(path: &str, doc: &Value, out: &mut Summary) {
    let rebound = (doc.get("jobs").and_then(Value::as_object).into_iter())
        .flat_map(|jobs| jobs.values())
        .flat_map(|job| job.get("steps").and_then(Value::as_array))
        .flatten()
        .filter_map(|step| step.get("run").and_then(Value::as_str))
        .any(|script| run::rebound(script).contains("KO_DOCKER_REPO"));
    for (job, value) in doc
        .get("jobs")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        for (index, step) in value
            .get("steps")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let shell = step.get("shell").or_else(|| {
                [value, doc]
                    .into_iter()
                    .find_map(|scope| scope.pointer("/defaults/run/shell"))
            });
            let known_shell = shell.is_none_or(|shell| {
                shell
                    .as_str()
                    .is_some_and(|shell| matches!(shell, "bash" | "sh"))
            });
            let commands = (step.get("run").and_then(Value::as_str))
                .filter(|script| known_shell && script.len() <= config_values::VALUE_MAX)
                .and_then(|script| run::commands(script, |_| None));
            for command in commands.iter().flatten() {
                let words: Option<Vec<&str>> = command.iter().map(|w| run::literal(w)).collect();
                let Some(words) = words else {
                    continue;
                };
                if !(3..=4).contains(&words.len())
                    || words[0] != "ko"
                    || !matches!(words[1], "build" | "publish")
                    || words[2..].iter().filter(|&&word| word == "--bare").count() != 1
                    || words[2..].iter().any(|word| {
                        *word != "--bare" && (word.starts_with('-') || word.contains("..."))
                    })
                {
                    continue;
                }
                let image = [step, value, doc]
                    .into_iter()
                    .find_map(|scope| scope.get("env").and_then(|v| v.get("KO_DOCKER_REPO")));
                if let Some(image) = image.and_then(Value::as_str).filter(|_| !rebound) {
                    let at = format!(
                        "{path}#{}",
                        config_values::key_path(&[
                            Step::Key("jobs".into()),
                            Step::Key(job.clone()),
                            Step::Key("steps".into()),
                            Step::Index(index),
                            Step::Key("run".into())
                        ])
                    );
                    builder(out, image, &at, false);
                    break;
                }
            }
            let action = step
                .get("uses")
                .and_then(Value::as_str)
                .unwrap_or("")
                .split('@')
                .next()
                .unwrap_or("");
            let key = match action {
                "docker/build-push-action" => "tags",
                "docker/metadata-action" => "images",
                _ => continue,
            };
            let Some(tags) = step
                .get("with")
                .and_then(|v| v.get(key))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let steps = [
                Step::Key("jobs".into()),
                Step::Key(job.clone()),
                Step::Key("steps".into()),
                Step::Index(index),
                Step::Key("with".into()),
                Step::Key(key.into()),
            ];
            let at = format!("{path}#{}", config_values::key_path(&steps));
            if key == "tags" {
                for tag in tags.split([',', '\n']).map(str::trim) {
                    let n = out.builders.len();
                    builder(out, tag, &at, false);
                    if let Some(b) = out.builders.get_mut(n) {
                        let input = &step["with"];
                        if input.get("build-contexts").is_none() {
                            let context = input
                                .get("context")
                                .map_or(Some("."), Value::as_str)
                                .and_then(super::builder::repo_path);
                            let dockerfile =
                                context.as_ref().and_then(|c| match input.get("file") {
                                    Some(v) => super::builder::repo_path(v.as_str()?),
                                    None => super::builder::repo_path(&format!("{c}/Dockerfile")),
                                });
                            if let (Some(context), Some(dockerfile)) = (context, dockerfile) {
                                let bytes = context.len() + dockerfile.len();
                                if bytes <= IMAGE_STORED_MAX.saturating_sub(out.bytes) {
                                    out.bytes += bytes;
                                    b.context = Some(context);
                                    b.dockerfile = Some(dockerfile);
                                }
                            }
                        }
                    }
                }
            } else {
                for line in tags.lines().map(str::trim) {
                    let fields = line.split(',').map(str::trim).collect::<Vec<_>>();
                    if fields.iter().skip(1).all(|f| !f.contains('='))
                        && !fields[0].starts_with("name=")
                    {
                        for image in fields {
                            builder(out, image, &at, false);
                        }
                    } else if fields.iter().skip(1).all(|f| *f == "enable=true") {
                        let image = fields[0].strip_prefix("name=").unwrap_or(fields[0]);
                        builder(out, image, &at, false);
                    }
                }
            }
        }
    }
}

fn maven(path: &str, src: &[u8], out: &mut Summary) {
    let Ok(text) = std::str::from_utf8(src) else {
        return;
    };
    if !crate::xml::within_limits(text) {
        return;
    }
    let options = roxmltree::ParsingOptions {
        nodes_limit: crate::xml::XML_NODES,
        ..Default::default()
    };
    let Ok(doc) = roxmltree::Document::parse_with_options(text, options) else {
        return;
    };
    for plugin in doc.descendants().filter(|n| n.has_tag_name("plugin")) {
        if plugin
            .ancestors()
            .any(|n| n.has_tag_name("pluginManagement") || n.has_tag_name("profiles"))
        {
            continue;
        }
        let child = |name| {
            plugin
                .children()
                .find(|n| n.has_tag_name(name))
                .and_then(|n| n.text())
        };
        if child("groupId") != Some("com.google.cloud.tools")
            || child("artifactId") != Some("jib-maven-plugin")
        {
            continue;
        }
        if let Some(image) = plugin
            .children()
            .find(|n| n.has_tag_name("configuration"))
            .and_then(|n| n.children().find(|n| n.has_tag_name("to")))
            .and_then(|n| n.children().find(|n| n.has_tag_name("image")))
            .and_then(|n| n.text())
        {
            builder(
                out,
                image,
                &format!("{path}#project.build.plugins.jib.configuration.to.image"),
                false,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_environment_past_the_storage_ceiling_is_dropped_whole() {
        let doc = serde_json::json!({
            "a": { "envs": { "T": "orders.created" } },
            "b": { "envs": { "U": "x".repeat(64) } },
        });
        let keys = ["a.envs".to_string(), "b.envs".to_string()];
        let stored = |bytes: usize| {
            let mut out = Summary {
                bytes,
                ..Default::default()
            };
            chart_envs(&doc, &[], &keys, &Default::default(), &mut out);
            (out.envs.len(), out.incomplete_routes)
        };
        assert_eq!(stored(0), (2, false));
        assert_eq!(stored(IMAGE_STORED_MAX - 40), (0, true));
    }

    #[test]
    fn many_image_keys_stop_at_the_storage_ceiling() {
        use std::fmt::Write;
        let mut values = format!("{}:\n", "k".repeat(200));
        for i in 0..10_000 {
            writeln!(values, "  svc{i}: {{image: {{repository: acme/web}}}}").unwrap();
        }
        let start = std::time::Instant::now();
        let summary = read(
            "values.yaml",
            values.as_bytes(),
            Path::new("."),
            &Default::default(),
        );
        assert!(summary.incomplete_images);
        assert!((1..10_000).contains(&summary.runners.len()));
        assert!(serde_json::to_vec(&summary).unwrap().len() <= IMAGE_STORED_MAX);
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn the_build_summary_distinguishes_a_missing_input_from_a_missing_dockerfile() {
        let root = Path::new("tests/fixtures/image-build-output");
        let workflow = ".github/workflows/build.yml";
        let source = std::fs::read_to_string(root.join(workflow)).unwrap();
        let summary = |text: &str| read(workflow, text.as_bytes(), root, &Default::default());
        let built = summary(&source);
        assert_eq!(built.built.len(), 1);
        assert_eq!(built.built[0].missing, ["svc/target/app.jar"]);
        assert!(built.refused.is_empty());

        let absent = summary(&source.replace("file: ./svc/Dockerfile", "file: ./svc/absent"));
        assert!(absent.built.is_empty());
        assert!(
            matches!(absent.refused.as_slice(), [Refused { why: Why::NoDockerfile(path), .. }] if path == "svc/absent")
        );
    }

    #[test]
    fn repeated_long_builder_locations_stop_at_the_image_storage_ceiling() {
        let job = "j".repeat(900);
        let tags = (0..10_000)
            .map(|i| format!("            ghcr.io/acme/image-{i}\n"))
            .collect::<String>();
        let source = format!(
            "jobs:\n  {job}:\n    steps:\n      - uses: docker/build-push-action@v6\n        with:\n          tags: |\n{tags}"
        );
        assert!(source.len() < crate::lang::MAX_BYTES);
        let start = std::time::Instant::now();
        let summary = read(
            ".github/workflows/build.yaml",
            source.as_bytes(),
            Path::new("."),
            &Default::default(),
        );
        assert!(!summary.builders.is_empty());
        assert!(summary.builders.len() < 10_000);
        assert!(serde_json::to_vec(&summary).unwrap().len() <= IMAGE_STORED_MAX);
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }
}
