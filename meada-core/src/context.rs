//! `context`'s result for one symbol and its answer: the head, the processes line, the span text
//! and the sections after it, cut under the token budget in a fixed order.

use std::collections::{BTreeSet, HashSet};

use crate::export::EntryKind;
use crate::render;
use crate::shape::{self, Shape};

/// A process a symbol belongs to: its entry point's repository, kind, label and identity.
pub struct Process<'a> {
    pub repository: &'a str,
    pub kind: EntryKind,
    pub label: &'a str,
    pub identity: &'a str,
}

/// What `context` found for one symbol, each part already placed: the first line
/// (`<repository> <path>:<start>-<end> <name>`), `community: <name>`, the processes it belongs
/// to, the span text's lines, and the lines after them (callers, callees, consumers, contracts).
pub struct Symbol<'a> {
    pub header: String,
    pub community: String,
    pub processes: Vec<Process<'a>>,
    pub span: Vec<String>,
    pub tail: Vec<String>,
}

impl Symbol<'_> {
    /// The answer cut at `budget` tokens, from the last to give up: the header, the community,
    /// the processes line (its summary, then as many entries as fit), the tail, and the span
    /// text, which keeps its leading lines and ends with the cut note of `render::cut`, or is
    /// left out when not even that note fits.
    pub fn answer(&self, budget: Option<usize>) -> String {
        self.answer_with(&[], &[], budget)
    }

    /// `answer` with the lines that count what the sections hold, between the span text and the
    /// tail, and with sections of its own after the tail. Under a budget too small for all of it,
    /// what goes first is `sections` from the end, then the span text, the tail from the end,
    /// `counts`, the processes and the head. Once a line of `sections` is left out, the answer
    /// ends with the cut note, whose room is set aside before the span text is cut.
    pub fn answer_with(
        &self,
        counts: &[String],
        sections: &[String],
        budget: Option<usize>,
    ) -> String {
        let bytes = |lines: &[String]| lines.iter().map(|l| render::line_bytes(l)).sum::<usize>();
        let tokens = budget.unwrap_or(render::DEFAULT_BUDGET);
        let cap = render::bytes(tokens);
        let head = [self.header.clone(), self.community.clone()];
        let full = processes_line(&self.processes, usize::MAX);
        let after = [counts, &self.tail].concat();
        let kept: Vec<String> = (head.iter().cloned())
            .chain([full])
            .chain(self.span.iter().cloned())
            .chain(after.iter().cloned())
            .collect();
        if bytes(&kept) + bytes(sections) <= cap {
            return render::budgeted(&[kept, sections.to_vec()].concat(), budget);
        }
        let end = match sections {
            [] => 0,
            _ => {
                let total = kept.len() + sections.len();
                let end = render::note(total, total, tokens).len();
                if bytes(&kept) + end <= cap {
                    return render::budgeted(&[kept, sections.to_vec()].concat(), budget);
                }
                end
            }
        };
        let total = head.len() + 1 + self.span.len() + 1 + after.len();
        let widest = render::note(total, total, tokens);
        let room = cap.saturating_sub(bytes(&head) + 1 + widest.len());
        let processes = processes_line(&self.processes, room);
        let left = cap.saturating_sub(bytes(&head) + render::line_bytes(&processes));
        let span_room = left.saturating_sub(bytes(&after) + end);
        let (_, span) = render::cut(&self.span, span_room, tokens);
        let span = if span.len() > span_room {
            String::new()
        } else {
            span
        };
        let mut lines = Vec::from(head);
        lines.push(processes);
        lines.extend(span.lines().map(str::to_string));
        lines.extend(after);
        if sections.is_empty() {
            return render::budgeted(&lines, budget);
        }
        let total = lines.len() + sections.len();
        let room = cap.saturating_sub(end);
        let mut used = 0;
        let shown = (lines.iter())
            .take_while(|l| {
                used += render::line_bytes(l);
                used <= room
            })
            .count();
        lines.truncate(shown);
        lines.push(render::note(shown, total, tokens).trim_end().to_string());
        lines.iter().flat_map(|l| [l.as_str(), "\n"]).collect()
    }
}

/// `processes: none`, or `processes: <n> (<k> <kind>, ...; <r> repositories)` for the processes
/// `found`, a summary present whenever there is one, then `: ` and the entries that fit in
/// `room` bytes, in order, and `, +<m> more` for the rest. When not even the first entry fits
/// the summary stands alone. An entry is `<label> (<repository>)`, or its `process::` identity
/// when another process of the same repository has the same label.
pub fn processes_line(found: &[Process], room: usize) -> String {
    if found.is_empty() {
        return "processes: none".into();
    }
    let kinds: Vec<String> = (EntryKind::ALL.iter())
        .filter_map(|k| {
            let n = found.iter().filter(|p| p.kind == *k).count();
            (n > 0).then(|| format!("{n} {}", k.name()))
        })
        .collect();
    let repositories = (found.iter().map(|p| p.repository).collect::<HashSet<_>>()).len();
    let summary = format!(
        "processes: {} ({}; {repositories} {})",
        found.len(),
        kinds.join(", "),
        if repositories == 1 {
            "repository"
        } else {
            "repositories"
        }
    );
    let entries: Vec<String> = (found.iter())
        .map(|p| {
            let same = found.iter().filter(|o| o.repository == p.repository);
            match same.filter(|o| o.label == p.label).count() {
                1 => format!("{} ({})", p.label, p.repository),
                _ => format!("process::{}", p.identity),
            }
        })
        .collect();
    let mut kept = Vec::new();
    let mut used = summary.len() + ": ".len();
    for (i, entry) in entries.iter().enumerate() {
        let len = used + if kept.is_empty() { 0 } else { ", ".len() } + entry.len();
        let rest = entries.len() - i - 1;
        let more = if rest > 0 {
            format!(", +{rest} more").len()
        } else {
            0
        };
        if len + more > room {
            break;
        }
        kept.push(entry.clone());
        used = len;
    }
    if kept.is_empty() {
        return summary;
    }
    let rest = entries.len() - kept.len();
    if rest > 0 {
        kept.push(format!("+{rest} more"));
    }
    format!("{summary}: {}", kept.join(", "))
}

/// What a route's response (or a channel's payload: `what`) carries, after its `provides` line:
/// the fields and the parts left open, each line naming where the shape comes from.
pub fn shape_lines(identity: &str, shape: &Shape, what: &str) -> Vec<String> {
    let at = shape.source.at();
    let list = |paths: &BTreeSet<String>| {
        let paths: Vec<&str> = paths.iter().map(|p| shape::shown(p)).collect();
        paths.join(", ")
    };
    let fields = list(&shape.fields);
    let mut lines = vec![
        format!("{identity} {at} {what} fields: {fields}")
            .trim_end()
            .to_string(),
    ];
    if !shape.open.is_empty() {
        lines.push(format!(
            "{identity} {at} {what} open: {}",
            list(&shape.open)
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// A head of 3 lines, 6 lines of code and 4 of sections, each of 20 bytes with its newline
    /// but for the processes line.
    fn symbol() -> Symbol<'static> {
        let numbered = |what: &str, n: usize| -> Vec<String> {
            (1..=n).map(|i| format!("{what:<17}{i:2}")).collect()
        };
        Symbol {
            header: format!("{:<19}", "r a.rs:1-6 save"),
            community: format!("{:<19}", "community: none"),
            processes: Vec::new(),
            span: numbered("código", 6),
            tail: numbered("caller", 4),
        }
    }

    fn sized(symbol: &Symbol, counts: &[String], sections: &[String]) -> usize {
        symbol.answer_with(counts, sections, Some(100_000)).len()
    }

    #[test]
    fn counts_go_after_the_code_and_sections_at_the_end() {
        let answer = symbol().answer_with(
            &lines(&["callers by level: 4 exact"]),
            &lines(&["possible callers:", "r b.rs:1 x"]),
            None,
        );
        let all: Vec<&str> = answer.lines().collect();
        assert_eq!(all.len(), 3 + 6 + 1 + 4 + 2);
        assert_eq!(all[8], symbol().span[5]);
        assert_eq!(all[9], "callers by level: 4 exact");
        assert_eq!(all[15], "r b.rs:1 x");
    }

    #[test]
    fn what_is_given_up_goes_in_order_and_the_budget_holds() {
        let (symbol, counts) = (symbol(), lines(&["callers by level: 4 exact"]));
        let sections: Vec<String> = (0..8).map(|i| format!("new row {i}")).collect();
        let whole = sized(&symbol, &counts, &sections);
        let has = |answer: &str, line: &str| answer.lines().any(|l| l == line);
        for budget in 25..=whole.div_ceil(4) {
            let answer = symbol.answer_with(&counts, &sections, Some(budget));
            let at = format!("budget {budget}:\n{answer}");
            assert!(answer.len() <= budget * 4, "{at}");
            let news = sections.iter().filter(|l| has(&answer, l)).count();
            let code = symbol.span.iter().filter(|l| has(&answer, l)).count();
            let rows = symbol.tail.iter().filter(|l| has(&answer, l)).count();
            assert!(news == 0 || code == 6, "code goes before a new row, {at}");
            assert!(code == 0 || rows == 4, "a row goes before code, {at}");
            assert!(
                rows == 0 || has(&answer, &counts[0]),
                "the count goes before a row, {at}"
            );
            assert_eq!(news < 8, answer.contains("… cut after"), "{at}");
        }
    }

    #[test]
    fn an_answer_that_fits_by_the_byte_has_no_note() {
        let (symbol, counts) = (symbol(), lines(&["callers by level: 4 exact"]));
        let mut sections = lines(&["possible callers:", "row"]);
        while !sized(&symbol, &counts, &sections).is_multiple_of(4) {
            sections[1].push('.');
        }
        let budget = sized(&symbol, &counts, &sections) / 4;
        assert!(!(symbol.answer_with(&counts, &sections, Some(budget))).contains("cut after"));
        let less = symbol.answer_with(&counts, &sections, Some(budget - 1));
        assert!(less.contains("cut after") && less.len() < budget * 4);
    }

    #[test]
    fn a_first_line_longer_than_the_budget_leaves_the_note_alone() {
        let mut symbol = symbol();
        symbol.header = "x".repeat(900);
        let answer = symbol.answer_with(&[], &lines(&["new"]), Some(30));
        assert!(answer.starts_with("… cut after 0 of "), "{answer}");
    }

    /// `answer` as `meada-core` 2.0.0 published it.
    fn published(symbol: &Symbol, budget: Option<usize>) -> String {
        let bytes = |lines: &[String]| lines.iter().map(|l| render::line_bytes(l)).sum::<usize>();
        let tokens = budget.unwrap_or(render::DEFAULT_BUDGET);
        let cap = render::bytes(tokens);
        let head = [symbol.header.clone(), symbol.community.clone()];
        let full = processes_line(&symbol.processes, usize::MAX);
        let whole: Vec<String> = (head.iter().cloned())
            .chain([full])
            .chain(symbol.span.iter().cloned())
            .chain(symbol.tail.iter().cloned())
            .collect();
        if bytes(&whole) <= cap {
            return render::budgeted(&whole, budget);
        }
        let total = head.len() + 1 + symbol.span.len() + 1 + symbol.tail.len();
        let widest = render::note(total, total, tokens);
        let room = cap.saturating_sub(bytes(&head) + 1 + widest.len());
        let processes = processes_line(&symbol.processes, room);
        let left = cap.saturating_sub(bytes(&head) + render::line_bytes(&processes));
        let span_room = left.saturating_sub(bytes(&symbol.tail));
        let (_, span) = render::cut(&symbol.span, span_room, tokens);
        let span = if span.len() > span_room {
            String::new()
        } else {
            span
        };
        let mut lines = Vec::from(head);
        lines.push(processes);
        lines.extend(span.lines().map(str::to_string));
        lines.extend(symbol.tail.iter().cloned());
        render::budgeted(&lines, budget)
    }

    #[test]
    fn with_nothing_added_the_answer_is_the_published_one_at_every_budget() {
        let mut symbol = symbol();
        for span in [symbol.span.clone(), Vec::new()] {
            symbol.span = span;
            for budget in 1..=100 {
                assert_eq!(
                    symbol.answer(Some(budget)),
                    published(&symbol, Some(budget)),
                    "budget {budget}"
                );
            }
        }
    }
}
