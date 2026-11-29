//! `meada.toml`: what a repository consumes from its peers (`[[peer]]`), the hosts it serves on
//! (`[serve]`) and the resources it reads or writes (`[[resource]]`, spec #19). Errors name the
//! file, the line and the key. A workspace manifest entry reuses these shapes for a mirror with
//! no `meada.toml` (`workspace::Manifest`, ADR 0011). The shapes and the text's checks are
//! `meada_core::manifest`'s; this module reads the files.

use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;

pub use meada_core::manifest::{
    BaseUrl, BuilderTemplate, ChannelClient, HelmEnv, HelmKey, Resource, Serve, declared,
    gateway_path, line_of,
};

use crate::Result;

#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default, rename = "peer")]
    pub peers: Vec<Peer>,
    #[serde(default, deserialize_with = "declared")]
    pub serve: Serve,
    #[serde(default, rename = "resource")]
    pub resources: Vec<Resource>,
    /// Keeps the routes whose handler sits in a test file as providers (`http::is_test_file`):
    /// by default a test's router or fake upstream is no provider of the repository.
    #[serde(default)]
    pub test_routes: bool,
    #[serde(default)]
    pub(crate) iac: crate::iac::mapping::Config,
    /// Base URL declarations (`[[base_url]]`): which directory of this repository a base URL
    /// variable reaches. No variable is in two of them (`read_config_up_to`).
    #[serde(default, rename = "base_url")]
    pub base_urls: Vec<BaseUrl>,
    /// Chart environment declarations (`[[helm_env]]`): where a Helm chart's values keep its
    /// container's environment. No key is in two of them (`read_config_up_to`).
    #[serde(default)]
    pub helm_env: Vec<HelmEnv>,
    #[serde(default)]
    pub helm_image: Vec<HelmKey>,
    #[serde(default)]
    pub helm_host: Vec<HelmKey>,
    #[serde(default, rename = "builder")]
    pub builders: Vec<BuilderTemplate>,
    /// Client declarations (`[[channel_client]]`): calls that produce or consume a channel. No
    /// `call` is in two of them (`read_config_up_to`).
    #[serde(default, rename = "channel_client")]
    pub channel_clients: Vec<ChannelClient>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Peer {
    /// The peer's repository identity.
    pub repo: String,
    /// Where the peer is usually cloned, relative to this repository's root.
    pub path: Option<String>,
    /// Variables this repository reads the peer's base URL from. Meada never reads their values.
    #[serde(default)]
    pub base_url_env: Vec<String>,
}

impl Config {
    /// The peers whose base URL this repository reads from the variable `var`.
    pub fn peers_reading<'a>(&'a self, var: &'a str) -> impl Iterator<Item = &'a str> {
        let reads = move |p: &&Peer| p.base_url_env.iter().any(|v| v == var);
        self.peers.iter().filter(reads).map(|p| p.repo.as_str())
    }

    /// The directory a Base URL declaration says the variable `var` reaches.
    pub fn declared_dir(&self, var: &str) -> Option<&str> {
        let declares = |b: &&BaseUrl| b.env.iter().any(|v| v == var);
        self.base_urls.iter().find(declares).map(|b| b.dir.as_str())
    }
}

/// `<root>/meada.toml`, or an empty configuration when the file does not exist.
pub fn load(root: &Path) -> Result<Config> {
    Ok(load_own(root)?.unwrap_or_default())
}

/// `<root>/meada.toml`, or `None` when the file does not exist.
pub fn load_own(root: &Path) -> Result<Option<Config>> {
    read_config_up_to(root, None)
}

/// `<root>/meada.toml` as `read_own_up_to` reads it, `None` when it does not exist, refused
/// when a variable is in two Base URL declarations, a key in two Chart environment declarations
/// or a call in two Client declarations (`listed_twice`). Every read of a `Config` goes through
/// it.
pub(crate) fn read_config_up_to(root: &Path, max: Option<u64>) -> Result<Option<Config>> {
    let file = root.join("meada.toml");
    let Some(src) = text(&file, max)? else {
        return Ok(None);
    };
    let config: Config = parse(&file, &src, "meada.toml")?;
    for (table, key, declared) in [
        ("base_url", "env", !config.base_urls.is_empty()),
        ("helm_env", "key", !config.helm_env.is_empty()),
        ("helm_image", "key", !config.helm_image.is_empty()),
        ("helm_host", "key", !config.helm_host.is_empty()),
        ("channel_client", "call", !config.channel_clients.is_empty()),
    ] {
        if declared {
            listed_twice(&src, &file, table, key)?;
        }
    }
    if config.builders.len() > 1 {
        listed_together(&src, &file, "builder", &["at", "callee", "calls"])?;
    }
    Ok(Some(config))
}

/// An error naming `file`, the line and the value when a value is written a second time under
/// `key` in the `table` entries of `src` (in two entries, or twice in the list of one), at that
/// second place.
fn listed_twice(src: &str, file: &Path, table: &str, key: &str) -> Result<()> {
    use toml::de::{DeTable, DeValue};
    let Ok(parsed) = DeTable::parse(src) else {
        return Ok(());
    };
    let mut seen = std::collections::HashSet::new();
    let entries = (parsed.get_ref().iter()).filter(|(k, _)| k.get_ref() == table);
    for (_, value) in entries {
        let DeValue::Array(entries) = value.get_ref() else {
            continue;
        };
        for entry in entries.iter() {
            let DeValue::Table(entry) = entry.get_ref() else {
                continue;
            };
            for (_, written) in entry.iter().filter(|(k, _)| k.get_ref() == key) {
                let values = match written.get_ref() {
                    DeValue::Array(values) => values.iter().collect(),
                    _ => vec![written],
                };
                for value in values {
                    let DeValue::String(text) = value.get_ref() else {
                        continue;
                    };
                    if !seen.insert(text.to_string()) {
                        let twice = meada_core::msg::Msg::ListedTwice.text();
                        let line = line_of(src, value.span().start);
                        let at = format!("{}:{line}", file.display());
                        return Err(format!("{at}: `{table}.{key}`: `{text}` {twice}").into());
                    }
                }
            }
        }
    }
    Ok(())
}

fn listed_together(src: &str, file: &Path, table: &str, keys: &[&str]) -> Result<()> {
    use toml::de::{DeTable, DeValue};
    let parsed = DeTable::parse(src)?;
    let mut seen = std::collections::HashSet::new();
    for (name, value) in parsed.get_ref().iter() {
        if name.get_ref() != table {
            continue;
        }
        let DeValue::Array(entries) = value.get_ref() else {
            continue;
        };
        for entry in entries.iter() {
            let DeValue::Table(fields) = entry.get_ref() else {
                continue;
            };
            let mut tuple: Vec<&str> = Vec::with_capacity(keys.len());
            let mut line = 0;
            for &key in keys {
                let Some((_, value)) = fields.iter().find(|(name, _)| name.get_ref() == key) else {
                    continue;
                };
                let DeValue::String(text) = value.get_ref() else {
                    continue;
                };
                if tuple.is_empty() {
                    line = line_of(src, value.span().start);
                }
                tuple.push(text.as_ref());
            }
            if tuple.len() == keys.len() && !seen.insert(tuple.clone()) {
                let key = keys[0];
                let twice = meada_core::msg::Msg::ListedTwice.text();
                return Err(format!(
                    "{}:{line}: `{table}.{key}`: `{}` {twice}",
                    file.display(),
                    tuple.join(", ")
                )
                .into());
            }
        }
    }
    Ok(())
}

/// The most a mirror's `meada.toml` or `meada.decisions.toml` holds, in a server-mode mirror
/// and in a pulled generation (ADR 0012) alike, since both are a clone of a repository its
/// operator does not control; a larger one fails the mirror, naming the file.
// ponytail: a flat 1 MiB, as `lang::MAX_BYTES`; real ones are a few kilobytes.
pub(crate) const GENERATION_CONFIG_MAX: u64 = 1 << 20;

/// `<root>/<name>` parsed as `T`, or `None` when the file does not exist; a parse error names
/// the file, the line and the key. With `max`, it reads at most `max` bytes through no symbolic
/// link (`read_unlinked`): a mirror's file, in a server-mode mirror or a pulled generation.
pub(crate) fn read_own_up_to<T: DeserializeOwned>(
    root: &Path,
    name: &str,
    max: Option<u64>,
) -> Result<Option<T>> {
    let file = root.join(name);
    match text(&file, max)? {
        Some(src) => parse(&file, &src, name).map(Some),
        None => Ok(None),
    }
}

/// The text of `file`, `None` when it does not exist; with `max`, the file is a mirror's in a
/// mirror (hostile: a clone of a repository its operator does not control, ADR 0012), read as
/// `read_unlinked` reads: a regular file of at most `max` bytes, and a symbolic link refused
/// unopened, one that stays inside the mirror included.
pub(crate) fn text(file: &Path, max: Option<u64>) -> Result<Option<String>> {
    let missing = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    let Some(max) = max else {
        return match fs::read_to_string(file) {
            Ok(src) => Ok(Some(src)),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => Err(format!("{}: {e}", file.display()).into()),
        };
    };
    if fs::symlink_metadata(file).is_err_and(|e| missing(&e)) {
        return Ok(None);
    }
    let bytes = read_unlinked(file, max)?;
    let src = String::from_utf8(bytes)
        .map_err(|_| format!("{}: {}", file.display(), std::io::ErrorKind::InvalidData))?;
    Ok(Some(src))
}

/// `src`, the content of `file`, parsed as `T`; an error names the file, the line and the key,
/// `name` being the kind of file the key belongs to (`meada.toml`, `meada.workspace.toml`).
pub(crate) fn parse<T: DeserializeOwned>(file: &Path, src: &str, name: &str) -> Result<T> {
    Ok(meada_core::manifest::parse(
        &file.display().to_string(),
        src,
        name,
    )?)
}

/// An error about the dotted `key` of `src`, the content of `file`, as `parse` words one
/// (`meada_core::manifest::error_at`).
pub(crate) fn error_at(
    file: &Path,
    src: &str,
    key: &str,
    message: &str,
) -> Box<dyn std::error::Error> {
    meada_core::manifest::error_at(&file.display().to_string(), src, key, message).into()
}

/// The content of the regular file `path` an operator configured (a secret or a CA a cloud
/// module's section names, the indexed commit beside a server-mode index), at most `max` bytes.
/// What is not a regular file is refused before it is opened: a FIFO would block the open for
/// ever. A symbolic link is followed: Kubernetes mounts a secret through one.
pub(crate) fn read_bounded(path: &Path, max: u64) -> std::result::Result<Vec<u8>, String> {
    let problem = io_problem(path);
    if !fs::metadata(path).map_err(problem)?.is_file() {
        return Err(format!("{}: not a regular file", path.display()));
    }
    let file = fs::File::open(path).map_err(problem)?;
    read_up_to(path, file, max)
}

/// `read_bounded` for a file the repository holds (a mirror's `meada.toml` or
/// `meada.decisions.toml`, in server mode or in a pulled generation), which goes through no
/// symbolic link: one at `path` is refused unopened, naming the file. On Unix the file opened
/// must be the one checked, so a link put in its place between the check and the open is
/// refused too.
fn read_unlinked(path: &Path, max: u64) -> std::result::Result<Vec<u8>, String> {
    let problem = io_problem(path);
    let Some(checked) = unlinked(path).map_err(problem)? else {
        return Err(format!("{}: a symbolic link", path.display()));
    };
    if !checked.is_file() {
        return Err(format!("{}: not a regular file", path.display()));
    }
    let file = fs::File::open(path).map_err(problem)?;
    if !same_file(&checked, &file.metadata().map_err(problem)?) {
        return Err(format!("{}: replaced while read", path.display()));
    }
    read_up_to(path, file, max)
}

/// The metadata of `path` itself, or `None` when `path` is a symbolic link, a dangling one
/// included: the one test of a link for a file the repository holds, which a mirror's read
/// (`read_unlinked`) and the save of `meada.decisions.toml` (`decisions::writable`) refuse.
pub(crate) fn unlinked(path: &Path) -> std::io::Result<Option<fs::Metadata>> {
    let meta = fs::symlink_metadata(path)?;
    Ok((!meta.file_type().is_symlink()).then_some(meta))
}

/// Whether `a` and `b` are the metadata of the same file: its device and inode on Unix.
#[cfg(unix)]
fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

/// Elsewhere std tells no file's identity, so only the check before the open stands.
#[cfg(not(unix))]
fn same_file(_: &fs::Metadata, _: &fs::Metadata) -> bool {
    true
}

/// An I/O error at `path` as the readers word it: the file and the error's kind, never what
/// the file holds.
fn io_problem(path: &Path) -> impl Fn(std::io::Error) -> String + Copy + '_ {
    move |e| format!("{}: {}", path.display(), e.kind())
}

/// The content of `file`, opened at `path`, when it holds at most `max` bytes.
fn read_up_to(path: &Path, file: fs::File, max: u64) -> std::result::Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(io_problem(path))?;
    match bytes.len() as u64 > max {
        true => Err(format!("{}: larger than {max} bytes", path.display())),
        false => Ok(bytes),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::{fs, path::PathBuf};

    use super::Serve;

    /// `<temp>/meada-config-<case>-<pid>/`, empty, holding `outside` with `host secret` and
    /// `meada.toml`, a symbolic link to it. Returns the directory, the link and its target.
    #[cfg(unix)]
    fn linked(case: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("meada-config-{case}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("outside");
        fs::write(&target, "host secret\n").unwrap();
        let link = dir.join("meada.toml");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        (dir, link, target)
    }

    /// An operator's file (a secret Kubernetes mounts through `..data`) is read through a
    /// symbolic link.
    #[cfg(all(
        unix,
        any(
            feature = "ui",
            feature = "valkey",
            feature = "snapshot",
            feature = "postgres"
        )
    ))]
    #[test]
    fn an_operator_file_through_a_symbolic_link_is_read() {
        let (dir, link, _) = linked("operator");
        assert_eq!(super::read_bounded(&link, 64).unwrap(), b"host secret\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A file the repository holds goes through no symbolic link: one is refused unopened, so
    /// the bytes behind it are never in the error.
    #[cfg(unix)]
    #[test]
    fn a_mirror_file_through_a_symbolic_link_is_refused() {
        let (dir, link, target) = linked("mirror");
        let e = super::read_unlinked(&link, 64).unwrap_err();
        assert_eq!(e, format!("{}: a symbolic link", link.display()));
        let e = super::text(&link, Some(64)).unwrap_err().to_string();
        assert_eq!(e, format!("{}: a symbolic link", link.display()));
        // A dangling link is still a link, not a missing file.
        fs::remove_file(&target).unwrap();
        let e = super::text(&link, Some(64)).unwrap_err().to_string();
        assert_eq!(e, format!("{}: a symbolic link", link.display()));
        // The file itself reads, and only up to `max`.
        fs::remove_file(&link).unwrap();
        fs::write(&link, "[serve]\n").unwrap();
        assert_eq!(super::read_unlinked(&link, 8).unwrap(), b"[serve]\n");
        let e = super::read_unlinked(&link, 7).unwrap_err();
        assert_eq!(e, format!("{}: larger than 7 bytes", link.display()));
        // What is opened is checked to be the file checked, not one put in its place.
        fs::write(&target, "").unwrap();
        let meta = |path: &PathBuf| fs::symlink_metadata(path).unwrap();
        assert!(super::same_file(&meta(&link), &meta(&link)));
        assert!(!super::same_file(&meta(&link), &meta(&target)));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// `src` written as `meada.toml` in a directory of its own, read as `read_config_up_to`
    /// reads it (`max` for a mirror's), the error as text.
    fn config_of(case: &str, src: &str, max: Option<u64>) -> Result<super::Config, String> {
        let dir =
            std::env::temp_dir().join(format!("meada-base-url-{case}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("meada.toml"), src).unwrap();
        let read = super::read_config_up_to(&dir, max);
        std::fs::remove_dir_all(&dir).unwrap();
        read.map(|c| c.unwrap()).map_err(|e| e.to_string())
    }

    #[test]
    fn a_base_url_declaration_maps_each_variable_to_its_directory() {
        let src = "[[base_url]]\nenv = [\"A_URL\", \"B_URL\"]\ndir = \"svc-b\"\n";
        let config = config_of("maps", src, None).unwrap();
        assert_eq!(config.declared_dir("A_URL"), Some("svc-b"));
        assert_eq!(config.declared_dir("B_URL"), Some("svc-b"));
        assert_eq!(config.declared_dir("C_URL"), None);
    }

    #[test]
    fn a_trailing_slash_is_dropped() {
        let src = "[[base_url]]\nenv = [\"A_URL\"]\ndir = \"svc-b/\"\n";
        let config = config_of("slash", src, None).unwrap();
        assert_eq!(config.declared_dir("A_URL"), Some("svc-b"));
    }

    #[test]
    fn a_bad_directory_is_refused() {
        for (n, dir) in ["", ".", "./svc", "/svc", "svc/../x", "svc\\\\b"]
            .iter()
            .enumerate()
        {
            let src = format!("[serve]\n\n[[base_url]]\nenv = [\"A_URL\"]\ndir = \"{dir}\"\n");
            let e = config_of(&format!("bad{n}"), &src, None).err().unwrap();
            assert!(e.contains("meada.toml:5: `base_url.dir`"), "{dir:?}: {e}");
        }
    }

    #[test]
    fn a_variable_declared_twice_is_refused() {
        let src = "[[base_url]]\nenv = [\"A_URL\"]\ndir = \"a\"\n\n\
                   [[base_url]]\ndir = \"b\"\nenv = [\"B_URL\", \"A_URL\"]\n";
        let e = config_of("twice", src, None).err().unwrap();
        assert!(e.contains("meada.toml:7: `base_url.env`"), "{e}");
        assert!(e.contains("A_URL"), "{e}");
        // The inline form names the line the variable is written on.
        let src = "base_url = [\n  { env = [\"A_URL\"], dir = \"a\" },\n  \
                   { env = [\"A_URL\"], dir = \"b\" },\n]\n";
        let e = config_of("inline", src, None).err().unwrap();
        assert!(e.contains("meada.toml:3: `base_url.env`"), "{e}");
        // One entry naming a variable twice is the same mistake.
        let src = "[[base_url]]\nenv = [\"A_URL\",\n  \"A_URL\"]\ndir = \"a\"\n";
        let e = config_of("same", src, None).err().unwrap();
        assert!(e.contains("meada.toml:3: `base_url.env`"), "{e}");
    }

    #[test]
    fn a_missing_directory_is_no_error() {
        let src = "[[base_url]]\nenv = [\"A_URL\"]\ndir = \"gone\"\n";
        let config = config_of("gone", src, None).unwrap();
        assert_eq!(config.declared_dir("A_URL"), Some("gone"));
    }

    #[test]
    fn a_mirror_config_refuses_a_duplicate_too() {
        let src = "[[base_url]]\nenv = [\"A_URL\"]\ndir = \"a\"\n\n\
                   [[base_url]]\nenv = [\"A_URL\"]\ndir = \"b\"\n";
        let e = config_of("mirror", src, Some(super::GENERATION_CONFIG_MAX))
            .err()
            .unwrap();
        assert!(e.contains("meada.toml:6: `base_url.env`"), "{e}");
    }

    #[test]
    fn an_empty_env_is_refused() {
        let src = "[[base_url]]\nenv = []\ndir = \"a\"\n";
        let e = config_of("empty", src, None).err().unwrap();
        assert!(e.contains("meada.toml:2: `base_url.env`"), "{e}");
    }

    #[test]
    fn no_base_url_leaves_serve_undeclared() {
        let src = "[[base_url]]\nenv = [\"A_URL\"]\ndir = \"a\"\n";
        assert!(!config_of("serve", src, None).unwrap().serve.declared);
    }

    const BUILD: &str = r#"[[builder]]
files = ".github/workflows/*"
at = "jobs.*"
callee = "uses"
calls = "acme/ci/.github/workflows/build.yml"
inputs = "with"
image = "*/{image_name}"
context = "{context|.}"
dockerfile = "{context|.}/{dockerfile|Dockerfile}"
skip = { push = ["false"] }
"#;

    #[test]
    fn helm_image_and_helm_host_keys_are_read() {
        let config = config_of(
            "chart-keys",
            "[[helm_image]]\nkey='image'\n[[helm_host]]\nkey='ingress.hosts'\n",
            None,
        )
        .unwrap();
        assert_eq!(config.helm_image[0].key, "image");
        assert_eq!(config.helm_host[0].key, "ingress.hosts");
    }

    #[test]
    fn a_repeated_chart_key_names_its_second_line() {
        for table in ["helm_image", "helm_host"] {
            let entry = format!("[[{table}]]\nkey='image'\n");
            let error = config_of(table, &entry.repeat(2), None).err().unwrap();
            assert!(
                error.contains(&format!("meada.toml:4: `{table}.key`")),
                "{error}"
            );
        }
    }

    #[test]
    fn a_builder_entry_reads_every_field() {
        let config = config_of("builder-full", BUILD, None).unwrap();
        let b = &config.builders[0];
        assert_eq!(b.files.as_deref(), Some(".github/workflows/*"));
        assert_eq!((&*b.at, &*b.callee, &*b.inputs), ("jobs.*", "uses", "with"));
        assert_eq!(b.calls, "acme/ci/.github/workflows/build.yml");
        assert_eq!(b.image, "*/{image_name}");
        assert_eq!(b.context.as_deref(), Some("{context|.}"));
        assert_eq!(
            b.dockerfile.as_deref(),
            Some("{context|.}/{dockerfile|Dockerfile}")
        );
        assert_eq!(b.skip["push"], ["false"]);
    }

    #[test]
    fn a_builder_error_names_the_field_and_line() {
        for (old, new, line, key) in [
            ("jobs.*", "jobs..x", 3, "at"),
            ("jobs.*", "steps[?]", 3, "at"),
            ("jobs.*", "jobs.bad*key", 3, "at"),
            ("{image_name}", "{IMAGE", 7, "image"),
            ("{context|.}", "{|.}", 8, "context"),
            ("uses", "jobs.*", 4, "callee"),
            ("with", "data[*]", 6, "inputs"),
            ("skip =", "push = true\nskip =", 10, "push"),
        ] {
            let error = config_of(
                &format!("builder-bad-{line}"),
                &BUILD.replacen(old, new, 1),
                None,
            )
            .err()
            .unwrap();
            assert!(
                error.contains(&format!("meada.toml:{line}:")) && error.contains(key),
                "{error}"
            );
        }
        for at in ["steps[*]", "steps[12].calls[*]", "spec.jobs.*.build"] {
            config_of("builder-at", &BUILD.replace("jobs.*", at), None).unwrap();
        }
    }

    #[test]
    fn two_builders_with_one_at_callee_and_calls_name_the_second() {
        let entry = &BUILD[BUILD.find("at =").unwrap()..];
        let config = format!("{BUILD}[[builder]]\n{entry}");
        let error = config_of("builder-twice", &config, None).err().unwrap();
        assert!(error.contains("meada.toml:12: `builder.at`"), "{error}");
        let config = format!(
            "{BUILD}[[builder]]\n{}",
            entry.replace("build.yml", "push.yml")
        );
        assert_eq!(
            config_of("builder-different", &config, None)
                .unwrap()
                .builders
                .len(),
            2
        );
    }

    #[test]
    fn a_helm_env_declaration_is_read() {
        let src = "[[helm_env]]\nkey = \"lib-chart.envs\"\n";
        let config = config_of("helm", src, None).unwrap();
        let keys: Vec<&str> = config.helm_env.iter().map(|h| h.key.as_str()).collect();
        assert_eq!(keys, ["lib-chart.envs"]);
    }

    #[test]
    fn a_bad_helm_env_key_is_refused() {
        for (n, key) in ["", "a..b", "a.*", ".a", "a."].iter().enumerate() {
            let src = format!("[serve]\n\n[[helm_env]]\nkey = \"{key}\"\n");
            let e = config_of(&format!("helm-bad{n}"), &src, None)
                .err()
                .unwrap();
            assert!(e.contains("meada.toml:4: `helm_env.key`"), "{key:?}: {e}");
        }
    }

    #[test]
    fn a_helm_env_key_declared_twice_is_refused() {
        let src = "[[helm_env]]\nkey = \"a.envs\"\n\n[[helm_env]]\nkey = \"b.envs\"\n\n\
                   [[helm_env]]\nkey = \"a.envs\"\n";
        let e = config_of("helm-twice", src, None).err().unwrap();
        assert!(e.contains("meada.toml:8: `helm_env.key`"), "{e}");
        assert!(e.contains("a.envs"), "{e}");
    }

    #[test]
    fn a_channel_client_is_read() {
        use meada_core::manifest::{Broker, ClientRole};
        let src = "[[channel_client]]\ncall = \"example.com/acme/flow.NewProducer\"\n\
                   role = \"producer\"\nbroker = \"kafka\"\ntopic = \"0.TopicName\"\n\n\
                   [[channel_client]]\ncall = \"svc/kafka/client.go::Client.Consume\"\n\
                   role = \"consumer\"\nbroker = \"kafka\"\ntopic = \"1\"\n";
        let config = config_of("client", src, None).unwrap();
        let [producer, consumer] = &config.channel_clients[..] else {
            panic!("two clients");
        };
        assert_eq!(producer.call, "example.com/acme/flow.NewProducer");
        assert!(producer.role == ClientRole::Producer && producer.broker == Broker::Kafka);
        assert_eq!(producer.topic.arg, 0);
        assert_eq!(producer.topic.field.as_deref(), Some("TopicName"));
        assert_eq!(consumer.call, "svc/kafka/client.go::Client.Consume");
        assert!(consumer.role == ClientRole::Consumer);
        assert_eq!(
            (consumer.topic.arg, consumer.topic.field.as_deref()),
            (1, None)
        );
    }

    /// One `[[channel_client]]` with `call` and `topic` as written, the other keys valid.
    fn client(call: &str, topic: &str) -> String {
        format!(
            "[serve]\n\n[[channel_client]]\ncall = \"{call}\"\nrole = \"consumer\"\n\
             broker = \"kafka\"\ntopic = \"{topic}\"\n"
        )
    }

    #[test]
    fn a_bare_type_method_is_refused() {
        for (n, call) in [
            "Client.Consume",
            "",
            "a/b",
            "a/b.",
            "::Client.Consume",
            "x.go::",
        ]
        .iter()
        .enumerate()
        {
            let src = client(call, "1");
            let e = config_of(&format!("bare{n}"), &src, None).err().unwrap();
            assert!(
                e.contains("meada.toml:4: `channel_client.call`"),
                "{call:?}: {e}"
            );
        }
    }

    #[test]
    fn a_bad_topic_position_is_refused() {
        for (n, topic) in ["x", "0.", "-1", "", ".A", "0.A.B", "0.a-b"]
            .iter()
            .enumerate()
        {
            let src = client("example.com/acme/flow.New", topic);
            let e = config_of(&format!("topic{n}"), &src, None).err().unwrap();
            assert!(
                e.contains("meada.toml:7: `channel_client.topic`"),
                "{topic:?}: {e}"
            );
        }
    }

    #[test]
    fn a_channel_client_declared_twice_is_refused() {
        let one = "[[channel_client]]\ncall = \"example.com/acme/flow.New\"\n\
                   role = \"producer\"\nbroker = \"kafka\"\ntopic = \"0\"\n\n";
        let src = format!("{one}{one}");
        let e = config_of("client-twice", &src, None).err().unwrap();
        assert!(e.contains("meada.toml:8: `channel_client.call`"), "{e}");
    }

    #[test]
    fn an_unknown_role_or_broker_is_refused() {
        let src = "[[channel_client]]\ncall = \"example.com/acme/flow.New\"\n\
                   role = \"both\"\nbroker = \"kafka\"\ntopic = \"0\"\n";
        let e = config_of("role", src, None).err().unwrap();
        assert!(e.contains("meada.toml:3: `channel_client.role`"), "{e}");
        let src = "[[channel_client]]\ncall = \"example.com/acme/flow.New\"\n\
                   role = \"producer\"\nbroker = \"rabbitmq\"\ntopic = \"0\"\n";
        let e = config_of("broker", src, None).err().unwrap();
        assert!(e.contains("meada.toml:4: `channel_client.broker`"), "{e}");
    }

    fn serve(prefix: Option<&str>, strip: Option<&str>) -> Serve {
        Serve {
            hosts: Vec::new(),
            documents: Vec::new(),
            prefix: prefix.map(Into::into),
            strip: strip.map(Into::into),
            declared: true,
        }
    }

    #[test]
    fn the_gateway_path_is_the_prefix_then_the_code_path_without_strip() {
        let p = "gateway prefix /shop";
        let s = "gateway strip /v1";
        let both = "gateway prefix /shop, gateway strip /v1";
        for (prefix, strip, code, gateway) in [
            // Nothing declared: no gateway path.
            (None, None, "/orders", None),
            (Some("/shop"), None, "/orders", Some(("/shop/orders", p))),
            (None, Some("/v1"), "/v1/orders", Some(("/orders", s))),
            (
                Some("/shop"),
                Some("/v1"),
                "/v1/orders/{}",
                Some(("/shop/orders/{}", both)),
            ),
            // A code path that does not start with `strip` keeps all of it under `prefix`...
            (
                Some("/shop"),
                Some("/v1"),
                "/health",
                Some(("/shop/health", p)),
            ),
            // ... and has no gateway path without a prefix.
            (None, Some("/v1"), "/health", None),
            // `strip` matches whole segments; a version goes only when it is written.
            (
                Some("/shop"),
                Some("/v1"),
                "/v10/x",
                Some(("/shop/v10/x", p)),
            ),
            (
                Some("/shop"),
                None,
                "/v1/orders",
                Some(("/shop/v1/orders", p)),
            ),
            // Stripping the whole path leaves the root.
            (None, Some("/v1"), "/v1", Some(("/", s))),
            (Some("/shop"), Some("/v1"), "/v1", Some(("/shop", both))),
            // A rewrite that changes nothing is no gateway path.
            (Some("/v1"), Some("/v1"), "/v1/orders", None),
        ] {
            let got = serve(prefix, strip).gateway_path(code);
            let want = gateway.map(|(g, r)| (g.to_string(), r.to_string()));
            assert_eq!(got, want, "{prefix:?} {strip:?} {code}");
        }
    }
}
