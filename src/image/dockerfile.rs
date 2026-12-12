use super::code::Code;
use crate::contract::{self, Probe};
use crate::iac::{Dockerfile, Node};
use std::collections::BTreeSet;
use std::path::Path;

type Unread = &'static str;

// ponytail: 256 paths bound the executions one build stores; a Dockerfile past it is not read.
const PATHS_MAX: usize = 256;

// ponytail: 16,384 entries bound the listing a hostile wildcard (`*/*/*/*`) walks; past it the
// Dockerfile is not read.
const WORK_MAX: usize = 16_384;

const BLANKS: [char; 5] = ['\t', '\x0b', '\x0c', '\r', ' '];

const SPACES: [char; 5] = ['\t', '\n', '\x0c', '\r', ' '];

// ponytail: a segment of up to 32 bytes (`requirements-*.txt`) counts an entry once and its
// listing nothing, as before #761; past it the reader's matching costs at most 255 bytes of a
// name times 32 per unit, about 134 million comparisons for `WORK_MAX`.
const PATTERN_STEP: usize = 32;

pub(super) fn sources(text: &str) -> Result<Vec<String>, Unread> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines() {
        let Some((name, value)) = line
            .trim_start()
            .strip_prefix('#')
            .and_then(|c| c.split_once('='))
        else {
            break;
        };
        let name = name.trim_start().trim_end_matches(SPACES);
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            break;
        }
        if name.eq_ignore_ascii_case("escape") && value.trim_matches(SPACES) != "\\" {
            return Err("an escape directive");
        }
    }
    let mut found = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let mut piece = line.trim_start();
        if piece.is_empty() || piece.starts_with('#') {
            continue;
        }
        let mut logical = String::new();
        while let Some(head) = continued(piece) {
            logical.push_str(head);
            piece = "";
            for next in lines.by_ref() {
                let bare = next.trim_start();
                if !(bare.is_empty() || bare.starts_with('#')) {
                    piece = next;
                    break;
                }
            }
        }
        logical.push_str(piece);
        let logical = logical.trim();
        if !logical.is_empty() {
            instruction(logical, &mut lines, &mut found)?;
        }
    }
    Ok(found)
}

fn continued(line: &str) -> Option<&str> {
    let head = line.trim_end_matches([' ', '\t']).strip_suffix('\\')?;
    (!head.ends_with('\\')).then_some(head)
}

fn instruction(
    line: &str,
    lines: &mut std::str::Lines<'_>,
    found: &mut Vec<String>,
) -> Result<(), Unread> {
    let (word, args) = line.split_once(BLANKS).unwrap_or((line, ""));
    let (word, args) = (word.to_ascii_uppercase(), args.trim_start_matches(BLANKS));
    match word.as_str() {
        "COPY" | "ADD" => copy(word == "ADD", args, found)?,
        "RUN" => run(args, found)?,
        "ONBUILD" | "FROM" | "ARG" | "ENV" | "WORKDIR" | "CMD" | "ENTRYPOINT" | "EXPOSE"
        | "LABEL" | "USER" | "VOLUME" | "HEALTHCHECK" | "STOPSIGNAL" | "SHELL" | "MAINTAINER" => {}
        _ => return Err("an instruction this reader does not know"),
    }
    if found.len() > PATHS_MAX {
        return Err("more sources than the reader keeps");
    }
    if line.contains("<<") && takes_heredocs(&word, args)? {
        for (delimiter, tabs) in heredocs(line)? {
            let ends = |l: &str| {
                let l = l.trim_end_matches('\r');
                (if tabs { l.trim_start_matches('\t') } else { l }) == delimiter
            };
            if !lines.by_ref().any(ends) {
                return Err("a heredoc with no end");
            }
        }
    }
    Ok(())
}

fn takes_heredocs(word: &str, args: &str) -> Result<bool, Unread> {
    let (word, args) = match word {
        "ONBUILD" => {
            let args = args.trim();
            let (word, args) = args.split_once(BLANKS).unwrap_or((args, ""));
            (word.to_ascii_uppercase(), args.trim_start_matches(BLANKS))
        }
        _ => (word.to_string(), args),
    };
    Ok(matches!(word.as_str(), "RUN" | "COPY" | "ADD")
        && serde_json::from_str::<Vec<String>>(flags(args)?.1).is_err())
}

fn heredocs(line: &str) -> Result<Vec<(String, bool)>, Unread> {
    let words = words(line)?.unwrap_or_default();
    Ok(words.iter().filter_map(|word| heredoc(word)).collect())
}

fn heredoc(word: &str) -> Option<(String, bool)> {
    let rest = word.trim_start_matches(|c: char| c.is_ascii_digit());
    let rest = rest.strip_prefix("<<")?;
    let (tabs, rest) = rest.strip_prefix('-').map_or((false, rest), |r| (true, r));
    let rest = rest.trim_start_matches(SPACES);
    if rest.contains('<') {
        return None;
    }
    let (mut name, mut quote, mut chars) = (String::new(), None, rest.chars().peekable());
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None, '\\') => name.extend(chars.next()),
            (Some('"'), '\\') => name.push(
                chars
                    .next_if(|e| matches!(e, '"' | '$' | '\\'))
                    .unwrap_or(c),
            ),
            (None, c) if c.is_whitespace() => return None,
            (_, c) => name.push(c),
        }
    }
    (quote.is_none() && !name.is_empty()).then_some((name, tabs))
}

fn words(line: &str) -> Result<Option<Vec<String>>, Unread> {
    let (mut out, mut word, mut chars) = (Vec::new(), String::new(), line.chars().peekable());
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            continue;
        }
        word.push(c);
        match c {
            '\\' => word.extend(chars.next()),
            '\'' | '"' => loop {
                let Some(q) = chars.next() else {
                    return Ok(None);
                };
                word.push(q);
                match q {
                    _ if q == c => break,
                    '\\' if c == '"' => word.extend(chars.next()),
                    '$' if c == '"' => variable(&mut chars, &mut word)?,
                    _ => {}
                }
            },
            '$' => variable(&mut chars, &mut word)?,
            '<' if chars.next_if_eq(&'<').is_some() => {
                word.push('<');
                word.extend(std::iter::from_fn(|| {
                    chars.next_if(|b| matches!(b, ' ' | '\t' | '\r'))
                }));
            }
            _ => {}
        }
    }
    out.extend((!word.is_empty()).then_some(word));
    Ok(Some(out))
}

fn variable(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    word: &mut String,
) -> Result<(), Unread> {
    if chars.next_if_eq(&'{').is_none() {
        return Ok(());
    }
    let name: String =
        std::iter::from_fn(|| chars.next_if(|c| c.is_ascii_alphanumeric() || *c == '_')).collect();
    let plain = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    if !plain || chars.next_if_eq(&'}').is_none() {
        return Err("a variable form this reader does not expand");
    }
    word.push('{');
    word.push_str(&name);
    word.push('}');
    Ok(())
}

type Flags = Vec<(String, String)>;

fn flags(mut args: &str) -> Result<(Flags, &str), Unread> {
    let mut out = Vec::new();
    while let Some(rest) = args.strip_prefix("--") {
        let (flag, tail) = rest.split_once(BLANKS).unwrap_or((rest, ""));
        if flag.contains(['"', '\'']) {
            return Err("a quoted flag");
        }
        if !flag.is_ascii() {
            return Err("a flag past ASCII");
        }
        let (name, value) = flag.split_once('=').unwrap_or((flag, ""));
        out.push((name.to_ascii_lowercase(), value.to_string()));
        args = tail.trim_start_matches(BLANKS);
    }
    Ok((out, args.trim()))
}

fn copy(add: bool, args: &str, found: &mut Vec<String>) -> Result<(), Unread> {
    let (flags, args) = flags(args)?;
    let (mut from, mut parents) = (false, false);
    for (name, value) in &flags {
        match name.as_str() {
            "from" => from = !value.is_empty(),
            "parents" => parents = !value.eq_ignore_ascii_case("false"),
            "chown" | "chmod" | "link" | "exclude" | "keep-git-dir" | "checksum" | "unpack" => {}
            _ => return Err("a COPY or ADD flag this reader does not know"),
        }
    }
    let words = serde_json::from_str::<Vec<String>>(args).unwrap_or_else(|_| {
        (args.split(BLANKS).filter(|w| !w.is_empty()))
            .map(str::to_string)
            .collect()
    });
    let Some((_, sources)) = words.split_last().filter(|(_, s)| !s.is_empty()) else {
        return Err("a COPY or ADD with no destination");
    };
    for source in sources.iter().filter(|_| !from) {
        let remote = add && (source.contains("://") || source.starts_with("git@"));
        if remote || heredoc(source).is_some() {
            continue;
        }
        if parents && source.contains("**") {
            return Err("a ** wildcard with --parents");
        }
        found.push(normalize(source)?);
    }
    Ok(())
}

fn run(args: &str, found: &mut Vec<String>) -> Result<(), Unread> {
    for (_, value) in flags(args)?.0.iter().filter(|(name, _)| name == "mount") {
        let (mut kind, mut source, mut from) = (String::from("bind"), ".", "");
        for option in value.split(',') {
            let (key, v) = option.split_once('=').unwrap_or((option, ""));
            match key.to_ascii_lowercase().as_str() {
                "type" => kind = v.to_ascii_lowercase(),
                "source" | "src" => source = v,
                "from" => from = v,
                _ => {}
            }
        }
        if kind.contains('$') {
            return Err("a mount type with a variable");
        }
        if kind == "bind" && from.is_empty() {
            found.push(normalize(source)?);
        }
    }
    Ok(())
}

fn normalize(source: &str) -> Result<String, Unread> {
    if source.contains('$') {
        return Err("a source with a variable");
    }
    if source.contains(['"', '\'', '`', '\\']) {
        return Err("a quoted or escaped source");
    }
    let mut parts: Vec<&str> = Vec::new();
    for step in source.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                parts.pop().ok_or("a source outside the build context")?;
            }
            step => parts.push(step),
        }
    }
    Ok(match parts.is_empty() {
        true => ".".into(),
        false => parts.join("/"),
    })
}

enum Tok {
    Star,
    Any,
    Lit(char),
    Class(bool, Vec<(char, char)>),
}

fn compile(segment: &str) -> Option<Vec<Tok>> {
    let mut out = Vec::new();
    let mut chars = segment.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(match c {
            '*' if matches!(out.last(), Some(Tok::Star)) => continue,
            '*' => Tok::Star,
            '?' => Tok::Any,
            '[' => {
                let negated = chars.next_if_eq(&'^').is_some();
                let mut ranges = Vec::new();
                loop {
                    let lo = chars.next()?;
                    if lo == ']' && !ranges.is_empty() {
                        break;
                    }
                    if matches!(lo, ']' | '-') {
                        return None;
                    }
                    let hi = match chars.next_if_eq(&'-') {
                        Some(_) => chars.next().filter(|c| !matches!(c, ']' | '-'))?,
                        None => lo,
                    };
                    ranges.push((lo, hi));
                }
                Tok::Class(negated, ranges)
            }
            c => Tok::Lit(c),
        });
    }
    Some(out)
}

fn fits(tokens: &[Tok], name: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let one = |t: &Tok, c: char| match t {
        Tok::Any => true,
        Tok::Lit(l) => *l == c,
        Tok::Class(negated, ranges) => {
            ranges.iter().any(|&(lo, hi)| lo <= c && c <= hi) != *negated
        }
        Tok::Star => false,
    };
    let (mut at, mut i, mut back) = (0, 0, None);
    while i < name.len() {
        match tokens.get(at) {
            Some(Tok::Star) => {
                back = Some((at + 1, i));
                at += 1;
                continue;
            }
            Some(t) if one(t, name[i]) => {
                at += 1;
                i += 1;
                continue;
            }
            _ => {}
        }
        let Some((token, from)) = back else {
            return false;
        };
        (at, i, back) = (token, from + 1, Some((token, from + 1)));
    }
    tokens[at..].iter().all(|t| matches!(t, Tok::Star))
}

pub(super) fn file_matches(pattern: &str, file: &str) -> bool {
    let mut names = file.split('/');
    pattern.split('/').all(|segment| {
        names.next().is_some_and(|name| {
            if segment.contains(['*', '?', '[']) {
                compile(segment).is_some_and(|tokens| fits(&tokens, name))
            } else {
                segment == name
            }
        })
    }) && names.next().is_none()
}

fn reach(root: &Path, path: &str) -> Probe {
    let (mut at, mut last) = (String::new(), Probe::Dir);
    let mut steps = path
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .peekable();
    while let Some(step) = steps.next() {
        if !at.is_empty() {
            at.push('/');
        }
        at.push_str(step);
        last = contract::probe(root, &at);
        match last {
            Probe::Dir => {}
            Probe::File if steps.peek().is_some() => return Probe::Missing,
            _ => return last,
        }
    }
    last
}

fn join(dir: &str, name: &str) -> String {
    match dir.is_empty() {
        true => name.into(),
        false => format!("{dir}/{name}"),
    }
}

struct Walk<'a> {
    matches: usize,
    root: &'a Path,
    work: usize,
    found: BTreeSet<String>,
}

impl Walk<'_> {
    fn step(&mut self, dir: &str, steps: &[&str]) -> Result<(), Unread> {
        let Some((head, rest)) = steps.split_first() else {
            return Ok(());
        };
        if !head.contains(['*', '?', '[']) {
            let path = join(dir, head);
            let kind = contract::probe(self.root, &path);
            return self.take(path, kind, rest);
        }
        let tokens = compile(head).ok_or("a malformed wildcard")?;
        let entries = contract::list(self.root, dir).ok_or("a directory too large to list")?;
        let weight = head.len().div_ceil(PATTERN_STEP);
        let compiled = usize::from(weight > 1);
        self.spend((entries.len().saturating_add(compiled)).saturating_mul(weight))?;
        for (name, kind) in entries.into_iter().filter(|(name, _)| fits(&tokens, name)) {
            self.take(join(dir, &name), kind, rest)?;
        }
        Ok(())
    }

    fn spend(&mut self, work: usize) -> Result<(), Unread> {
        self.work = self.work.saturating_add(work);
        match self.work > WORK_MAX {
            true => Err("more files than the reader examines"),
            false => Ok(()),
        }
    }

    fn take(&mut self, path: String, kind: Probe, rest: &[&str]) -> Result<(), Unread> {
        self.spend(1)?;
        match (kind, rest.is_empty()) {
            (Probe::Link, _) => Err("a symbolic link"),
            (Probe::Dir | Probe::File, true) => {
                self.matches += 1;
                self.found.insert(path);
                match self.found.len() > PATHS_MAX {
                    true => Err("more paths than the reader keeps"),
                    false => Ok(()),
                }
            }
            (Probe::Dir, false) => self.step(&path, rest),
            _ => Ok(()),
        }
    }
}

fn load(
    root: &Path,
    context: &str,
    dockerfile: Option<&Dockerfile>,
) -> (String, Result<String, Unread>) {
    if let Some(inline) = dockerfile.filter(|d| d.inline) {
        let text = match inline.text.trim().is_empty() {
            true => Err("an empty dockerfile_inline"),
            false => Ok(inline.text.clone()),
        };
        return ("dockerfile_inline".into(), text);
    }
    let written = dockerfile.map_or("Dockerfile", |d| d.text.as_str());
    if written.is_empty() || written.starts_with('/') || written.contains(['$', ':', '\\', '~']) {
        return (written.into(), Err("a path this reader does not follow"));
    }
    let dir = if context == "." { "" } else { context };
    let Some(path) = crate::iac::joined(dir, written) else {
        return (written.into(), Err("a path outside the repository"));
    };
    let why = match reach(root, &path) {
        Probe::File => None,
        Probe::Missing => Some("missing"),
        Probe::Link => Some("a symbolic link"),
        _ => Some("not a file"),
    };
    let text = match why {
        Some(why) => Err(why),
        None => contract::read(root, &path)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or("unreadable, too large or not UTF-8"),
    };
    (path, text)
}

fn taken(
    root: &Path,
    context: &str,
    text: &str,
) -> Result<(BTreeSet<String>, Vec<String>), Unread> {
    let mut missing = Vec::new();
    let dir = if context == "." { "" } else { context };
    let mut walk = Walk {
        root,
        work: 0,
        matches: 0,
        found: BTreeSet::new(),
    };
    for source in sources(text)? {
        match source.as_str() {
            "." => {
                walk.found.insert(context.to_string());
            }
            _ => {
                let before = walk.matches;
                walk.step(dir, &source.split('/').collect::<Vec<_>>())?;
                if before == walk.matches {
                    missing.push(join(dir, &source));
                }
            }
        }
    }
    Ok((walk.found, missing))
}

enum Build {
    Pipeline,
    Compose,
    ComposeWithImage,
}

fn footprint(
    root: &Path,
    context: &str,
    text: Result<String, Unread>,
    label: &str,
    build: Build,
) -> (BTreeSet<String>, bool, String, Vec<String>) {
    let mut missing = Vec::new();
    let why = match text.and_then(|s| taken(root, context, &s)) {
        Err(reason) => format!("Dockerfile {label} not read: {reason}"),
        Ok((_, absent)) if !absent.is_empty() => {
            let why = format!(
                "Dockerfile {label}: missing local source {}",
                absent.join(", ")
            );
            missing = absent;
            why
        }
        // A readable Dockerfile can prove that no source comes from the local
        // context. Keep the named image as the route to its builder in that case.
        Ok((paths, _)) if paths.is_empty() && matches!(build, Build::ComposeWithImage) => {
            return (paths, false, format!("Dockerfile {label}"), missing);
        }
        Ok((paths, _)) if paths.is_empty() => format!("Dockerfile {label}: no local source"),
        Ok((mut paths, _)) => {
            if matches!(build, Build::Pipeline)
                && !paths.iter().any(|p| {
                    p == "."
                        || p == label
                        || label.strip_prefix(p).is_some_and(|s| s.starts_with('/'))
                })
            {
                paths.insert(label.into());
            }
            return (paths, false, format!("Dockerfile {label}"), missing);
        }
    };
    (BTreeSet::from([context.into()]), true, why, missing)
}

pub(super) fn built(
    root: &Path,
    at: &str,
    context: &str,
    dockerfile: &str,
) -> Result<super::config::Built, super::config::Why> {
    if reach(root, context) != Probe::Dir || reach(root, dockerfile) != Probe::File {
        return Err(super::config::Why::NoDockerfile(dockerfile.into()));
    }
    let text = contract::read(root, dockerfile)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or("unreadable, too large or not UTF-8");
    let (paths, inferred, reason, missing) =
        footprint(root, context, text, dockerfile, Build::Pipeline);
    Ok(super::config::Built {
        at: at.into(),
        dockerfile: dockerfile.into(),
        paths: paths.into_iter().collect(),
        inferred,
        reason,
        missing,
    })
}

pub(super) enum Compose {
    Code(Vec<Code>),
    /// A named build with a readable Dockerfile and no inputs from its context.
    ImageOnly,
}

/// Partial inputs retain the inferred context even when the service names an image.
pub(super) fn executions(root: &Path, node: &Node, room: usize) -> Compose {
    let Some(context) = node.build.as_ref().filter(|_| {
        node.ty == "service"
            && crate::iac::types::workload("compose", &node.ty).is_some_and(|w| w.code.is_some())
    }) else {
        return Compose::Code(Vec::new());
    };
    if context.text.contains([':', '\\']) || reach(root, &context.text) != Probe::Dir {
        return Compose::Code(Vec::new());
    }
    let base = format!("Compose build {}#{}.build", node.path, node.block);
    let (label, text) = load(root, &context.text, node.dockerfile.as_ref());
    let made = |paths: BTreeSet<String>, reason: String, inferred: bool| -> Vec<Code> {
        paths
            .into_iter()
            .map(|path| Code {
                address: node.address.clone(),
                root: node.root.clone(),
                path,
                reason: reason.clone(),
                inferred,
            })
            .collect()
    };
    let cost = |codes: &[Code]| {
        (codes.iter())
            .map(|c| c.address.len() + c.root.len() + c.path.len() + c.reason.len())
            .sum::<usize>()
    };
    let overridable =
        context.overridable || node.dockerfile.as_ref().is_some_and(|d| d.overridable);
    let unread = |why: Unread| {
        let reason = format!("{base}; Dockerfile {label} not read: {why}");
        made(BTreeSet::from([context.text.clone()]), reason, true)
    };
    let build = if node.build_image
        && node
            .image
            .as_ref()
            .is_some_and(|image| super::normalize(&image.text).is_some())
    {
        Build::ComposeWithImage
    } else {
        Build::Compose
    };
    let (paths, inferred, why, _) = footprint(root, &context.text, text, &label, build);
    if paths.is_empty() {
        return Compose::ImageOnly;
    }
    let codes = made(paths, format!("{base}; {why}"), inferred || overridable);
    if cost(&codes) <= room {
        return Compose::Code(codes);
    }
    let codes = unread("more stored paths than the summary has room for");
    if cost(&codes) <= room {
        Compose::Code(codes)
    } else {
        Compose::Code(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::iac::Resolved;
    use std::path::PathBuf;

    fn ok(text: &str) -> Vec<String> {
        sources(text).unwrap()
    }

    fn unread(text: &str) -> Unread {
        sources(text).unwrap_err()
    }

    fn repo(case: &str, files: &[&str]) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("meada-dockerfile-{case}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        dir
    }

    fn node(context: &str, dockerfile: Option<(&str, bool)>) -> Node {
        Node {
            address: "services.app".into(),
            root: ".".into(),
            ty: "service".into(),
            path: "compose.yaml".into(),
            block: "services.app".into(),
            build: Some(Resolved {
                text: context.into(),
                overridable: false,
            }),
            dockerfile: dockerfile.map(|(text, inline)| Dockerfile {
                text: text.into(),
                overridable: false,
                inline,
            }),
            ..Default::default()
        }
    }

    fn executions(root: &Path, node: &Node, room: usize) -> Vec<Code> {
        match super::executions(root, node, room) {
            Compose::Code(codes) => codes,
            Compose::ImageOnly => panic!("unnamed build cannot produce an image link"),
        }
    }

    fn paths(codes: &[Code]) -> Vec<&str> {
        codes.iter().map(|c| c.path.as_str()).collect()
    }

    #[test]
    fn copy_add_and_bind_mounts_give_their_sources_in_every_stage() {
        let text = "# syntax=docker/dockerfile:1\nFROM node:20 AS build\nWORKDIR /app\n\
            COPY package.json bun.lock ./\nCOPY --chown=1:1 ./frontend /app/frontend\n\
            ADD --link vendor/lib.tar.gz /opt/\n\
            RUN --mount=type=bind,source=src,target=/src --mount=type=cache,target=/c make\n\
            FROM scratch\nCOPY --from=build /app/dist /dist\nCOPY --from=nginx /etc/n.conf /etc/\n\
            ADD https://example.com/x.tgz /x\nADD git@github.com:acme/lib.git /lib\n\
            COPY [\"a b.txt\", \"c.txt\", \"/dest/\"]\nonbuild copy hooks /h\nrun echo $HOME\n";
        assert_eq!(
            ok(text),
            [
                "package.json",
                "bun.lock",
                "frontend",
                "vendor/lib.tar.gz",
                "src",
                "a b.txt",
                "c.txt"
            ]
        );
    }

    #[test]
    fn a_bind_mount_with_no_source_is_the_whole_context_and_other_mounts_read_nothing() {
        assert_eq!(ok("RUN --mount=type=bind,target=/x make"), ["."]);
        assert_eq!(ok("RUN --mount=target=/x,src=a/b make"), ["a/b"]);
        for mount in [
            "type=cache,target=/c",
            "type=tmpfs,target=/t",
            "type=secret,id=s",
            "type=ssh",
            "type=bind,from=build,source=src,target=/s",
            "type=bind,from=build,target=/s",
        ] {
            assert_eq!(
                ok(&format!("RUN --mount={mount} make")),
                Vec::<String>::new(),
                "{mount}"
            );
        }
    }

    #[test]
    fn a_heredoc_is_not_a_source_and_its_lines_are_not_instructions() {
        let text = "RUN <<EOF\nCOPY secret /x\nFOO unknown\nEOF\nCOPY <<-END /etc/f\n\
            \tCOPY more /y\n\tEND\nCOPY real /z\nRUN cat <<'X' <<\"Y\"\nCOPY a b\nX\nCOPY c d\nY\n";
        assert_eq!(ok(text), ["real"]);
        assert_eq!(unread("RUN <<EOF\nCOPY a b\n"), "a heredoc with no end");
    }

    #[test]
    fn a_double_angle_docker_does_not_read_as_a_heredoc_opens_none() {
        let text = "FROM x\nRUN echo 'use <<EOF here'\nCOPY backend /app\nRUN cat <<EOF >/x\nEOF\n";
        assert_eq!(ok(text), ["backend"]);
        for line in [
            "RUN echo \"a <<EOF\"",
            "RUN echo a\\ <<EOF",
            "RUN [\"sh\", \"-c\", \"cat <<EOF\"]",
            "RUN --network=none [\"cat\", \"<<EOF\"]",
            "ONBUILD ENV note <<EOF",
            "ONBUILD RUN [\"cat\", \"<<EOF\"]",
            "RUN echo 'open <<EOF",
        ] {
            assert_eq!(
                ok(&format!("{line}\nCOPY a /b\nRUN true\n")),
                ["a"],
                "{line}"
            );
        }
        assert_eq!(
            ok("ONBUILD ENV note <<'RUN true'\nCOPY a /b\nRUN true\n"),
            ["a"]
        );
        assert_eq!(ok("COPY <<<x /d"), ["<<<x"]);
    }

    #[test]
    fn a_heredoc_ends_at_its_name_as_docker_lexes_it() {
        assert_eq!(ok("RUN cat << EOF\nCOPY no /x\nEOF\nCOPY a /b\n"), ["a"]);
        assert_eq!(
            ok("RUN cat <<E\"O\"F 3<<'X Y'\nCOPY no /x\nEOF\nCOPY no /y\nX Y\nCOPY a /b\n"),
            ["a"]
        );
        assert_eq!(ok("ONBUILD RUN <<EOF\nCOPY no /x\nEOF\nCOPY a /b\n"), ["a"]);
        assert_eq!(
            ok("COPY <<EOF ${DIR}/f\nCOPY no /x\nEOF\nCOPY a /b\n"),
            ["a"]
        );
        assert_eq!(
            unread("RUN echo ${X:-a <<EOF b}\nCOPY a /b\n"),
            "a variable form this reader does not expand"
        );
    }

    #[test]
    fn a_mount_is_read_in_any_case_and_an_empty_from_is_the_context() {
        assert_eq!(
            ok("RUN --mount=type=BIND,source=backend,target=/b make"),
            ["backend"]
        );
        assert_eq!(ok("RUN --mount=TYPE=Bind,SRC=lib,target=/l make"), ["lib"]);
        assert_eq!(ok("RUN --mount=Source=lib,target=/l make"), ["lib"]);
        assert_eq!(
            ok("RUN --mount=type=bind,from=,source=x,target=/x make"),
            ["x"]
        );
        assert_eq!(ok("COPY --from= src /x"), ["src"]);
        assert_eq!(
            ok("RUN --mount=type=CACHE,target=/c --mount=type=bind,FROM=b,target=/s make"),
            Vec::<String>::new()
        );
        assert_eq!(
            unread("RUN --mount=type=${KIND},source=src,target=/s make"),
            "a mount type with a variable"
        );
    }

    #[test]
    fn a_double_star_under_parents_leaves_the_dockerfile_unread() {
        for text in [
            "COPY --parents ./src/**/*.py /app/",
            "COPY --parents=TRUE src/a**.py /app/",
        ] {
            assert_eq!(unread(text), "a ** wildcard with --parents", "{text}");
        }
        assert_eq!(ok("COPY src/**/*.py /app/"), ["src/**/*.py"]);
        assert_eq!(
            ok("COPY --parents=false src/**/*.py /app/"),
            ["src/**/*.py"]
        );
        assert_eq!(ok("COPY --parents ./src/*/x.py /app/"), ["src/*/x.py"]);
    }

    #[test]
    fn continuations_comments_and_case_do_not_hide_a_source() {
        let text =
            "copy a \\\n  # a comment inside\n  b \\\n\n  c /dest\n# COPY nope /x\n   Copy  d /e\n";
        assert_eq!(ok(text), ["a", "b", "c", "d"]);
        assert_eq!(ok("COPY a /b \\"), ["a"]);
        assert_eq!(ok("\u{feff}COPY a /b"), ["a"]);
    }

    #[test]
    fn a_continued_line_keeps_its_leading_blanks_so_two_sources_stay_two() {
        assert_eq!(
            ok("FROM x\nCOPY backend\\\n     frontend ./\n"),
            ["backend", "frontend"]
        );
        assert_eq!(
            ok("COPY backend \\\n\tfrontend ./"),
            ["backend", "frontend"]
        );
    }

    #[test]
    fn a_file_name_cut_by_a_continuation_is_still_two_sources() {
        assert_eq!(
            ok("COPY package.json\\\n     bun.lock ./\n"),
            ["package.json", "bun.lock"]
        );
        assert_eq!(ok("COPY a.json\\ \t\n  b.lock ./\n"), ["a.json", "b.lock"]);
    }

    #[test]
    fn a_line_ending_in_two_backslashes_does_not_continue() {
        assert_eq!(
            ok("FROM x\nRUN echo a\\\\\nCOPY frontend ./f\n"),
            ["frontend"]
        );
        assert_eq!(ok("COPY a \\\n\\\n  b /d\n"), ["a", "b"]);
        assert_eq!(ok("\\\n  COPY a /d\n"), ["a"]);
        assert_eq!(ok("COPY a /d\n\\"), ["a"]);
    }

    #[test]
    fn sources_are_normalized_from_the_context_root() {
        assert_eq!(ok("COPY /abs/./x//y/ ./ a/../b /d"), ["abs/x/y", ".", "b"]);
        assert_eq!(ok("COPY . ."), ["."]);
        assert_eq!(
            ok("COPY *.json app/*/x?.[ab] /d"),
            ["*.json", "app/*/x?.[ab]"]
        );
    }

    #[test]
    fn a_form_the_reader_does_not_parse_leaves_the_dockerfile_unread() {
        for (text, why) in [
            ("COPY $SRC /x", "a source with a variable"),
            ("COPY ${DIR}/app /x", "a source with a variable"),
            ("COPY src$$ /x", "a source with a variable"),
            (
                "RUN --mount=type=bind,source=$S,target=/x make",
                "a source with a variable",
            ),
            ("COPY ../x /y", "a source outside the build context"),
            ("COPY a/../../x /y", "a source outside the build context"),
            ("COPY \"a b\" /y", "a quoted or escaped source"),
            ("COPY a\\ b /y", "a quoted or escaped source"),
            ("RUN --mount=\"type=bind,source=a\" make", "a quoted flag"),
            (
                "COPY --bogus x /y",
                "a COPY or ADD flag this reader does not know",
            ),
            ("COPY --from=\"a\" x /y", "a quoted flag"),
            ("COPY only", "a COPY or ADD with no destination"),
            ("FOO bar", "an instruction this reader does not know"),
            ("# escape=`\nCOPY a /b", "an escape directive"),
            (
                "# syntax=docker/dockerfile:1\n# escape = `\nCOPY a /b",
                "an escape directive",
            ),
        ] {
            assert_eq!(unread(text), why, "{text}");
        }
        assert_eq!(ok("# escape=\\\nCOPY a /b"), ["a"]);
        assert_eq!(ok("FROM x\n# escape=`\nCOPY a /b"), ["a"]);
        assert_eq!(ok("\n# escape=`\nCOPY a /b"), ["a"]);
    }

    #[test]
    fn more_sources_than_the_ceiling_leave_the_dockerfile_unread() {
        let many = |n: usize| {
            (0..n)
                .map(|i| format!("COPY f{i} /x\n"))
                .collect::<String>()
        };
        assert_eq!(ok(&many(PATHS_MAX)).len(), PATHS_MAX);
        assert_eq!(
            unread(&many(PATHS_MAX + 1)),
            "more sources than the reader keeps"
        );
    }

    fn matched(pattern: &str, name: &str) -> bool {
        fits(&compile(pattern).unwrap(), name)
    }

    #[test]
    fn a_wildcard_segment_matches_as_filepath_match_does() {
        for (pattern, name, expected) in [
            ("*.py", "a.py", true),
            ("*.py", ".py", true),
            ("*.py", "a.pyc", false),
            ("a*b*c", "aXbYbc", true),
            ("a*b*c", "aXbYb", false),
            ("?", "a", true),
            ("?", "", false),
            ("?", "ab", false),
            ("[a-c]x", "bx", true),
            ("[a-c]x", "dx", false),
            ("[^a-c]x", "dx", true),
            ("[^a-c]x", "bx", false),
            ("[abc]", "b", true),
            ("v[0-9][0-9]", "v42", true),
            ("v[0-9][0-9]", "v4", false),
            ("**", "anything", true),
            ("é?", "éa", true),
        ] {
            assert_eq!(matched(pattern, name), expected, "{pattern} against {name}");
        }
        for malformed in ["[", "[a", "[]", "[]a]", "[-a]", "[a-]", "[a-", "[^]"] {
            assert!(compile(malformed).is_none(), "{malformed}");
        }
    }

    #[test]
    fn a_wildcard_costs_at_most_the_name_times_the_pattern() {
        let tokens = compile(&("*a".repeat(5) + "b")).unwrap();
        let name = "a".repeat(255);
        let start = std::time::Instant::now();
        assert!(!fits(&tokens, &name));
        assert!(fits(&tokens, &(name + "b")));
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn a_wildcard_source_gives_the_files_it_matches_and_a_star_stops_at_a_slash() {
        let root = repo(
            "wildcard",
            &[
                "Dockerfile",
                "app/a.py",
                "app/sub/b.py",
                "app/c.txt",
                "x1/package.json",
                "x2/package.json",
                "x3/other.json",
            ],
        );
        let run = |dockerfile: &str| {
            let node = node(".", Some(("Dockerfile", false)));
            std::fs::write(root.join("Dockerfile"), dockerfile).unwrap();
            executions(&root, &node, usize::MAX)
        };
        assert_eq!(paths(&run("COPY app/*.py /x")), ["app/a.py"]);
        assert_eq!(
            paths(&run("COPY app/* /x")),
            ["app/a.py", "app/c.txt", "app/sub"]
        );
        assert_eq!(
            paths(&run("COPY x?/package.json ./")),
            ["x1/package.json", "x2/package.json"]
        );
        assert_eq!(
            paths(&run("COPY */package.json ./")),
            ["x1/package.json", "x2/package.json"]
        );
        let rows = run("COPY app/*.go /x");
        assert_eq!(paths(&rows), ["."]);
        assert!(rows[0].inferred && rows[0].reason.contains("app/*.go"));
        assert_eq!(paths(&run("COPY a*/*/b.py /x")), ["app/sub/b.py"]);
        let (_, seen) = contract::probed(|| run("COPY app/*.py /x"));
        assert!(seen.reads.contains_key("app/"), "{:?}", seen.reads.keys());
        assert!(seen.reads.contains_key("Dockerfile"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_dockerfile_gives_each_path_it_takes_with_the_build_and_the_file_it_read() {
        let root = repo(
            "exact",
            &[
                "svc/Dockerfile.dev",
                "svc/src/a.py",
                "svc/pkg.json",
                "svc/lib/x.py",
            ],
        );
        std::fs::write(
            root.join("svc/Dockerfile.dev"),
            "FROM x\nCOPY src /app/src\nCOPY pkg.json missing.txt /app/\nRUN --mount=type=bind,source=lib,target=/l make\n",
        )
        .unwrap();
        let codes = executions(
            &root,
            &node("svc", Some(("Dockerfile.dev", false))),
            usize::MAX,
        );
        assert_eq!(paths(&codes), ["svc"]);
        assert!(codes[0].inferred && codes[0].reason.contains("svc/missing.txt"));
        std::fs::write(root.join("svc/missing.txt"), "").unwrap();
        let complete = executions(
            &root,
            &node("svc", Some(("Dockerfile.dev", false))),
            usize::MAX,
        );
        assert_eq!(
            paths(&complete),
            ["svc/lib", "svc/missing.txt", "svc/pkg.json", "svc/src"]
        );
        assert!(
            complete
                .iter()
                .all(|c| !c.inferred && c.address == "services.app")
        );
        // Sources are still relative to the build context when the Dockerfile is outside it.
        let codes = executions(
            &root,
            &node("svc/src", Some(("../Dockerfile.dev", false))),
            usize::MAX,
        );
        assert_eq!(paths(&codes), ["svc/src"]);
        assert!(codes[0].inferred && codes[0].reason.contains("svc/src/pkg.json"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn only_a_readable_build_can_rule_out_local_inputs() {
        let root = repo("named-empty", &["svc/Dockerfile"]);
        std::fs::write(root.join("svc/Dockerfile"), "FROM scratch\n").unwrap();
        let mut service = node("svc", None);
        service.build_image = true;
        service.image = Some(Resolved {
            text: "acme/shop:1".into(),
            overridable: false,
        });
        let read = || super::executions(&root, &service, usize::MAX);
        assert!(matches!(read(), Compose::ImageOnly));
        std::fs::remove_file(root.join("svc/Dockerfile")).unwrap();
        assert!(
            matches!(read(), Compose::Code(c) if c.len() == 1 && c[0].inferred && c[0].path == "svc")
        );
        std::fs::remove_dir(root.join("svc")).unwrap();
        assert!(matches!(read(), Compose::Code(c) if c.is_empty()));
    }

    #[test]
    fn an_inline_dockerfile_is_read_and_a_dockerfile_taking_nothing_runs_the_context() {
        let root = repo("inline", &["src/a.py", "Dockerfile"]);
        let inline = |text: &str| executions(&root, &node(".", Some((text, true))), usize::MAX);
        let codes = inline("FROM x\nCOPY src /app\n");
        assert_eq!(paths(&codes), ["src"]);
        assert!(
            codes[0].reason.ends_with("; Dockerfile dockerfile_inline"),
            "{}",
            codes[0].reason
        );
        for text in ["FROM scratch\nCOPY --from=build /a /b\n", "FROM scratch\n"] {
            let rows = inline(text);
            assert_eq!(paths(&rows), ["."]);
            assert!(rows[0].inferred && rows[0].reason.contains("no local source"));
        }
        std::fs::write(root.join("Dockerfile"), "FROM scratch\nRUN make\n").unwrap();
        let codes = executions(&root, &node(".", None), usize::MAX);
        assert_eq!(paths(&codes), ["."]);
        assert!(codes[0].inferred);
        assert!(
            inline("   \n")[0]
                .reason
                .contains("not read: an empty dockerfile_inline")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_dockerfile_not_read_leaves_the_whole_context_inferred_and_says_why() {
        let root = repo(
            "unread",
            &["src/a.py", "svc/Dockerfile", "svc/real/Dockerfile"],
        );
        std::fs::write(root.join("svc/Dockerfile"), "COPY $DIR /x\n").unwrap();
        for (context, dockerfile, why) in [
            ("src", None, "missing"),
            ("svc", None, "a source with a variable"),
            (
                ".",
                Some("/etc/Dockerfile"),
                "a path this reader does not follow",
            ),
            (".", Some("${DF}"), "a path this reader does not follow"),
            (".", Some("../Dockerfile"), "a path outside the repository"),
            (".", Some("svc"), "not a file"),
            (".", Some(""), "a path this reader does not follow"),
        ] {
            let codes = executions(
                &root,
                &node(context, dockerfile.map(|d| (d, false))),
                usize::MAX,
            );
            assert_eq!(paths(&codes), [context], "{context} {dockerfile:?}");
            assert!(codes[0].inferred, "{why}");
            let reason = &codes[0].reason;
            assert!(
                reason.starts_with("Compose build compose.yaml#services.app.build; Dockerfile "),
                "{reason}"
            );
            assert!(reason.ends_with(&format!(" not read: {why}")), "{reason}");
        }
        std::fs::write(root.join("svc/real/Dockerfile"), [0xff, 0xfe]).unwrap();
        let codes = executions(&root, &node("svc/real", None), usize::MAX);
        assert!(
            codes[0]
                .reason
                .ends_with("not read: unreadable, too large or not UTF-8")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_in_the_dockerfile_or_its_sources_is_not_followed() {
        let root = repo("links", &["real/Dockerfile", "real/a.py", "svc/x"]);
        std::os::unix::fs::symlink("../real/Dockerfile", root.join("svc/Dockerfile")).unwrap();
        let codes = executions(&root, &node("svc", None), usize::MAX);
        assert!(
            codes[0].reason.ends_with("not read: a symbolic link"),
            "{}",
            codes[0].reason
        );
        assert_eq!(paths(&codes), ["svc"]);
        std::fs::remove_file(root.join("svc/Dockerfile")).unwrap();
        std::os::unix::fs::symlink("../real", root.join("svc/link")).unwrap();
        for copy in [
            "COPY link /x",
            "COPY link/a.py /x",
            "COPY l*k /x",
            "COPY * /x",
        ] {
            std::fs::write(root.join("svc/Dockerfile"), copy).unwrap();
            let codes = executions(&root, &node("svc", None), usize::MAX);
            assert!(
                codes[0].reason.ends_with("not read: a symbolic link"),
                "{copy}: {}",
                codes[0].reason
            );
        }
        std::os::unix::fs::symlink("real", root.join("ctx")).unwrap();
        assert!(executions(&root, &node("ctx", None), usize::MAX).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_overridable_context_or_dockerfile_keeps_its_paths_inferred() {
        let root = repo("levels", &["src/a.py", "Dockerfile"]);
        std::fs::write(root.join("Dockerfile"), "COPY src /x\n").unwrap();
        let mut service = node(".", None);
        assert!(!executions(&root, &service, usize::MAX)[0].inferred);
        service.build.as_mut().unwrap().overridable = true;
        assert!(executions(&root, &service, usize::MAX)[0].inferred);
        let mut service = node(".", Some(("Dockerfile", false)));
        service.dockerfile.as_mut().unwrap().overridable = true;
        assert!(executions(&root, &service, usize::MAX)[0].inferred);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn paths_past_the_ceiling_or_the_room_leave_the_dockerfile_unread() {
        let many = |n: usize| {
            (0..n)
                .map(|i| format!("COPY f{i} /x\n"))
                .collect::<String>()
        };
        let files: Vec<String> = (0..=PATHS_MAX).map(|i| format!("f{i}")).collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        let root = repo("ceiling", &files);
        let run = |n| executions(&root, &node(".", Some((&many(n), true))), usize::MAX);
        assert_eq!(run(PATHS_MAX).len(), PATHS_MAX);
        assert_eq!(paths(&run(PATHS_MAX + 1)), ["."]);
        let codes = executions(&root, &node(".", Some(("COPY f* /x", true))), usize::MAX);
        assert_eq!(paths(&codes), ["."]);
        assert!(
            codes[0]
                .reason
                .ends_with("not read: more paths than the reader keeps")
        );
        let service = node(".", Some(("COPY f1 f2 f3 /x", true)));
        let whole = executions(&root, &service, 200);
        assert_eq!(paths(&whole), ["."]);
        assert!(
            whole[0]
                .reason
                .ends_with("more stored paths than the summary has room for")
        );
        assert!(executions(&root, &service, 10).is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_wildcard_examines_a_bounded_number_of_entries() {
        let dirs = 128;
        let per = WORK_MAX / dirs + 2;
        let files: Vec<String> = (0..dirs)
            .flat_map(|d| (0..per).map(move |f| format!("d{d}/f{f}")))
            .collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        let root = repo("work", &files);
        let start = std::time::Instant::now();
        let codes = executions(
            &root,
            &node(".", Some(("COPY */*.none /x", true))),
            usize::MAX,
        );
        assert!(
            codes[0]
                .reason
                .ends_with("not read: more files than the reader examines"),
            "{}",
            codes[0].reason
        );
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_wildcard_spends_every_entry_it_lists_and_its_length() {
        let names: Vec<String> = (0..4000)
            .map(|i| format!("{}{i}", "a".repeat(250)))
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let root = repo("nomatch", &names);
        let short: String = (0..255)
            .map(|i| format!("COPY *{}b{i} /x/\n", "a".repeat(27)))
            .collect();
        let class = "bcdefghijklmnopqrstuvwxyz".repeat(2000);
        let long = format!("COPY *[{class}] /x/\n");
        let empty = repo("empty", &[]);
        for i in 0..4000 {
            std::fs::create_dir_all(empty.join(format!("d{i}"))).unwrap();
        }
        let deep = format!("COPY */[{class}] /x/\n");
        for (case, dir, text) in [
            ("short", &root, short),
            ("long", &root, long),
            ("empty", &empty, deep),
        ] {
            let start = std::time::Instant::now();
            let codes = executions(dir, &node(".", Some((&text, true))), usize::MAX);
            let took = start.elapsed();
            let reason = codes.first().map(|c| c.reason.as_str());
            assert!(
                reason
                    .is_some_and(|r| r.ends_with("not read: more files than the reader examines")),
                "{case}: {reason:?} after {took:?}"
            );
            assert!(
                took < std::time::Duration::from_secs(10),
                "{case}: {took:?}"
            );
        }
        let one = format!("COPY {}*3999 /x/\n", "a".repeat(40));
        let codes = executions(&root, &node(".", Some((&one, true))), usize::MAX);
        let name = format!("{}3999", "a".repeat(250));
        assert_eq!(paths(&codes), [name.as_str()]);
        assert!(!codes[0].inferred, "{}", codes[0].reason);
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(empty);
    }

    #[test]
    fn a_short_wildcard_spends_one_unit_an_entry_up_to_the_cap() {
        for (matched, read) in [(96, true), (97, false)] {
            let names: Vec<String> = (0..4000)
                .map(|i| format!("{}{i}", if i < matched { "f" } else { "g" }))
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let root = repo("short", &names);
            let text = "COPY f* /x/\n".repeat(4);
            let codes = executions(&root, &node(".", Some((&text, true))), usize::MAX);
            assert_eq!(
                codes.len() == matched && !codes[0].inferred,
                read,
                "{matched}"
            );
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[test]
    fn a_no_break_space_stays_inside_a_source() {
        assert_eq!(
            ok("COPY backend\u{a0}frontend /out/"),
            ["backend\u{a0}frontend"]
        );
        let files = ["backend\u{a0}frontend", "backend/a.py", "frontend/b.ts"];
        let root = repo("nbsp", &files);
        let text = "FROM scratch\nCOPY backend\u{a0}frontend /out/\n";
        let codes = executions(&root, &node(".", Some((text, true))), usize::MAX);
        assert_eq!(paths(&codes), ["backend\u{a0}frontend"]);
        assert!(!codes[0].inferred);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_no_break_space_does_not_end_an_instruction() {
        assert_eq!(
            unread("COPY\u{a0}a /x/"),
            "an instruction this reader does not know"
        );
    }

    #[test]
    fn a_no_break_space_before_a_dash_dash_makes_no_flag() {
        assert_eq!(ok("COPY \u{a0}--from=x a /x/"), ["--from=x", "a"]);
        assert_eq!(ok("COPY --chown=1 \u{a0}--from=x a /x/"), ["--from=x", "a"]);
    }

    #[test]
    fn a_flag_past_ascii_leaves_the_dockerfile_unread() {
        for text in [
            "COPY --chown=1\u{a0}a /x/",
            "COPY --chown=jos\u{e0} a /x/",
            "COPY --chown=1\u{3000}a b /x/",
        ] {
            assert_eq!(unread(text), "a flag past ASCII", "{text:?}");
        }
    }

    #[test]
    fn a_no_break_space_after_onbuild_run_opens_no_heredoc() {
        assert_eq!(ok("ONBUILD RUN\u{a0}<<EOF\nCOPY a /x/\n"), ["a"]);
    }

    #[test]
    fn a_no_break_space_in_a_parser_directive_is_no_blank() {
        assert_eq!(ok("# escape\u{a0}=`\nCOPY a /x/\n"), ["a"]);
        assert_eq!(
            unread("# escape=\\\u{a0}\nCOPY a /x/\n"),
            "an escape directive"
        );
    }

    #[test]
    fn a_directory_past_the_listing_ceiling_is_not_listed() {
        let files: Vec<String> = (0..=contract::LIST_MAX)
            .map(|i| format!("big/f{i}"))
            .collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        let root = repo("list", &files);
        let codes = executions(
            &root,
            &node(".", Some(("COPY big/*.none /x", true))),
            usize::MAX,
        );
        assert!(
            codes[0]
                .reason
                .ends_with("not read: a directory too large to list"),
            "{}",
            codes[0].reason
        );
        std::fs::remove_file(root.join("big/f0")).unwrap();
        let codes = executions(
            &root,
            &node(".", Some(("COPY big/*.none /x", true))),
            usize::MAX,
        );
        assert_eq!(paths(&codes), ["."]);
        assert!(codes[0].inferred && codes[0].reason.contains("big/*.none"));
        let _ = std::fs::remove_dir_all(root);
    }
}
