//! What the program did in all the files, in a few lines that a person can read.

use crate::options::Mode;
use crate::rewrite::Doubt;
use std::collections::BTreeMap;

/// How many names the summary shows, of those to look at. All the places are in the lines before it.
const SHOWN_NAMES: usize = 5;

#[derive(Default)]
pub struct Totals {
    pub changes: usize,
    pub files: usize,
    pub failures: usize,
    /// How many times there is a doubt about each name.
    doubts: BTreeMap<String, usize>,
}

impl Totals {
    pub fn add_doubt(&mut self, doubt: &Doubt) {
        *self.doubts.entry(doubt.name.clone()).or_default() += 1;
    }

    pub fn summary(&self, mode: Mode) -> String {
        let action = if mode == Mode::Write { "changed" } else { "to change" };
        let mut lines = vec![match self.changes {
            0 => format!("Nothing {action}"),
            _ => format!("{} {action} in {}", counted(self.changes, "fact"), counted(self.files, "file")),
        }];
        if !self.doubts.is_empty() {
            lines.push(self.doubts_by_name());
        }
        if self.failures > 0 {
            lines.push(format!("{} not understood", counted(self.failures, "file")));
        }
        if mode == Mode::Show && self.changes > 0 {
            lines.push("Nothing is written yet: use --write for that".to_string());
        }
        lines.join("\n")
    }

    /// The most frequent names go first, because one answer can be good for all the places of a name.
    fn doubts_by_name(&self) -> String {
        let mut names: Vec<_> = self.doubts.iter().collect();
        names.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
        let mut shown: Vec<_> =
            names.iter().take(SHOWN_NAMES).map(|(name, count)| format!("{name} ({count})")).collect();
        if names.len() > SHOWN_NAMES {
            shown.push(counted(names.len() - SHOWN_NAMES, "other name"));
        }
        let places = counted(self.doubts.values().sum(), "place");
        format!("{places} to look at, left as before: {}", shown.join(", "))
    }
}

fn counted(count: usize, noun: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{ending}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeros_are_not_said() {
        assert_eq!(Totals::default().summary(Mode::Check), "Nothing to change");
        let one = Totals { changes: 1, files: 1, ..Totals::default() };
        assert_eq!(one.summary(Mode::Write), "1 fact changed in 1 file");
    }

    #[test]
    fn the_most_frequent_names_to_look_at_go_first() {
        let mut totals = Totals { failures: 2, ..Totals::default() };
        for name in ["a", "b", "c", "d", "e", "f", "g", "g"] {
            totals.add_doubt(&Doubt { position: 0, name: name.to_string(), reason: String::new() });
        }
        let expected = "Nothing to change\n\
                        8 places to look at, left as before: g (2), a (1), b (1), c (1), d (1), 2 other names\n\
                        2 files not understood";
        assert_eq!(totals.summary(Mode::Show), expected);
    }
}
