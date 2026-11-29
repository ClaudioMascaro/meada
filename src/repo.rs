//! Repository root and identity, read through the `git` command line.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use crate::Result;
use crate::msg::Msg;

/// The top level of the git repository containing `dir`, or `dir` itself outside git.
pub fn root(dir: &Path) -> Result<PathBuf> {
    match git(dir, &["rev-parse", "--show-toplevel"]) {
        Some(top) => Ok(PathBuf::from(top)),
        None => Ok(dir.canonicalize()?),
    }
}

/// Whether `dir` is the top level of a checkout with a working tree: not a bare clone, not a
/// directory inside a checkout, not a directory outside git.
pub fn is_checkout(dir: &Path) -> bool {
    let (Some(top), Ok(dir)) = (
        git(dir, &["rev-parse", "--show-toplevel"]),
        dir.canonicalize(),
    ) else {
        return false;
    };
    Path::new(&top).canonicalize().is_ok_and(|top| top == dir)
}

/// The normalized `origin` remote, or `local/<root directory name>` without one.
pub fn identity(root: &Path) -> String {
    match git(root, &["remote", "get-url", "origin"]) {
        Some(url) if !url.is_empty() => normalize_remote(&url),
        _ => {
            let name = root.file_name().unwrap_or_default().to_string_lossy();
            format!("local/{name}")
        }
    }
}

/// The commit `HEAD` names in the checkout at `root`.
pub fn head(root: &Path) -> Result<String> {
    Ok(run(root, &["rev-parse", "--verify", "HEAD"])?
        .trim()
        .to_string())
}

/// What `git status` lists in the checkout at `root`, changed, untracked and ignored files
/// alike: empty for a clean mirror. It writes nothing, not even the index's stat cache. With
/// `submodules` false (a mirror pulled from a store) it does not descend into a submodule,
/// whose configuration git would run.
pub fn unclean(root: &Path, submodules: bool) -> Result<String> {
    let mut args = vec!["--no-optional-locks", "status", "--porcelain", "--ignored"];
    if !submodules {
        args.push("--ignore-submodules=all");
    }
    run(root, &args)
}

/// Whether the checkout at `root` differs from `HEAD`: a changed, deleted or untracked file, but
/// not an ignored one (so never the index's own `.meada/`), unlike `unclean`. Untracked files
/// count whatever `status.showUntrackedFiles` says, since the index reads them. It writes
/// nothing, not even the index's stat cache.
pub fn changed(root: &Path) -> Result<bool> {
    let args = [
        "--no-optional-locks",
        "status",
        "--porcelain",
        "--untracked-files=normal",
    ];
    let status = run(root, &args)?;
    Ok(!status.is_empty())
}

/// Lower-cased host and path, with no scheme, user, port or `.git` suffix, so the SSH and
/// HTTPS forms of one remote are equal.
pub fn normalize_remote(url: &str) -> String {
    let url = url.trim();
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/').unwrap_or((rest, "")),
        None => url.split_once(':').unwrap_or(("", url)),
    };
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split_once(':').map_or(host, |(h, _)| h);
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    format!("{host}/{path}").trim_matches('/').to_lowercase()
}

/// `rel` joined to the directory `dir`, `.` and `..` folded without touching the file system: a
/// path of the repository, or one that starts with `..` segments when it leaves it. `None` when
/// `rel` is absolute.
pub fn relative(dir: &str, rel: &str) -> Option<String> {
    if rel.starts_with('/') || rel.contains('\\') {
        return None;
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn resolves_to_head(root: &Path, rev: &str) -> bool {
    let commit = git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ],
    );
    commit.is_some_and(|commit| head(root).is_ok_and(|h| h == commit))
}

/// What a change did to a path.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Inclusive 1-based line ranges of the file as it is now; a deletion touches the line
    /// before it.
    Lines(Vec<(usize, usize)>),
    /// All of the file: an untracked file, a path given as a whole, or a change with no line
    /// (a binary file, a mode change, a new empty file).
    Untracked,
    /// A path the change removes.
    Deleted,
}

/// Where a change list comes from.
#[derive(Clone, Copy, Debug)]
pub enum Changes<'a> {
    /// The working tree against `HEAD`, untracked files included.
    Uncommitted,
    /// The commits from `base` to `head`, which must be the checked-out commit of a clean tree:
    /// the index answers about the working tree.
    Range { base: &'a str, head: &'a str },
    /// Repository-relative paths, each changed as a whole; one not on disk is deleted.
    Files(&'a [String]),
}

impl Changes<'_> {
    /// The revision the change starts from: a range's base, `HEAD` for the uncommitted changes,
    /// none for whole files.
    pub fn base(&self) -> Option<&str> {
        match *self {
            Changes::Uncommitted => Some("HEAD"),
            Changes::Range { base, .. } => Some(base),
            Changes::Files(_) => None,
        }
    }

    /// The changed paths of the repository at `root`, each with what changed.
    pub fn read(&self, root: &Path) -> Result<Vec<(String, Change)>> {
        match *self {
            Changes::Uncommitted => working_tree(root, true),
            Changes::Range { base, head } => {
                validate_range(root, base, head)?;
                diff(root, &[base, head], true)
            }
            Changes::Files(paths) => paths
                .iter()
                .map(|path| {
                    let Some(rel) = relative("", path)
                        .filter(|r| !r.is_empty() && r != ".." && !r.starts_with("../"))
                    else {
                        return Err(Msg::PathOutside { path }.text().into());
                    };
                    let full = root.join(&rel);
                    if std::fs::symlink_metadata(&full).is_ok_and(|m| m.is_dir()) {
                        return Err(Msg::PathIsDirectory { path }.text().into());
                    }
                    let change = match full.exists() {
                        true => Change::Untracked,
                        false => Change::Deleted,
                    };
                    Ok((rel, change))
                })
                .collect(),
        }
    }
}

/// Every repository-relative path whose working-tree content differs from `HEAD`, tracked or
/// untracked (ignored files are left out, deleted files too, since nothing of theirs is left).
/// Before the first commit, every file counts as untracked.
pub fn uncommitted(root: &Path) -> Result<Vec<(String, Change)>> {
    working_tree(root, false)
}

fn validate_range(root: &Path, base: &str, head: &str) -> Result<()> {
    if let Some(rev) = [base, head].into_iter().find(|r| r.starts_with('-')) {
        return Err(Msg::TraceChangesValue(rev).text().into());
    }
    if !resolves_to_head(root, head) {
        return Err(Msg::RangeNotCheckedOut { head }.text().into());
    }
    if changed(root)? {
        return Err(Msg::TreeNotClean.text().into());
    }
    Ok(())
}

/// Inventory for decision review, including names that Git quotes in patch headers.
pub(crate) fn review_paths(root: &Path, changes: Changes) -> Result<(Option<String>, Vec<String>)> {
    let mut entries = Vec::new();
    let base = match changes {
        Changes::Range { base, head } => {
            validate_range(root, base, head)?;
            entries.extend(run_bytes(
                root,
                &[
                    "diff",
                    "--name-only",
                    "-z",
                    "--no-renames",
                    base,
                    head,
                    "--",
                ],
            )?);
            Some(base.to_string())
        }
        Changes::Uncommitted => {
            let head = git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]);
            if head.is_some() {
                entries.extend(run_bytes(
                    root,
                    &["diff", "--name-only", "-z", "--no-renames", "HEAD", "--"],
                )?);
            } else {
                entries.extend(run_bytes(root, &["ls-files", "--cached", "-z"])?);
            }
            entries.extend(run_bytes(
                root,
                &["ls-files", "--others", "--exclude-standard", "-z"],
            )?);
            head
        }
        Changes::Files(_) => {
            return Err("decision review requires a revision range or uncommitted changes".into());
        }
    };
    let mut paths = Vec::new();
    for bytes in entries.split(|b| *b == 0).filter(|b| !b.is_empty()) {
        let path = std::str::from_utf8(bytes)
            .map_err(|_| "inconclusive inspection: non-UTF-8 Git path")?;
        if path.split('/').any(|c| matches!(c, "" | "." | "..")) {
            return Err("inconclusive inspection: unrepresentable Git path".into());
        }
        paths.push(path.to_string());
    }
    paths.sort();
    paths.dedup();
    Ok((base, paths))
}

// ponytail: a query checks a short history of choice edits before reporting incomplete evidence.
const LEGACY_HISTORY_MAX: usize = 32;

/// A tracked choice's uninterrupted origin, or incomplete history for that choice.
pub(crate) fn legacy_origins<'a>(
    root: &Path,
    mut choices: std::collections::BTreeMap<&'a str, &'a crate::decisions::Decision>,
) -> std::collections::BTreeMap<&'a str, Option<String>> {
    let mut origins = std::collections::BTreeMap::new();
    let limit = format!("--max-count={}", LEGACY_HISTORY_MAX + 1);
    let log = git(
        root,
        &[
            "log",
            "--first-parent",
            &limit,
            "--format=%H",
            "--",
            "meada.decisions.toml",
        ],
    );
    let Some(log) = log else {
        return choices.keys().map(|&id| (id, None)).collect();
    };
    for (i, revision) in log.lines().enumerate() {
        let prior = (i < LEGACY_HISTORY_MAX)
            .then(|| {
                let bytes = show_up_to(
                    root,
                    revision,
                    "meada.decisions.toml",
                    Some(crate::config::GENERATION_CONFIG_MAX),
                )
                .ok()??;
                toml::from_str::<crate::decisions::Decisions>(std::str::from_utf8(&bytes).ok()?)
                    .ok()
            })
            .flatten();
        let Some(prior) = prior else {
            origins.extend(choices.keys().map(|&id| (id, None)));
            break;
        };
        let tracked: std::collections::HashMap<_, _> =
            prior.items.iter().map(|d| (d.call.as_str(), d)).collect();
        choices.retain(|id, d| {
            let present = tracked.get(id).is_some_and(|old| *old == *d);
            if present {
                origins.insert(*id, Some(revision.to_owned()));
            }
            present
        });
        if choices.is_empty() {
            break;
        }
    }
    origins
}

pub(crate) fn changed_since(root: &Path, revision: &str, path: &str) -> Option<bool> {
    match command(root)
        .args([
            "--literal-pathspecs",
            "diff",
            "--quiet",
            "--no-ext-diff",
            revision,
            "--",
            path,
        ])
        .status()
        .ok()?
        .code()?
    {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub(crate) struct ReviewCheckout(pub PathBuf);

impl Drop for ReviewCheckout {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn review_checkout(root: &Path, base: &str) -> Result<ReviewCheckout> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let base = run(
        root,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{base}^{{commit}}"),
        ],
    )?;
    let scratch = loop {
        let dir = root.join(".meada").join(format!(
            "review-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::create_dir(&dir) {
            Ok(()) => break ReviewCheckout(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    };
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let local_git = |dir: &Path, args: &[&str]| -> Result<()> {
        let out = command(dir)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", null)
            .args([
                "-c",
                &format!("core.hooksPath={null}"),
                "-c",
                "protocol.allow=never",
                "-c",
                "protocol.file.allow=always",
            ])
            .args(args)
            .output()?;
        if !out.status.success() {
            return Err(format!(
                "inconclusive base checkout: {}",
                String::from_utf8_lossy(&out.stderr)
            )
            .into());
        }
        Ok(())
    };
    local_git(
        &scratch.0,
        &[
            "clone",
            "--local",
            "--shared",
            "--no-checkout",
            "--no-tags",
            "--",
            root.to_str().ok_or("inconclusive checkout path")?,
            ".",
        ],
    )?;
    local_git(&scratch.0, &["checkout", "--detach", base.trim()])?;
    Ok(scratch)
}

fn working_tree(root: &Path, whole: bool) -> Result<Vec<(String, Change)>> {
    let untracked = |more: &[&str]| -> Result<Vec<(String, Change)>> {
        let args = [&["ls-files", "--others", "--exclude-standard", "-z"], more].concat();
        Ok(run(root, &args)?
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(|p| (p.to_string(), Change::Untracked))
            .collect())
    };
    if git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_none() {
        return untracked(&["--cached"]);
    }
    let mut changes = diff(root, &["HEAD"], whole)?;
    changes.extend(untracked(&[])?);
    Ok(changes)
}

fn diff(root: &Path, revs: &[&str], whole: bool) -> Result<Vec<(String, Change)>> {
    let mut args = vec!["-c", "core.quotePath=false", "diff"];
    args.extend(revs);
    args.extend([
        "--no-renames",
        "--no-ext-diff",
        "--no-color",
        "--unified=0",
        "--src-prefix=a/",
        "--dst-prefix=b/",
    ]);
    Ok(parse_diff(&run(root, &args)?, whole))
}

struct Entry {
    path: Option<String>,
    deleted: bool,
    lines: Vec<(usize, usize)>,
}

fn parse_diff(diff: &str, whole: bool) -> Vec<(String, Change)> {
    let mut changes = Vec::new();
    let mut finish = |entry: Option<Entry>| {
        let Some(Entry {
            path: Some(path),
            deleted,
            lines,
        }) = entry
        else {
            return;
        };
        let change = match (deleted, lines.is_empty()) {
            (true, _) => whole.then_some(Change::Deleted),
            (false, false) => Some(Change::Lines(lines)),
            (false, true) => whole.then_some(Change::Untracked),
        };
        changes.extend(change.map(|c| (path, c)));
    };
    let mut entry: Option<Entry> = None;
    let mut header = false;
    for line in diff.lines() {
        if let Some(paths) = line.strip_prefix("diff --git ") {
            finish(entry.take());
            entry = Some(Entry {
                path: header_path(paths),
                deleted: false,
                lines: Vec::new(),
            });
            header = true;
        } else if header && (line.starts_with("deleted file mode") || line == "+++ /dev/null") {
            entry.iter_mut().for_each(|e| e.deleted = true);
        } else if line.starts_with("@@ ") {
            header = false;
            let new = line.split_whitespace().nth(2).unwrap_or("+0");
            let new = new.trim_start_matches('+');
            let (start, count) = new.split_once(',').unwrap_or((new, "1"));
            let start: usize = start.parse().unwrap_or(0);
            let count: usize = count.parse().unwrap_or(1);
            let range = match count {
                0 => (start.max(1), start.max(1)),
                n => (start, start + n - 1),
            };
            entry.iter_mut().for_each(|e| e.lines.push(range));
        }
    }
    finish(entry);
    changes
}

fn header_path(paths: &str) -> Option<String> {
    let len = paths.len().checked_sub(5).filter(|n| n % 2 == 0)? / 2;
    let a = paths.strip_prefix("a/")?.get(..len)?;
    let b = paths.get(2 + len..)?.strip_prefix(" b/")?;
    (a == b).then(|| a.to_string())
}

static TRUSTED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Trusts the mirror at `path` for the `git` calls Meada makes in it: they pass
/// `-c safe.directory=<path>`. Only for a path the manifest lists, never `*`.
pub fn trust(path: &Path) {
    if let Ok(real) = path.canonicalize() {
        let mut trusted = TRUSTED.lock().unwrap_or_else(|e| e.into_inner());
        if !trusted.contains(&real) {
            trusted.push(real);
        }
    }
}

static ISOLATED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Every `git` call Meada makes in a directory under `dir` runs with `GIT_CONFIG_NOSYSTEM=1`
/// and no global configuration, so only the repository's own configuration (the minimal one
/// the pull wrote) applies, and with `core.fsmonitor=false`, so no fsmonitor runs either.
pub fn isolate(dir: &Path) {
    if let Ok(real) = dir.canonicalize() {
        let mut isolated = ISOLATED.lock().unwrap_or_else(|e| e.into_inner());
        if !isolated.contains(&real) {
            isolated.push(real);
        }
    }
}

fn command(dir: &Path) -> Command {
    let mut git = Command::new("git");
    git.env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "");
    let real = dir.canonicalize().ok();
    let isolated = ISOLATED.lock().unwrap_or_else(|e| e.into_inner());
    if (real.as_ref()).is_some_and(|real| isolated.iter().any(|d| real.starts_with(d))) {
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        git.env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", null)
            .args(["-c", "core.fsmonitor=false"]);
    }
    drop(isolated);
    let trusted = TRUSTED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(real) = real.filter(|real| trusted.contains(real)) {
        let mut option = std::ffi::OsString::from("safe.directory=");
        option.push(real);
        git.arg("-c").arg(option);
    }
    git.arg("-C").arg(dir);
    git
}

/// Whether `git` in the trusted mirror `dir` still refuses it for its owner: before git 2.38 it
/// ignores `safe.directory` given on the command line.
pub fn refused_as_dubious(dir: &Path) -> bool {
    let trusted = dir
        .canonicalize()
        .is_ok_and(|real| (TRUSTED.lock().unwrap_or_else(|e| e.into_inner())).contains(&real));
    trusted
        && (command(dir).args(["rev-parse", "--show-toplevel"]).output())
            .is_ok_and(|out| is_dubious(&String::from_utf8_lossy(&out.stderr)))
}

fn is_dubious(stderr: &str) -> bool {
    stderr.contains("dubious ownership")
}

fn run(dir: &Path, args: &[&str]) -> Result<String> {
    let out = command(dir).args(args).output()?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub(crate) fn regular(abs: &Path, max: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    if !std::fs::symlink_metadata(abs).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    (std::fs::File::open(abs).ok()?)
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// The bytes of `path` at the revision `rev` in the checkout at `root`, or `None` when the
/// revision has no such path. A revision that does not resolve is an error.
pub fn show(root: &Path, rev: &str, path: &str) -> Result<Option<Vec<u8>>> {
    show_up_to(root, rev, path, None)
}

pub(crate) fn show_up_to(
    root: &Path,
    rev: &str,
    path: &str,
    max: Option<u64>,
) -> Result<Option<Vec<u8>>> {
    if rev.starts_with('-') {
        return Err(Msg::TraceChangesValue(rev).text().into());
    }
    let tree = format!("{rev}^{{tree}}");
    let listed = run(
        root,
        &["--literal-pathspecs", "ls-tree", "-zl", &tree, "--", path],
    )?;
    let Some((meta, _)) = listed.split('\0').next().and_then(|e| e.split_once('\t')) else {
        return Ok(None);
    };
    let fields: Vec<&str> = meta.split_whitespace().collect();
    match fields[..] {
        [_, "blob", oid, size]
            if max.is_none_or(|limit| size.parse::<u64>().is_ok_and(|n| n <= limit)) =>
        {
            Ok(Some(run_bytes(root, &["cat-file", "blob", oid])?))
        }
        _ => Ok(None),
    }
}

fn run_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = command(dir).args(args).output()?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )
        .into());
    }
    Ok(out.stdout)
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    run(dir, args).ok().map(|out| out.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        Change, Changes, command, is_dubious, isolate, normalize_remote, relative, trust,
        uncommitted,
    };
    use std::path::{Path, PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("meada-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["-c", "init.defaultBranch=main", "init", "-q"]);
        dir
    }

    fn git(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Meada")
            .env("GIT_AUTHOR_EMAIL", "fixtures@example.com")
            .env("GIT_COMMITTER_NAME", "Meada")
            .env("GIT_COMMITTER_EMAIL", "fixtures@example.com")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn commit(dir: &Path, message: &str) {
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", message]);
    }

    fn write(dir: &Path, path: &str, text: &[u8]) {
        std::fs::write(dir.join(path), text).unwrap();
    }

    #[test]
    fn a_historical_read_leaves_a_filtered_clone_without_its_missing_blob() {
        let source = scratch("offline-history");
        write(&source, "caller.ts", b"fetch('/orders')");
        commit(&source, "track a call");
        git(&source, &["config", "uploadpack.allowFilter", "true"]);
        git(
            &source,
            &[
                "clone",
                "-q",
                "--filter=blob:none",
                "--no-checkout",
                "--no-local",
                "--",
                ".",
                "mirror",
            ],
        );
        let mirror = source.join("mirror");
        let packs = || {
            std::fs::read_dir(mirror.join(".git/objects/pack"))
                .unwrap()
                .count()
        };
        let before = packs();
        assert!(
            super::show(&mirror, "HEAD", "caller.ts")
                .ok()
                .flatten()
                .is_none()
        );
        assert_eq!(packs(), before);
    }

    #[test]
    fn a_legacy_choice_beyond_the_history_budget_has_an_inconclusive_origin() {
        let root = scratch("history-budget");
        let mut record = String::from(
            "[[decision]]\nkind='ambiguous-link'\ncall='a::b::c'\ntarget='b::http::GET::/x'\nby='human'\n",
        );
        for _ in 0..=super::LEGACY_HISTORY_MAX {
            record.push_str("# comment\n");
            write(&root, "meada.decisions.toml", record.as_bytes());
            commit(&root, "unrelated change to the decision file");
        }
        let choices = crate::decisions::load(&root).unwrap();
        let d = &choices.items[0];
        let origins = super::legacy_origins(&root, [(d.call.as_str(), d)].into());
        assert_eq!(origins.get(d.call.as_str()), Some(&None));
        assert_eq!(super::changed_since(&root, "missing-revision", "b"), None);
    }

    fn range<'a>(base: &'a str, head: &'a str) -> Changes<'a> {
        Changes::Range { base, head }
    }

    fn sorted(mut changes: Vec<(String, Change)>) -> Vec<(String, Change)> {
        changes.sort_by(|a, b| a.0.cmp(&b.0));
        changes
    }

    #[test]
    fn show_gives_the_bytes_at_a_rev() {
        let dir = scratch("show-bytes");
        std::fs::create_dir_all(dir.join("web")).unwrap();
        write(&dir, "web/yarn.lock", b"old\n");
        commit(&dir, "base");
        write(&dir, "web/yarn.lock", b"new\n");
        commit(&dir, "head");
        assert_eq!(
            super::show(&dir, "HEAD~1", "web/yarn.lock")
                .unwrap()
                .unwrap(),
            b"old\n"
        );
        assert_eq!(
            super::show(&dir, "HEAD", "web/yarn.lock").unwrap().unwrap(),
            b"new\n"
        );
        assert_eq!(range("HEAD~1", "HEAD").base(), Some("HEAD~1"));
        assert_eq!(Changes::Uncommitted.base(), Some("HEAD"));
        assert_eq!(Changes::Files(&[]).base(), None);
    }

    #[test]
    fn show_of_a_path_absent_at_the_rev_is_none() {
        let dir = scratch("show-absent");
        std::fs::create_dir_all(dir.join("web")).unwrap();
        write(&dir, "web/a.ts", b"a\n");
        commit(&dir, "base");
        assert_eq!(super::show(&dir, "HEAD", "web/yarn.lock").unwrap(), None);
        assert_eq!(super::show(&dir, "HEAD", "web").unwrap(), None);
    }

    #[test]
    fn show_with_a_bad_rev_is_an_error() {
        let dir = scratch("show-bad-rev");
        write(&dir, "a.ts", b"a\n");
        commit(&dir, "base");
        assert!(super::show(&dir, "no-such-rev", "a.ts").is_err());
        assert!(super::show(&dir, "--output=x", "a.ts").is_err());
    }

    #[test]
    fn show_refuses_a_rev_git_would_read_as_an_option() {
        let dir = scratch("show-dash-rev");
        write(&dir, "a.ts", b"a\n");
        commit(&dir, "base");
        git(&dir, &["branch", "a.ts"]);
        let err = super::show(&dir, "--format=x", "a.ts").unwrap_err();
        assert_eq!(
            err.to_string(),
            crate::msg::Msg::TraceChangesValue("--format=x").text()
        );
    }

    #[test]
    fn a_regular_file_is_read_up_to_one_past_its_cap() {
        let dir = scratch("regular-file");
        write(&dir, "a.json", b"0123456789");
        write(&dir, "real.json", b"{}");
        std::os::unix::fs::symlink(dir.join("real.json"), dir.join("link.json")).unwrap();
        assert_eq!(super::regular(&dir.join("a.json"), 4).unwrap(), b"01234");
        assert_eq!(
            super::regular(&dir.join("a.json"), 64).unwrap(),
            b"0123456789"
        );
        assert!(super::regular(&dir.join("link.json"), 64).is_none());
        assert!(super::regular(&dir.join("missing.json"), 64).is_none());
        assert!(super::regular(&dir, 64).is_none());
    }

    #[test]
    fn show_keeps_bytes_that_are_not_utf8() {
        let dir = scratch("show-bytes-raw");
        let raw = [0xff, 0xfe, b'\n', 0x80];
        write(&dir, "raw.bin", &raw);
        commit(&dir, "base");
        assert_eq!(super::show(&dir, "HEAD", "raw.bin").unwrap().unwrap(), raw);
        assert!(
            super::show_up_to(&dir, "HEAD", "raw.bin", Some(raw.len() as u64 - 1))
                .unwrap()
                .is_none()
        );
        assert_eq!(
            super::show_up_to(&dir, "HEAD", "raw.bin", Some(raw.len() as u64))
                .unwrap()
                .unwrap(),
            raw
        );
    }

    #[test]
    fn a_range_gives_the_lines_of_its_head() {
        let dir = scratch("range-lines");
        write(&dir, "kept.ts", b"a\nb\nc\nd\n");
        write(&dir, "gone.ts", b"x\n");
        commit(&dir, "base");
        write(&dir, "kept.ts", b"a\nB\nc\nd\ne\n");
        std::fs::remove_file(dir.join("gone.ts")).unwrap();
        write(&dir, "new.ts", b"1\n2\n3\n");
        commit(&dir, "head");
        let changes = sorted(range("HEAD~1", "HEAD").read(&dir).unwrap());
        assert_eq!(
            changes,
            [
                ("gone.ts".to_string(), Change::Deleted),
                ("kept.ts".to_string(), Change::Lines(vec![(2, 2), (5, 5)])),
                ("new.ts".to_string(), Change::Lines(vec![(1, 3)])),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_with_no_hunk_is_a_whole_file() {
        let dir = scratch("no-hunk");
        write(&dir, "image.bin", b"\x00\x01\x02");
        write(&dir, "run.sh", b"echo\n");
        write(&dir, "gone.bin", b"\x00\x09");
        write(&dir, "gone-empty", b"");
        commit(&dir, "base");
        write(&dir, "image.bin", b"\x00\x03\x04");
        git(&dir, &["update-index", "--chmod=+x", "run.sh"]);
        std::fs::set_permissions(
            dir.join("run.sh"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        std::fs::remove_file(dir.join("gone.bin")).unwrap();
        std::fs::remove_file(dir.join("gone-empty")).unwrap();
        write(&dir, "new-empty", b"");
        git(&dir, &["add", "new-empty"]);
        let whole = [
            ("gone-empty".to_string(), Change::Deleted),
            ("gone.bin".to_string(), Change::Deleted),
            ("image.bin".to_string(), Change::Untracked),
            ("new-empty".to_string(), Change::Untracked),
            ("run.sh".to_string(), Change::Untracked),
        ];
        assert_eq!(sorted(Changes::Uncommitted.read(&dir).unwrap()), whole);
        assert_eq!(uncommitted(&dir).unwrap(), []);
        commit(&dir, "head");
        assert_eq!(sorted(range("HEAD~1", "HEAD").read(&dir).unwrap()), whole);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_path_with_a_space_is_read() {
        let dir = scratch("space");
        write(&dir, "my file.ts", b"a\n");
        write(&dir, "a\u{e7}\u{e3}o.ts", b"a\n");
        commit(&dir, "base");
        write(&dir, "my file.ts", b"b\n");
        write(&dir, "a\u{e7}\u{e3}o.ts", b"b\n");
        commit(&dir, "head");
        let lines = || Change::Lines(vec![(1, 1)]);
        let expected = [
            ("a\u{e7}\u{e3}o.ts".to_string(), lines()),
            ("my file.ts".to_string(), lines()),
        ];
        assert_eq!(
            sorted(range("HEAD~1", "HEAD").read(&dir).unwrap()),
            expected
        );
        let files = ["my file.ts".to_string(), "a\u{e7}\u{e3}o.ts".to_string()];
        assert_eq!(
            sorted(Changes::Files(&files).read(&dir).unwrap()),
            [
                ("a\u{e7}\u{e3}o.ts".to_string(), Change::Untracked),
                ("my file.ts".to_string(), Change::Untracked),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_range_changes_nothing() {
        let dir = scratch("empty-range");
        write(&dir, "a.ts", b"a\n");
        commit(&dir, "base");
        assert_eq!(range("HEAD", "HEAD").read(&dir).unwrap(), []);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_mark_a_missing_path_deleted() {
        let dir = scratch("files-missing");
        write(&dir, "a.ts", b"a\n");
        let files = ["a.ts".to_string(), "./sub/../gone.ts".to_string()];
        assert_eq!(
            Changes::Files(&files).read(&dir).unwrap(),
            [
                ("a.ts".to_string(), Change::Untracked),
                ("gone.ts".to_string(), Change::Deleted),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_range_refuses_a_revision_shaped_as_an_option() {
        let dir = scratch("range-option");
        write(&dir, "a.ts", b"a\n");
        commit(&dir, "base");
        let written = dir.join("written");
        let base = format!("--output={}", written.display());
        let refused = range(&base, "HEAD").read(&dir).err().map(|e| e.to_string());
        assert!(refused.is_some_and(|e| e.contains("`--changes` takes")));
        assert!(!written.exists(), "git took the base as an option");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_refuse_a_directory() {
        let dir = scratch("files-directory");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        write(&dir, "sub/a.ts", b"a\n");
        let files = ["sub".to_string()];
        let refused = Changes::Files(&files)
            .read(&dir)
            .err()
            .map(|e| e.to_string());
        assert!(refused.is_some_and(|e| e.contains("`sub` is a directory")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn files_take_a_symlink_to_a_directory() {
        let dir = scratch("files-symlink");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::os::unix::fs::symlink("sub", dir.join("link")).unwrap();
        let files = ["link".to_string()];
        assert_eq!(
            Changes::Files(&files).read(&dir).unwrap(),
            [("link".to_string(), Change::Untracked)]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_refuse_a_path_outside() {
        let dir = scratch("files-outside");
        for path in ["../x.ts", "/etc/hosts", "a/../../x.ts", ""] {
            let files = [path.to_string()];
            let refused = Changes::Files(&files)
                .read(&dir)
                .err()
                .map(|e| e.to_string());
            assert!(
                refused
                    .as_ref()
                    .is_some_and(|e| e.contains("not a path inside the repository")),
                "{path:?}: {refused:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_refusal_of_another_owner_is_recognized() {
        let stderr = "fatal: detected dubious ownership in repository at '/srv/web'\n\
                      To add an exception for this directory, call:\n";
        assert!(is_dubious(stderr));
        assert!(!is_dubious("fatal: not a git repository\n"));
    }

    #[test]
    fn only_a_trusted_mirror_gets_safe_directory() {
        let dir = std::env::temp_dir().join(format!("meada-trust-{}", std::process::id()));
        let (listed, other) = (dir.join("listed"), dir.join("other"));
        std::fs::create_dir_all(&listed).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let args = |dir: &std::path::Path| -> Vec<String> {
            let git = command(dir);
            (git.get_args())
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(args(&listed)[0], "-C");
        trust(&listed);
        let real = listed.canonicalize().unwrap();
        let option = format!("safe.directory={}", real.display());
        assert_eq!(args(&listed)[..2], ["-c".to_string(), option]);
        assert_eq!(args(&other)[0], "-C");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_under_an_isolated_directory_reads_no_system_or_global_configuration() {
        let dir = std::env::temp_dir().join(format!("meada-isolate-{}", std::process::id()));
        let (pulled, other) = (dir.join("pulled"), dir.join("other"));
        std::fs::create_dir_all(pulled.join("mirror")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let envs = |dir: &std::path::Path| -> Vec<(String, String)> {
            let git = command(dir);
            let mut envs: Vec<_> = (git.get_envs())
                .map(|(k, v)| {
                    let v = v.map(|v| v.to_string_lossy().into_owned());
                    (k.to_string_lossy().into_owned(), v.unwrap_or_default())
                })
                .collect();
            envs.sort();
            envs
        };
        let offline = [
            ("GIT_ALLOW_PROTOCOL".to_string(), String::new()),
            ("GIT_NO_LAZY_FETCH".to_string(), "1".to_string()),
        ];
        assert_eq!(envs(&other), offline);
        isolate(&pulled);
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let expected = [
            offline[0].clone(),
            ("GIT_CONFIG_GLOBAL".to_string(), null.to_string()),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
            offline[1].clone(),
        ];
        assert_eq!(envs(&pulled.join("mirror")), expected);
        let git = command(&pulled.join("mirror"));
        let args: Vec<_> = git.get_args().map(|a| a.to_string_lossy()).collect();
        assert_eq!(args[..2], ["-c", "core.fsmonitor=false"]);
        assert_eq!(envs(&other), offline);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_relative_path_folds_against_its_directory() {
        assert_eq!(relative("", "core"), Some("core".into()));
        assert_eq!(relative("app/web", "../core"), Some("app/core".into()));
        assert_eq!(relative("app", "./x/./y"), Some("app/x/y".into()));
        assert_eq!(relative("app", "."), Some("app".into()));
        assert_eq!(relative("app", ".."), Some("".into()));
    }

    #[test]
    fn a_path_that_leaves_the_repository_keeps_its_dotdot_segments() {
        assert_eq!(relative("app", "../../x"), Some("../x".into()));
        assert_eq!(relative("", "../x"), Some("../x".into()));
    }

    #[test]
    fn an_absolute_or_backslashed_path_folds_to_nothing() {
        assert_eq!(relative("app", "/etc"), None);
        assert_eq!(relative("app", "a\\b"), None);
    }

    #[test]
    fn remote_forms_of_one_repository_are_equal() {
        for url in [
            "git@github.com:Acme/Web.git",
            "ssh://git@github.com/acme/web.git",
            "ssh://git@github.com:22/acme/web",
            "https://github.com/acme/web.git",
            "https://user:token@GitHub.com/Acme/Web/",
            "http://github.com/acme/web",
            "  https://github.com/acme/web.git\n",
        ] {
            assert_eq!(normalize_remote(url), "github.com/acme/web", "{url}");
        }
    }

    #[test]
    fn nested_paths_and_other_hosts_are_kept() {
        assert_eq!(
            normalize_remote("git@gitlab.example.com:group/sub/api.git"),
            "gitlab.example.com/group/sub/api"
        );
        assert_eq!(
            normalize_remote("https://gitlab.example.com/group/sub/api"),
            "gitlab.example.com/group/sub/api"
        );
    }
}
