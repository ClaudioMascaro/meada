//! `trace`'s result and its answer: the chain's lines, cut under the token budget and closed by
//! the chain footer, with the peers the workspace names and cannot find.

use std::collections::HashSet;

use crate::export::{Level, Link};
use crate::render;

/// One line of the chain.
pub struct Row {
    pub text: String,
    /// The position of the repository the line is in.
    pub repo: usize,
    /// The level of the call or link that reached it.
    pub level: Option<Level>,
    pub link: bool,
    /// What ends the line once it is complete: ` drift: missing <paths>` after a link whose
    /// consumer reads fields its provider lacks (spec #23).
    pub end: String,
}

impl Row {
    /// A line reached through a call at `level`, or a line with no level.
    pub fn call(text: String, repo: usize, level: Option<Level>) -> Self {
        Self {
            text,
            repo,
            level,
            link: false,
            end: String::new(),
        }
    }

    /// A line reached through `link`.
    pub fn link(text: String, repo: usize, link: &Link) -> Self {
        let missing = link.drift.iter().flat_map(|d| d.missing.keys());
        let missing: Vec<&str> = missing.map(String::as_str).collect();
        Self {
            text,
            repo,
            level: Some(link.level),
            link: true,
            end: match missing.is_empty() {
                true => String::new(),
                false => format!(" drift: missing {}", missing.join(", ")),
            },
        }
    }
}

/// A chain walked from its start: its rows in order, and one line per missing peer.
pub struct Chain {
    pub rows: Vec<Row>,
    pub missing: Vec<String>,
}

impl Chain {
    /// The rows that fit `budget` with room for the footer, the cut note if any, then the footer
    /// (`chain: <weakest level> · <hops> hops · <repos> repos · <tokens> tokens`) and the missing
    /// peers.
    pub fn answer(&self, budget: Option<usize>) -> String {
        self.answer_of(self.rows.len(), budget)
    }

    /// Whether every row fits `budget` beside the footer, and beside the cut note when the chain
    /// has `total` rows and these are not all of them.
    pub fn fits(&self, total: usize, budget: Option<usize>) -> bool {
        self.fits_beside(Some(total), budget.unwrap_or(render::DEFAULT_BUDGET))
    }

    /// `fits` for the leading part of a chain whose rows nobody counted.
    pub fn fits_cut(&self, budget: Option<usize>) -> bool {
        self.fits_beside(None, budget.unwrap_or(render::DEFAULT_BUDGET))
    }

    fn fits_beside(&self, total: Option<usize>, budget: usize) -> bool {
        let rows: usize = self.rows.iter().map(|r| render::line_bytes(&r.text)).sum();
        let note = match total == Some(self.rows.len()) {
            true => 0,
            false => self.widest_note(total, budget),
        };
        rows + note <= self.room(budget)
    }

    fn widest_note(&self, total: Option<usize>, budget: usize) -> usize {
        cut_note(total.unwrap_or(self.rows.len()), total, budget).len()
    }

    /// The bytes `budget` leaves for the rows and the cut note.
    fn room(&self, budget: usize) -> usize {
        let (_, hops, repos) = stats(&self.rows);
        let widest = self.footer(Some(Level::Ambiguous), hops, repos, budget);
        render::bytes(budget.saturating_sub(render::tokens(&widest)))
    }

    fn footer(&self, weakest: Option<Level>, hops: usize, repos: usize, tokens: usize) -> String {
        let weakest = weakest.map_or("none", Level::name);
        let mut text =
            format!("chain: {weakest} · {hops} hops · {repos} repos · {tokens} tokens\n");
        for line in &self.missing {
            text += line;
            text += "\n";
        }
        text
    }

    /// `answer` for the leading part of a chain of `total` rows: the cut note counts them all.
    pub fn answer_of(&self, total: usize, budget: Option<usize>) -> String {
        self.answered(Some(total), budget)
    }

    /// `answer` for the leading part of a chain whose rows nobody counted: the cut note says how many are
    /// shown, and no more.
    pub fn answer_cut(&self, budget: Option<usize>) -> String {
        self.answered(None, budget)
    }

    fn answered(&self, total: Option<usize>, budget: Option<usize>) -> String {
        let budget = budget.unwrap_or(render::DEFAULT_BUDGET);
        let mut shown = self.rows.len();
        if !self.fits_beside(total, budget) {
            let note = self.widest_note(total, budget);
            let room = self.room(budget).saturating_sub(note);
            let mut used = 0;
            shown = (self.rows.iter())
                .take_while(|r| {
                    used += render::line_bytes(&r.text);
                    used <= room
                })
                .count();
        }
        let mut body: String = (self.rows[..shown].iter())
            .flat_map(|r| [r.text.as_str(), "\n"])
            .collect();
        if total != Some(shown) {
            body += &cut_note(shown, total, budget);
        }
        let (weakest, hops, repos) = stats(&self.rows[..shown]);
        let mut tokens = 0;
        loop {
            let answer = body.clone() + &self.footer(weakest, hops, repos, tokens);
            match render::tokens(&answer) {
                t if t == tokens => return answer,
                t => tokens = t,
            }
        }
    }
}

/// The line that ends a cut chain: it kept `shown` lines, of `total` when somebody counted them.
fn cut_note(shown: usize, total: Option<usize>, budget: usize) -> String {
    match total {
        Some(total) => render::note(shown, total, budget),
        None => {
            format!("… cut after {shown} lines (budget {budget} tokens); raise budget for more\n")
        }
    }
}

/// The weakest level, the hops and the repositories of `rows`.
fn stats(rows: &[Row]) -> (Option<Level>, usize, usize) {
    let weakest = rows.iter().filter_map(|r| r.level).max();
    let hops = rows.iter().filter(|r| r.link).count();
    let repos = rows.iter().map(|r| r.repo).collect::<HashSet<_>>().len();
    (weakest, hops, repos)
}

/// ` [<level>]` after a process step reached by a call that is not exact. Unlike
/// `render::mark`, it names no reason: a step keeps the call's level, not the call.
pub fn level_mark(level: Option<Level>) -> String {
    match level {
        Some(Level::Exact) | None => String::new(),
        Some(level) => format!(" [{}]", level.name()),
    }
}

/// `→[<level>: <reason>]`.
pub fn arrow(link: &Link) -> String {
    format!("→[{}: {}]", link.level.name(), link.reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(rows: usize) -> Chain {
        let levels = [Level::Exact, Level::Inferred, Level::Ambiguous];
        Chain {
            rows: (0..rows)
                .map(|i| Row {
                    link: i % 3 == 0,
                    ..Row::call(
                        format!("  r ação.rs:{i} caller"),
                        i % 2,
                        Some(levels[i % 3]),
                    )
                })
                .collect(),
            missing: vec!["missing peer".into()],
        }
    }

    /// `answer` as `meada-core` 2.0.0 published it.
    fn published(chain: &Chain, budget: Option<usize>) -> String {
        let budget = budget.unwrap_or(render::DEFAULT_BUDGET);
        let footer = |weakest: Option<Level>, hops: usize, repos: usize, tokens: usize| {
            let weakest = weakest.map_or("none", Level::name);
            let mut text =
                format!("chain: {weakest} · {hops} hops · {repos} repos · {tokens} tokens\n");
            for line in &chain.missing {
                text += line;
                text += "\n";
            }
            text
        };
        let stats = |rows: &[Row]| {
            let weakest = rows.iter().filter_map(|r| r.level).max();
            let hops = rows.iter().filter(|r| r.link).count();
            let repos = rows.iter().map(|r| r.repo).collect::<HashSet<_>>().len();
            (weakest, hops, repos)
        };
        let (_, hops, repos) = stats(&chain.rows);
        let widest = footer(Some(Level::Ambiguous), hops, repos, budget);
        let lines: Vec<String> = chain.rows.iter().map(|r| r.text.clone()).collect();
        let room = budget.saturating_sub(render::tokens(&widest));
        let (shown, body) = render::cut(&lines, render::bytes(room), budget);
        let (weakest, hops, repos) = stats(&chain.rows[..shown]);
        let mut tokens = 0;
        loop {
            let answer = body.clone() + &footer(weakest, hops, repos, tokens);
            match render::tokens(&answer) {
                t if t == tokens => return answer,
                t => tokens = t,
            }
        }
    }

    #[test]
    fn a_whole_chain_answers_as_the_published_one_at_every_budget() {
        for rows in [0, 1, 7, 30] {
            let chain = chain(rows);
            for budget in 1..=300 {
                let (now, then) = (chain.answer(Some(budget)), published(&chain, Some(budget)));
                assert_eq!(now, then, "{rows} rows, budget {budget}");
                let whole = !now.contains("cut after");
                assert_eq!(chain.fits(rows, Some(budget)), whole, "{now}");
            }
        }
    }

    #[test]
    fn the_leading_part_of_a_chain_counts_all_of_it_and_holds_the_budget() {
        let chain = chain(9);
        for budget in 45..=300 {
            let answer = chain.answer_of(500, Some(budget));
            assert!(answer.len() <= budget * 4, "budget {budget}: {answer}");
            let shown = answer.lines().filter(|l| l.contains("caller")).count();
            assert!(answer.contains(&format!("cut after {shown} of 500 lines")));
            assert_eq!(chain.fits(500, Some(budget)), shown == 9, "{answer}");
        }
    }
}
