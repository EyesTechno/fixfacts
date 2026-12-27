//! The names that a file gives a value to. They are variables of the project, and `ansible_facts` does not have
//! that value. Also the facts without prefix that its tasks gather.

use crate::convert::{parts, Language, Part};
use crate::facts::{is_name_letter, is_short_fact, short_facts_of, GETENT, PREFIX};
use crate::inventory;
use crate::jinja;
use crate::yaml::{self, Scalar};

/// The keys under these are variables: `vars: {name: value}`. The ones under `roles` go to the role, which can
/// describe them under `options` in `meta/argument_specs.yml`.
const OWNERS_OF_VARIABLES: [&str; 6] = ["vars", "set_fact", "add_host", "roles", "dependencies", "options"];
/// Under these, in an inventory or in Molecule, there are hosts or groups, and then their variables.
const OWNERS_OF_HOSTS: [&str; 3] = ["hosts", "host_vars", "group_vars"];
/// The values of these keys are names for a variable.
const NAMING_KEYS: [&str; 3] = ["register", "loop_var", "index_var"];
/// The `name` under these is also one.
const OWNERS_OF_NAMES: [&str; 2] = ["include_vars", "vars_prompt"];
/// `set_fact: name=value`, in one line.
const MODULES_WITH_VARIABLES: [&str; 2] = ["set_fact", "add_host"];
/// The full names of the modules of Ansible: `ansible.builtin.set_fact`.
const COLLECTIONS: [&str; 2] = ["ansible.builtin.", "ansible.legacy."];

/// Each name and its position in the file.
pub fn assigned_names(text: &str, language: Language) -> Vec<(String, usize)> {
    let mut names = Vec::new();
    for Part { source, expressions, .. } in parts(text, language).unwrap_or_default() {
        for token in expressions.iter().flat_map(|expression| jinja::assigned_names(expression)) {
            names.push((token.value.clone(), source.file_range(token.range.clone()).start));
        }
    }
    match language {
        Language::Yaml | Language::Workflow => names.extend(names_in_yaml(text)),
        Language::Inventory => names.extend(inventory::assigned_names(text)),
        Language::Template | Language::Settings | Language::Python => {}
    }
    names.retain(|(name, _)| name.starts_with(PREFIX) || is_short_fact(name));
    names
}

/// The facts without prefix that the tasks of a YAML file gather.
pub fn gathered_facts(text: &str) -> Vec<String> {
    let facts_of = |scalar: Scalar| {
        let value = &text[scalar.range.clone()];
        if scalar.is_key {
            return short_facts_of(short_name(value)).map(str::to_string).collect();
        }
        let (key, parent) = (short_name(&scalar.key), short_name(&scalar.parent));
        let is_database = key == "database" && parent == GETENT;
        // `getent: database=passwd`, in one line.
        let argument = || value.split_whitespace().find_map(|argument| argument.strip_prefix("database="));
        let database = if key == GETENT { argument() } else { is_database.then_some(value) };
        Vec::from_iter(database.map(|name| format!("{GETENT}_{name}")))
    };
    yaml::scalars(text).unwrap_or_default().into_iter().flat_map(facts_of).collect()
}

fn names_in_yaml(text: &str) -> Vec<(String, usize)> {
    let Ok(scalars) = yaml::scalars(text) else { return keys_of_lines(text) };
    let names_of = |scalar: Scalar| {
        let names = names_set_by(&scalar, &text[scalar.range.clone()]);
        names.into_iter().map(move |name| (name, scalar.range.start))
    };
    scalars.into_iter().flat_map(names_of).collect()
}

/// In a file that is not understood, any key could be a variable.
fn keys_of_lines(text: &str) -> Vec<(String, usize)> {
    let mut keys = Vec::new();
    let mut position = 0;
    for line in text.split_inclusive('\n') {
        if let Some((key, _)) = line.split_once(':') {
            let name = key.trim_matches(|letter: char| !is_name_letter(letter));
            keys.push((name.to_string(), position));
        }
        position += line.len();
    }
    keys
}

fn names_set_by(scalar: &Scalar, value: &str) -> Vec<String> {
    let key = short_name(&scalar.key);
    let parent = short_name(&scalar.parent);
    if scalar.is_key {
        // The keys that are under no other key are the variables of a file such as `defaults/main.yml`.
        let is_variable = key.is_empty() || OWNERS_OF_VARIABLES.contains(&key) || OWNERS_OF_HOSTS.contains(&parent);
        return if is_variable { vec![value.to_string()] } else { Vec::new() };
    }
    if NAMING_KEYS.contains(&key) || (key == "name" && OWNERS_OF_NAMES.contains(&parent)) {
        return vec![value.to_string()];
    }
    if MODULES_WITH_VARIABLES.contains(&key) {
        let arguments = value.split_whitespace().filter_map(|argument| argument.split_once('='));
        return arguments.map(|(name, _)| name.to_string()).collect();
    }
    Vec::new()
}

pub fn short_name(module: &str) -> &str {
    COLLECTIONS.iter().find_map(|collection| module.strip_prefix(collection)).unwrap_or(module)
}
