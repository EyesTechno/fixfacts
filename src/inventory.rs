//! Inventories in the INI format of Ansible: lines such as `web1 name=value`, and `name=value` under `[web:vars]`.

use crate::facts::{is_name_letter, PREFIX};
use std::ops::Range;

/// The sections that only an inventory has.
const SECTIONS: [&str; 2] = [":vars]", ":children]"];

/// Whether a file, whose name says nothing, is an inventory.
pub fn is_inventory(text: &str) -> bool {
    let is_section = |line: &str| line.starts_with('[') && SECTIONS.iter().any(|section| line.contains(section));
    // `web1 ansible_host=192.0.2.1`
    let is_host =
        |line: &str| line.split_whitespace().nth(1).is_some_and(|word| word.starts_with(PREFIX) && word.contains('='));
    !text.starts_with("#!") && lines(text).any(|line| is_section(&text[line.clone()]) || is_host(&text[line]))
}

/// The lines that are not comments.
pub fn lines(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = 0;
    let ranges = text.split_inclusive('\n').map(move |line| {
        let range = start..start + line.len();
        start = range.end;
        range
    });
    ranges.filter(|line| !text[line.clone()].trim_start().starts_with(['#', ';']))
}

/// The names that get a value, and their positions.
pub fn assigned_names(text: &str) -> Vec<(String, usize)> {
    let mut names = Vec::new();
    for line in lines(text) {
        for (equals, _) in text[line.clone()].match_indices('=') {
            let before = text[line.start..line.start + equals].trim_end();
            let name = before.rsplit(|letter: char| !is_name_letter(letter)).next().unwrap_or(before);
            names.push((name.to_string(), line.start + before.len() - name.len()));
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inventory_has_groups_or_variables_of_ansible() {
        assert!(is_inventory("[web:children]\nfront\n"));
        assert!(is_inventory("# Servers\nweb1 ansible_host=192.0.2.1\n"));
        for text in ["[tox]\nenvlist = py3\n", "all:\n\techo a=b\n", "#!/bin/sh\nx ansible_host=1\n", "# a [b:vars]\n"]
        {
            assert!(!is_inventory(text), "{text}");
        }
    }

    #[test]
    fn names_get_a_value_in_a_host_and_in_a_section() {
        let names = assigned_names("web1 a=1 b='c d'\n# e=f\n[web:vars]\ng = 2\n");
        assert_eq!(names, [("a".to_string(), 5), ("b".to_string(), 9), ("g".to_string(), 34)]);
    }
}
