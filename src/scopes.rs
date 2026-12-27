//! Which variables of a template can only have names of facts, as `iface` in `{% for iface in ansible_interfaces %}`.

use crate::facts::{fact_of, PREFIX};
use crate::jinja::{Kind, Token};

/// The variables that a block such as `for` gives a value to, until its end.
#[derive(Default)]
struct Scope {
    block: String,
    variables: Vec<Variable>,
}

struct Variable {
    name: String,
    names_facts: bool,
}

/// The blocks that are open in this place of the template. The first one is the template itself.
pub struct Scopes(Vec<Scope>);

/// Filters that take values out of a list or change their order, and leave the rest as they are.
pub const KEEPING_FILTERS: [&str; 10] =
    ["list", "sort", "unique", "reverse", "select", "reject", "selectattr", "rejectattr", "difference", "intersect"];
/// What a list of interfaces can start with.
const FACT_OWNERS: [&str; 4] = ["ansible_interfaces", "ansible_facts", "hostvars", "vars"];
/// These add other values to a list, or choose another one.
const JOINING_WORDS: [&str; 3] = ["+", "~", "or"];
/// Ansible writes the fact of `br-lan` as `ansible_br_lan`, so templates have `iface | replace('-', '_')`.
const DASH_REPLACEMENT: [&str; 7] = ["|", "replace", "(", "-", ",", "_", ")"];

impl Default for Scopes {
    fn default() -> Self {
        Self(vec![Scope::default()])
    }
}

impl Scopes {
    /// Goes past an expression, which can start a block, end it or give a value to a variable.
    pub fn enter(&mut self, expression: &[Token]) {
        let Some(start) = expression.iter().position(|token| token.kind == Kind::Name) else { return };
        let (block, rest) = (expression[start].value.as_str(), &expression[start + 1..]);
        match block {
            "if" => self.open(block, Vec::new()),
            "for" => self.open(block, assigned_variables(rest, "in")),
            "macro" | "call" | "with" => self.open(block, unknown_variables(rest)),
            "from" | "import" => self.add(unknown_variables(rest)),
            "set" => self.add(assigned_variables(rest, "=")),
            _ => self.close(block),
        }
    }

    pub fn names_facts(&self, variable: &str) -> bool {
        let values_in = |scope: &Scope| -> Vec<bool> {
            let same_name = scope.variables.iter().filter(|known| known.name == variable);
            same_name.map(|known| known.names_facts).collect()
        };
        let nearest = self.0.iter().rev().map(values_in).find(|values| !values.is_empty());
        nearest.is_some_and(|values| values.into_iter().all(|names_facts| names_facts))
    }

    fn open(&mut self, block: &str, variables: Vec<Variable>) {
        self.0.push(Scope { block: block.to_string(), variables });
    }

    fn close(&mut self, word: &str) {
        let Some(block) = word.strip_prefix("end") else { return };
        if let Some(opening) = self.0.iter().rposition(|scope| scope.block == block) {
            self.0.truncate(opening);
        }
    }

    /// A `set` inside an `if` is also for what comes after the `if`, where the variable may have another value.
    fn add(&mut self, mut variables: Vec<Variable>) {
        let innermost = self.0.len() - 1;
        let owner = self.0.iter().rposition(|scope| scope.block != "if").unwrap_or(0);
        if owner != innermost {
            variables.iter_mut().for_each(|variable| variable.names_facts = false);
        }
        self.0[owner].variables.extend(variables);
    }
}

/// The variables before `separator`, which is the `in` of a `for` or the `=` of a `set`.
fn assigned_variables(tokens: &[Token], separator: &str) -> Vec<Variable> {
    let end = tokens.iter().position(|token| token.kind != Kind::Text && token.value == separator);
    let (names, value) = tokens.split_at(end.unwrap_or(tokens.len()));
    let mut variables = unknown_variables(names);
    if let [variable] = variables.as_mut_slice() {
        let value = value.get(1..).unwrap_or_default();
        variable.names_facts = are_written_facts(value) || are_interfaces(value);
    }
    variables
}

fn unknown_variables(tokens: &[Token]) -> Vec<Variable> {
    let names = tokens.iter().filter(|token| token.kind == Kind::Name);
    names.map(|token| Variable { name: token.value.clone(), names_facts: false }).collect()
}

/// `'eth0'` or `['eth0', 'fqdn']`.
fn are_written_facts(value: &[Token]) -> bool {
    let is_part = |token: &Token| match token.kind {
        Kind::Text => fact_of(&format!("{PREFIX}{}", token.value)).is_some(),
        _ => ["[", "]", ",", "-"].contains(&token.value.as_str()),
    };
    value.iter().any(|token| token.kind == Kind::Text) && value.iter().all(is_part)
}

/// `ansible_interfaces | sort`, `ansible_facts['interfaces']` or the same of another host.
fn are_interfaces(value: &[Token]) -> bool {
    let is_choice = value.iter().any(|token| token.is_name("else"));
    // The condition of `for iface in ansible_interfaces if iface != 'lo'` only takes values out.
    let condition = value.iter().position(|token| token.is_name("if")).unwrap_or(value.len());
    let value = &value[..condition];
    let Some(list) = (0..value.len()).find(|&index| is_list_of_interfaces(value, index)) else { return false };
    let joins = |token: &Token| token.kind != Kind::Text && JOINING_WORDS.contains(&token.value.as_str());
    let mut filters = value.windows(2).filter(|pair| pair[0].is_symbol("|")).map(|pair| pair[1].value.as_str());
    let is_after_list = |token: &&Token| !token.is_symbol("]") && !token.is_symbol("-");
    let is_only_filtered = value[list + 1..].iter().find(is_after_list).map_or(true, |token| token.is_symbol("|"));
    FACT_OWNERS.contains(&value[0].value.as_str())
        && is_only_filtered
        && !is_choice
        && !value.iter().any(joins)
        && filters.all(|filter| KEEPING_FILTERS.contains(&filter))
}

fn is_list_of_interfaces(value: &[Token], index: usize) -> bool {
    match value[index].value.as_str() {
        "ansible_interfaces" => true,
        "interfaces" => value[index.saturating_sub(3)..index].iter().any(|token| token.value == "ansible_facts"),
        _ => false,
    }
}

/// The number of words of a `| replace('-', '_')` at the start of these.
pub fn dash_replacement(tokens: &[Token]) -> usize {
    let is_replacement = tokens.len() >= DASH_REPLACEMENT.len()
        && tokens.iter().zip(DASH_REPLACEMENT).all(|(token, expected)| token.value == expected);
    if is_replacement {
        DASH_REPLACEMENT.len()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jinja::expressions;
    use crate::source::Source;

    /// Whether `x` can only have names of facts at the end of a template.
    fn names_facts(template: &str) -> bool {
        let source = Source::literal(template, 0..template.len());
        let mut scopes = Scopes::default();
        expressions(&source).iter().for_each(|expression| scopes.enter(expression));
        scopes.names_facts("x")
    }

    #[test]
    fn the_interfaces_of_a_host_are_facts() {
        for list in [
            "ansible_interfaces",
            "ansible_facts['interfaces'] | sort",
            "ansible_facts.interfaces | difference(['lo'])",
            "hostvars[host]['ansible_facts']['interfaces']",
            "hostvars[host].ansible_interfaces | reject('match', 'veth') | list -",
            "ansible_interfaces if x != 'lo' or a",
        ] {
            assert!(names_facts(&format!("{{% for x in {list} %}}")), "{list}");
        }
    }

    #[test]
    fn a_list_with_other_values_is_not_known() {
        for list in [
            "names",
            "['eth0', 'user']",
            "ansible_interfaces + names",
            "ansible_interfaces | map('upper')",
            "ansible_interfaces | default(names)",
            "ansible_interfaces if a else names",
            "docker.interfaces",
        ] {
            assert!(!names_facts(&format!("{{% for x in {list} %}}")), "{list}");
        }
    }

    #[test]
    fn a_name_written_in_the_template_is_known() {
        assert!(names_facts("{% set x = 'eth0' %}"));
        assert!(names_facts("{%- for x in ['eth0', 'eth1'] -%}"));
        assert!(!names_facts("{% set x = 'user' %}"));
    }

    #[test]
    fn the_nearest_value_counts() {
        assert!(!names_facts("{% set x = 'eth0' %}{% for x in names %}"));
        assert!(names_facts("{% set x = 'eth0' %}{% for x in names %}{% endfor %}"));
        assert!(!names_facts("{% set x = 'eth0' %}{% macro show(x) %}"));
    }

    #[test]
    fn a_value_that_is_not_always_given_is_not_known() {
        assert!(!names_facts("{% if a %}{% set x = 'eth0' %}{% endif %}"));
        assert!(!names_facts("{% set x = 'eth0' %}{% if a %}{% set x = b %}{% endif %}"));
        assert!(!names_facts("{% for x in ansible_interfaces %}{% endfor %}"));
    }
}
