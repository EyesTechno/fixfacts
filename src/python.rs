//! Finds the Python code, such as plugins, that reads facts by their old name. It is only reported, because this
//! program does not understand Python.

use crate::facts::{fact_of, is_name_letter};
use crate::rewrite::Doubt;

const REASON: &str = "this Python code may read it from the variables, where only ansible_facts has it";
/// `task_vars['ansible_fqdn']` and `task_vars.get('ansible_fqdn')`.
const WAYS_OF_READING: [&str; 2] = ["[", ".get("];
/// Names such as `task_vars`, `hostvars` or `variables` have one of these.
const NAMES_OF_VARIABLES: [&str; 2] = ["vars", "variables"];

pub fn doubts(text: &str) -> Vec<Doubt> {
    let mut doubts = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        if !line.trim_start().starts_with('#') {
            doubts.extend(names_read_in(line).map(|(position, name)| Doubt {
                position: start + position,
                name: name.to_string(),
                reason: REASON.to_string(),
            }));
        }
        start += line.len();
    }
    doubts
}

/// The facts that a line reads from the variables, and where.
fn names_read_in(line: &str) -> impl Iterator<Item = (usize, &str)> {
    let texts = line.match_indices(['\'', '"']).map(|(quote, _)| quote + 1);
    texts.filter_map(move |start| {
        let length = line[start..].find(|letter| !is_name_letter(letter))?;
        let name = &line[start..start + length];
        let owner = WAYS_OF_READING.iter().find_map(|way| line[..start - 1].strip_suffix(way))?;
        let rest = line[start + length..].strip_prefix(['\'', '"'])?;
        let is_assigned = rest.trim_start_matches([']', ' ']).starts_with("= ");
        let is_read = has_variables(owner) && !is_assigned && fact_of(name).is_some();
        is_read.then_some((start, name))
    })
}

/// Whether this ends with `task_vars` or `hostvars[host]`, and not with the `ansible_facts` of something.
fn has_variables(owner: &str) -> bool {
    let is_part = |letter: char| is_name_letter(letter) || "[]'\".()".contains(letter);
    let start = owner.rfind(|letter| !is_part(letter)).map_or(0, |space| space + 1);
    let owner = &owner[start..];
    !owner.contains("ansible_facts") && NAMES_OF_VARIABLES.iter().any(|name| owner.contains(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(code: &str) -> Vec<String> {
        doubts(code).into_iter().map(|doubt| doubt.name).collect()
    }

    #[test]
    fn facts_read_from_the_variables_are_reported() {
        assert_eq!(names("family = task_vars['ansible_os_family']\n"), ["ansible_os_family"]);
        assert_eq!(names("x = a or self.vars.get(\"ansible_fqdn\", '')\n"), ["ansible_fqdn"]);
        assert_eq!(names("x = hostvars[host]['ansible_fqdn']\n"), ["ansible_fqdn"]);
        assert_eq!(doubts("a\nvariables['ansible_fqdn']\n")[0].position, 13);
    }

    #[test]
    fn other_uses_of_the_name_are_not() {
        for code in [
            "x = result['ansible_facts']['ansible_fqdn']\n",
            "x = task_vars['ansible_facts']['fqdn']\n",
            "facts['ansible_fqdn'] = name\n",
            "task_vars['ansible_fqdn'] = name\n",
            "x = task_vars['ansible_host']\n",
            "# task_vars['ansible_fqdn']\n",
            "exit_json(ansible_facts={'ansible_fqdn': name})\n",
            "x = task_vars['ě']\n",
            "x = task_vars['ansible_fqdné']\n",
        ] {
            assert!(names(code).is_empty(), "{code}");
        }
    }
}
