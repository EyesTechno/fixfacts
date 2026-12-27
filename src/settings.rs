//! The option of `ansible.cfg` that keeps the old names or turns them off.

use crate::inventory::lines;

pub const FILE_NAME: &str = "ansible.cfg";
const SECTION: &str = "[defaults]";
const OPTION: &str = "inject_facts_as_vars";
/// What Ansible reads as true. It ignores capital letters.
const TRUE_VALUES: [&str; 6] = ["true", "yes", "on", "1", "y", "t"];

const KEEPS: &str = "keeps the old names, also after the change of Ansible 2.24, and hides its warning. \
                     When nothing is left to change, set it to False";
const TURNS_OFF: &str = "already turns the old names off, so what is left to change here does not work now";

/// The position of the option and what it means for the old names.
pub fn meaning_of_option(text: &str) -> Option<(usize, String)> {
    let mut is_in_section = false;
    for line in lines(text) {
        let content = text[line.clone()].trim();
        if content.starts_with('[') {
            is_in_section = content.starts_with(SECTION);
        }
        let Some((name, value)) = content.split_once(['=', ':']) else { continue };
        if is_in_section && name.trim().eq_ignore_ascii_case(OPTION) {
            let value = value.split(';').next().unwrap_or(value).trim();
            let is_true = TRUE_VALUES.contains(&value.to_lowercase().as_str());
            let meaning = if is_true { KEEPS } else { TURNS_OFF };
            return Some((line.start, format!("{OPTION} = {value} {meaning}")));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meaning(text: &str) -> String {
        meaning_of_option(text).map(|(_, meaning)| meaning).unwrap_or_default()
    }

    #[test]
    fn the_option_keeps_the_old_names_or_turns_them_off() {
        assert!(meaning("[defaults]\ninject_facts_as_vars = yes ; for now\n").contains(" = yes keeps "));
        assert!(meaning("[ssh_connection]\n[defaults]\nInject_facts_as_vars: False\n").contains(" already turns "));
    }

    #[test]
    fn another_section_or_a_comment_say_nothing() {
        assert_eq!(meaning("[defaults]\n# inject_facts_as_vars = True\n[galaxy]\ninject_facts_as_vars = True\n"), "");
    }
}
