use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn const_name(line: &str) -> Option<String> {
    let (_, rest) = line
        .split_once("const ")
        .filter(|_| !line.trim_start().starts_with("//"))?;
    rest.starts_with(|c: char| c.is_ascii_uppercase()).then(|| {
        (rest.chars())
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect()
    })
}

fn consts(text: &str) -> Vec<(String, bool)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(name) = const_name(line) else {
            continue;
        };
        let first = (0..i)
            .rev()
            .take_while(|j| {
                const_name(lines[*j]).is_some() || lines[*j].trim_start().starts_with("#[")
            })
            .last()
            .unwrap_or(i);
        let comments = lines[..first]
            .iter()
            .rev()
            .take_while(|l| l.trim_start().starts_with("//"));
        out.push((name, comments.into_iter().any(|l| l.contains("ponytail:"))));
    }
    out
}

fn marked(text: &str) -> Vec<String> {
    (consts(text).into_iter())
        .filter_map(|(name, marked)| marked.then_some(name))
        .collect()
}

fn limit_sources() -> Vec<(String, String)> {
    let mut files = Vec::new();
    sources(Path::new("src"), &mut files);
    sources(Path::new("meada-core/src"), &mut files);
    files
}

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push((
                path.display().to_string(),
                fs::read_to_string(&path).unwrap(),
            ));
        }
    }
}

#[test]
fn a_marker_counts_only_in_the_comment_block_right_above() {
    let text = "// ponytail: a ceiling\n/// Doc.\nconst A: u8 = 1;\n\nconst B: u8 = 2;\n\
                // ponytail: not this one\nfn f() {}\nconst C: u8 = 3;\n";
    assert_eq!(marked(text), vec!["A".to_string()]);
}

const NOT_CEILINGS: &[(&str, &str)] = &[
    (
        "MAX_AGE_MIN",
        "a minimum, the shortest `[oidc.github] max_age_seconds`",
    ),
    (
        "MAX_OUT",
        "a hostile-input test's allowance for what a reader returns, not a bound of the code",
    ),
];

fn looks_like_a_limit(name: &str) -> bool {
    name.starts_with("MAX_")
        || name.ends_with("_MAX")
        || name.ends_with("_LIMIT")
        || name.ends_with("_CAP")
}

fn limit_problems(files: &[(String, String)], allowed: &[(&str, &str)]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (path, text) in files {
        for (name, marked) in consts(text) {
            if marked && looks_like_a_limit(&name) && !seen.insert(name.clone()) {
                problems.push(format!(
                    "{path}: {name} is a second marked const of that name"
                ));
            }
            let excused = allowed.iter().any(|(n, _)| *n == name);
            if !marked && looks_like_a_limit(&name) && !excused {
                problems.push(format!(
                    "{path}: {name} is named like a limit but not marked"
                ));
            }
        }
    }
    problems
}

#[test]
fn every_limit_is_marked_once() {
    let files = limit_sources();
    let problems = limit_problems(&files, NOT_CEILINGS);
    assert!(
        problems.is_empty(),
        "mark a limit `ponytail:` with its reason, rename it, share it, or \
         add it to NOT_CEILINGS with its reason: {problems:#?}"
    );
    let unmarked: BTreeSet<String> = (files.iter())
        .flat_map(|(_, text)| consts(text))
        .filter_map(|(name, marked)| (!marked).then_some(name))
        .collect();
    for (name, reason) in NOT_CEILINGS {
        assert!(looks_like_a_limit(name) && !reason.is_empty(), "{name}");
        assert!(
            unmarked.contains(*name),
            "{name} is excused but no unmarked const has it"
        );
    }
}

#[test]
fn an_unmarked_or_repeated_limit_is_a_problem() {
    let file = |text: &str| vec![("a.rs".to_string(), text.to_string())];
    let run = "// ponytail: both\nconst A_MAX: u8 = 1;\nconst B_LIMIT: u8 = 2;\n";
    assert!(limit_problems(&file(run), &[]).is_empty());
    let bare = "const FOO_MAX: u8 = 1;\n";
    assert_eq!(limit_problems(&file(bare), &[]).len(), 1);
    assert!(limit_problems(&file(bare), &[("FOO_MAX", "a minimum")]).is_empty());
    let twice =
        "// ponytail: one\nconst A_MAX: u8 = 1;\n\n// ponytail: two\nconst A_MAX: u8 = 2;\n";
    assert_eq!(limit_problems(&file(twice), &[]).len(), 1);
    let two_files = [file(run), file(run)].concat();
    assert_eq!(limit_problems(&two_files, &[]).len(), 2);
}

fn agents_markdown() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "md") {
                let text = fs::read_to_string(&path).unwrap();
                out.push((path.display().to_string(), text));
            }
        }
    }
    let mut out = Vec::new();
    walk(Path::new("docs/agents"), &mut out);
    out
}

#[test]
fn every_relative_link_of_the_agents_docs_resolves() {
    let mut broken = Vec::new();
    for (path, text) in agents_markdown() {
        let mut rest = text.as_str();
        while let Some(at) = rest.find("](") {
            rest = &rest[at + 2..];
            let target = rest.split(')').next().unwrap();
            let file = target.split('#').next().unwrap();
            if file.is_empty() || file.contains(':') || target.contains(char::is_whitespace) {
                continue;
            }
            let dir = Path::new(&path).parent().unwrap();
            if !dir.join(file).exists() {
                broken.push(format!("{path}: {target}"));
            }
        }
    }
    assert!(
        broken.is_empty(),
        "links that resolve to no file: {broken:#?}"
    );
}

const STATE_PHRASES: &[&str] = &["not yet delivered", "planned", "not yet implemented"];

fn state_phrases(text: &str) -> Vec<&'static str> {
    let words = |t: &str| -> Vec<String> {
        (t.split(|c: char| !c.is_alphanumeric() && c != '_'))
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let text = words(text);
    (STATE_PHRASES.iter().copied())
        .filter(|phrase| {
            let phrase = words(phrase);
            text.windows(phrase.len()).any(|w| w == phrase.as_slice())
        })
        .collect()
}

#[test]
fn the_glossary_holds_no_sentence_of_state() {
    let glossary = fs::read_to_string("GLOSSARY.md").unwrap();
    assert_eq!(
        state_phrases(&glossary),
        Vec::<&str>::new(),
        "GLOSSARY.md defines terms; the roadmap and the site say what is delivered (#853)"
    );
}

#[test]
fn a_phrase_of_state_counts_across_a_line_break_and_not_inside_another_word() {
    assert_eq!(
        state_phrases("Accepted by ADR 0020; not yet\ndelivered: one workspace."),
        vec!["not yet delivered"]
    );
    assert_eq!(
        state_phrases("Unplanned work, a message delivered, `planned_values`."),
        Vec::<&str>::new()
    );
}

#[test]
fn changelog_union_merge_keeps_both_bullets() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("changelog-union-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::copy(root.join(".gitattributes"), dir.join(".gitattributes")).unwrap();
    let git = |args: &[&str]| {
        crate::common::git(&dir, args);
    };
    let write = |bullet: &str| {
        let text = format!("## [Unreleased]\n\n### Added\n\n- base\n{bullet}");
        fs::write(dir.join("CHANGELOG.md"), text).unwrap();
    };
    git(&["init", "-q", "-b", "main"]);
    write("");
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    git(&["checkout", "-qb", "side"]);
    write("- side\n");
    git(&["commit", "-qam", "side"]);
    git(&["checkout", "-q", "main"]);
    write("- main\n");
    git(&["commit", "-qam", "main"]);
    git(&["merge", "-q", "--no-edit", "side"]);
    let merged = fs::read_to_string(dir.join("CHANGELOG.md")).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert!(
        merged.contains("- main") && merged.contains("- side"),
        "{merged}"
    );
    assert!(!merged.contains("<<<<<<<"), "{merged}");
}

fn changelog_problems(text: &str) -> Vec<String> {
    let has_issue = |bullet: &str| {
        bullet
            .split('#')
            .skip(1)
            .any(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    let mut problems = Vec::new();
    let (mut section, mut headings, mut bullet) = (String::new(), BTreeSet::new(), String::new());
    let mut seen = BTreeSet::new();
    let end_bullet = |section: &str,
                      bullet: &mut String,
                      seen: &mut BTreeSet<String>,
                      problems: &mut Vec<String>| {
        if section.contains("[Unreleased]") && !bullet.is_empty() {
            if !has_issue(bullet) {
                problems.push(format!(
                    "{section}: the bullet {bullet:?} names no issue (#n)"
                ));
            }
            if !seen.insert(bullet.clone()) {
                problems.push(format!("{section}: the bullet {bullet:?} appears twice"));
            }
        }
        bullet.clear();
    };
    for line in text.lines().map(str::trim_end) {
        if line.is_empty() || line.starts_with("- ") || line.starts_with('#') {
            end_bullet(&section, &mut bullet, &mut seen, &mut problems);
        }
        if line.starts_with("## ") {
            (section, headings, seen) = (line.to_string(), BTreeSet::new(), BTreeSet::new());
        } else if line.starts_with("### ") {
            if !headings.insert(line.to_string()) {
                problems.push(format!("{section}: the heading `{line}` appears twice"));
            }
        } else if line.starts_with("- ") || (line.starts_with(' ') && !bullet.is_empty()) {
            bullet.push_str(line.trim());
            bullet.push(' ');
        }
    }
    end_bullet(&section, &mut bullet, &mut seen, &mut problems);
    problems
}

#[test]
fn the_changelog_has_one_heading_of_each_kind_per_section_and_an_issue_on_every_unreleased_bullet()
{
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(root.join("CHANGELOG.md")).unwrap();
    let problems = changelog_problems(&text);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_repeated_heading_or_an_unreleased_bullet_without_an_issue_is_a_problem() {
    let ok = "## [Unreleased]\n\n### Added\n\n- one\n  more (#1)\n\n### Fixed\n\n- two (#2)\n\n\
              ## [1.0.0]\n\n### Fixed\n\n- old, no issue\n";
    assert_eq!(changelog_problems(ok), Vec::<String>::new());
    let twice = format!("{ok}\n### Fixed\n\n- again\n");
    assert_eq!(
        changelog_problems(&twice),
        ["## [1.0.0]: the heading `### Fixed` appears twice"]
    );
    let bare = "## [Unreleased]\n\n### Fixed\n\n- a (#1)\n- b\n  still none\n### Fixed\n";
    let found = changelog_problems(bare);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("b still none ") && found[0].contains("[Unreleased]"));
    assert!(found[1].contains("### Fixed") && found[1].contains("[Unreleased]"));
    let copied = "## [Unreleased]\n\n### Added\n\n- a\n  (#1)\n\n### Fixed\n\n- a\n  (#1)\n\n## [1.0.0]\n\n- a (#1)\n- a (#1)\n";
    let found = changelog_problems(copied);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("a (#1) ") && found[0].contains("appears twice"));
    let same = "## [Unreleased]\n\n### Added\n\n- a\n  (#1)\n\n- a\n  (#1)\n";
    let found = changelog_problems(same);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("a (#1) ") && found[0].contains("appears twice"));
}

#[test]
fn schema_version_matches_the_migrations() {
    let source = fs::read_to_string("src/postgres.rs").unwrap();
    let list = source
        .split("const MIGRATIONS: &[&str] = &[")
        .nth(1)
        .and_then(|rest| rest.split("\n];").next())
        .unwrap();
    let count = list.lines().filter(|l| l.starts_with("    \"")).count();
    assert_eq!(
        count as u32,
        crate::common::SCHEMA_VERSION,
        "SCHEMA_VERSION in tests/it/common/mod.rs must equal the entries of MIGRATIONS"
    );
}

#[test]
fn source_comments_use_ponytail_instead_of_shortcut() {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_rust::LANGUAGE.into())
        .unwrap();
    let mut problems = Vec::new();
    for (path, text) in limit_sources() {
        let tree = parser.parse(&text, None).unwrap();
        let mut pending = vec![tree.root_node()];
        while let Some(node) = pending.pop() {
            if matches!(node.kind(), "line_comment" | "block_comment") {
                for (offset, line) in text[node.byte_range()].lines().enumerate() {
                    if line.contains("shortcut:") {
                        let line = node.start_position().row + offset + 1;
                        problems.push(format!(
                            "{path}:{line}: use `ponytail:` instead of `shortcut:` (CODING_STANDARDS.md)"
                        ));
                    }
                }
            } else {
                pending.extend(node.children(&mut node.walk()));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
