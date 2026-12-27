//! Changes the facts of one Jinja expression.
//!
//! The same name can be a variable, a key of `hostvars`, a key of the result of a module (which keeps the
//! prefix) or just a text. What is not surely a fact stays as it is, and is reported as a doubt.

use crate::facts::{
    can_start_fact, fact_of, is_common_name, is_interface, is_name_letter, is_short_fact, mentions_fact, PREFIX,
};
use crate::jinja::{Kind, Token};
use crate::project::{Meaning, Project};
use crate::scopes::{dash_replacement, Scopes, KEEPING_FILTERS};
use crate::source::{Edit, Source};
use std::ops::Range;

/// How to write the name of a fact, so that it does not close the quotes around the expression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Notation {
    /// `ansible_facts['os_family']`, with this quote.
    Quoted(char),
    /// `ansible_facts.os_family`, where YAML does not allow brackets.
    Dotted,
}

/// A name that a person has to look at.
#[derive(Debug, PartialEq)]
pub struct Doubt {
    pub position: usize,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct Changes {
    pub edits: Vec<Edit>,
    pub doubts: Vec<Doubt>,
}

const NOT_SURELY_A_HOST: &str = "it is not clear if this is the facts of a host or the result of a module";
const NAME_IN_A_TEXT: &str = "the name is in a text";
const NAME_NOT_KNOWN: &str = "the rest of the name is put together, and it may not be a fact, as ansible_user";
const MAYBE_A_LIST: &str = "it is not used as the dictionary that the fact is, and it may be a list from outside";

const HOSTVARS: &str = "hostvars";
const VARS: &str = "vars";
const RESULT_KEY: &str = "ansible_facts";
/// Where the filter `format` puts a value.
const PLACEHOLDER: &str = "%s";

/// Filters whose first argument is the name of an attribute.
const FILTERS_BY_ATTRIBUTE: [&str; 3] = ["selectattr", "rejectattr", "groupby"];
/// Only the facts of a network interface have these, so they tell that a name such as `ansible_br_lan` is one.
const INTERFACE_KEYS: [&str; 3] = ["ipv4", "ipv6", "macaddress"];
/// The word after these is the name of a block, as in `{% block services %}`.
const BLOCKS_WITH_NAME: [&str; 3] = ["block", "endblock", "endmacro"];

/// What is known of the variables in the place of an expression.
#[derive(Clone, Copy)]
pub struct Variables<'a> {
    pub project: &'a Project,
    pub scopes: &'a Scopes,
}

pub fn rewrite(source: &Source, tokens: &[Token], variables: Variables, notation: Notation) -> Changes {
    let mut rewriter = Rewriter { source, tokens, variables, notation, changes: Changes::default() };
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Name => rewriter.rewrite_name(index),
            Kind::Text => rewriter.rewrite_text(index),
            Kind::Symbol => {}
        }
    }
    rewriter.changes
}

/// What the owner of a key is, as `hostvars[host]` in `hostvars[host].ansible_fqdn`.
#[derive(Debug, PartialEq)]
enum Owner {
    Host,
    /// `vars`, which has all the variables.
    Variables,
    /// The `ansible_facts` in the result of a module.
    Result,
    Other,
}

struct Rewriter<'a> {
    source: &'a Source<'a>,
    tokens: &'a [Token],
    variables: Variables<'a>,
    notation: Notation,
    changes: Changes,
}

impl<'a> Rewriter<'a> {
    fn before(&self, index: usize, distance: usize) -> Option<&'a Token> {
        index.checked_sub(distance).and_then(|position| self.tokens.get(position))
    }

    fn is_symbol_before(&self, index: usize, distance: usize, value: &str) -> bool {
        self.before(index, distance).is_some_and(|token| token.is_symbol(value))
    }

    fn is_symbol_after(&self, index: usize, value: &str) -> bool {
        self.tokens.get(index + 1).is_some_and(|token| token.is_symbol(value))
    }

    fn rewrite_name(&mut self, index: usize) {
        let name = &self.tokens[index].value;
        let Some(fact) = self.fact_at(index) else { return };
        if self.is_not_a_variable(index) {
            return;
        }
        let is_attribute = self.is_symbol_before(index, 1, ".");
        let owner = if is_attribute { self.owner_before(index - 1) } else { Owner::Host };
        match owner {
            Owner::Result => {}
            // `item.packages` is an ordinary key.
            Owner::Other if is_short_fact(name) => {}
            _ if self.has_other_meaning(index, name, index) => {}
            Owner::Host => self.edit(self.tokens[index].range.clone(), self.reference(&fact)),
            Owner::Variables | Owner::Other => self.doubt(index, NOT_SURELY_A_HOST),
        }
    }

    /// Whether this is the name of a filter, a macro, a block or an argument.
    fn is_not_a_variable(&self, index: usize) -> bool {
        let is_block = self.before(index, 1).is_some_and(|token| BLOCKS_WITH_NAME.contains(&token.value.as_str()));
        is_block
            || self.is_symbol_before(index, 1, "|")
            || self.is_symbol_after(index, "=")
            || self.is_symbol_after(index, "(")
    }

    /// Whether the name is a variable or can be one, and then it is reported. `end` is the last word of the
    /// reference, which is not the name in `hostvars[host]['packages']`.
    fn has_other_meaning(&mut self, index: usize, name: &str, end: usize) -> bool {
        let is_list = is_common_name(name) && !self.is_used_as_dictionary(index, end);
        match self.variables.project.meaning_of(name) {
            Meaning::Fact if is_list => self.doubt(index, MAYBE_A_LIST),
            Meaning::Fact => return false,
            Meaning::Variable => {}
            // `name: "{{ packages }}"` with the list of a role is not the fact.
            Meaning::NotSure(_) if is_list => {}
            Meaning::NotSure(reason) => self.doubt(index, &reason),
        }
        true
    }

    /// `packages['nginx']`, `packages.nginx`, `'nginx' in packages`, `packages is defined` or
    /// `packages | dict2items`.
    fn is_used_as_dictionary(&self, start: usize, end: usize) -> bool {
        let is_loop = self.tokens.iter().find(|token| token.kind == Kind::Name).is_some_and(|name| name.is_name("for"));
        let is_searched = !is_loop && self.before(start, 1).is_some_and(|token| token.is_name("in"));
        let is_tested = self.tokens.get(end + 1).is_some_and(|token| token.is_name("is"));
        let is_listed = self.is_symbol_after(end, "|")
            && self.tokens.get(end + 2).is_some_and(|filter| filter.is_name("dict2items"));
        let has_key = self.is_symbol_after(end, ".") || self.is_symbol_after(end, "[");
        is_searched || is_tested || is_listed || has_key
    }

    /// The same for `'ansible_' + name`, where `name` can be that of a fact with a value of the project.
    fn can_be_set_in_project(&mut self, index: usize) -> bool {
        let start = self.tokens[index].value.replace(PLACEHOLDER, "");
        let has_address = self.closing_bracket(index - 1).is_some_and(|closing| self.has_address_after(closing));
        let is_possible = |name: &str| {
            name.starts_with(&start) && fact_of(name).is_some_and(|fact| is_interface(fact) || !has_address)
        };
        let set = self.variables.project.find_assigned(is_possible);
        if let Some((name, place)) = set {
            self.doubt(index, &format!("{place} gives a value to {name}"));
        }
        set.is_some()
    }

    /// The name of the fact in this token. A name that is not known is an interface if it has an address.
    fn fact_at(&self, index: usize) -> Option<String> {
        let value = &self.tokens[index].value;
        if let Some(fact) = key_of_fact(value) {
            return Some(fact.to_string());
        }
        value.strip_prefix(PREFIX).filter(|_| self.has_address_after(index)).map(str::to_string)
    }

    /// Whether a key of a network interface comes after this word, as in `.ipv4` or `['ipv4']`.
    fn has_address_after(&self, index: usize) -> bool {
        let is_key = self.is_symbol_after(index, ".") || self.is_symbol_after(index, "[");
        let key = self.tokens.get(index + 2);
        is_key && key.is_some_and(|key| INTERFACE_KEYS.contains(&key.value.as_str()))
    }

    fn reference(&self, fact: &str) -> String {
        match self.notation {
            Notation::Quoted(quote) => format!("ansible_facts[{quote}{fact}{quote}]"),
            Notation::Dotted => format!("ansible_facts.{fact}"),
        }
    }

    /// The owner of the key after this `.` or `[`.
    fn owner_before(&self, index: usize) -> Owner {
        let Some(last) = self.before(index, 1) else { return Owner::Other };
        if last.value == RESULT_KEY {
            return Owner::Result;
        }
        let is_variable = !self.is_symbol_before(index, 2, ".");
        if last.is_name(VARS) && is_variable {
            return Owner::Variables;
        }
        if last.is_symbol("]") {
            let Some(opening) = self.opening_bracket(index - 1) else { return Owner::Other };
            return match self.before(opening, 1) {
                Some(name) if name.is_name(HOSTVARS) => Owner::Host,
                _ if self.tokens[opening + 1].value == RESULT_KEY => Owner::Result,
                _ => Owner::Other,
            };
        }
        let is_host_name = !is_variable && self.before(index, 3).is_some_and(|name| name.is_name(HOSTVARS));
        if is_host_name {
            Owner::Host
        } else {
            Owner::Other
        }
    }

    fn opening_bracket(&self, closing: usize) -> Option<usize> {
        self.pair_of_bracket((0..=closing).rev())
    }

    fn closing_bracket(&self, opening: usize) -> Option<usize> {
        self.pair_of_bracket(opening..self.tokens.len())
    }

    /// The bracket that goes with the first of these words, which is one too.
    fn pair_of_bracket(&self, mut words: impl Iterator<Item = usize>) -> Option<usize> {
        let mut depth = 0;
        words.find(|&index| {
            let token = &self.tokens[index];
            if token.is_symbol("[") || token.is_symbol("(") {
                depth += 1;
            } else if token.is_symbol("]") || token.is_symbol(")") {
                depth -= 1;
            }
            depth == 0
        })
    }

    fn rewrite_text(&mut self, index: usize) {
        let value = self.tokens[index].value.as_str();
        if !value.contains(PREFIX) && !is_short_fact(first_key(value)) {
            return;
        }
        if self.is_extracted(index) {
            return self.rewrite_extracted(index);
        }
        if self.is_symbol_before(index, 1, "[") && self.rewrite_key(index) {
            return;
        }
        if self.is_attribute_of_hosts(index) {
            return self.rewrite_attribute(index);
        }
        if mentions_fact(value) || value.ends_with(PREFIX) || self.start_of_fact(index).is_some() {
            self.doubt(index, NAME_IN_A_TEXT);
        }
    }

    /// `hostvars[host]['ansible_fqdn']`, `vars['ansible_fqdn']` and the same with a name that is put together.
    /// Says whether this text is a key at all.
    fn rewrite_key(&mut self, index: usize) -> bool {
        let owner = self.owner_before(index - 1);
        if owner == Owner::Result {
            return true;
        }
        let value = &self.tokens[index].value;
        let is_whole_key = self.is_symbol_after(index, "]");
        let start = if is_whole_key { key_of_fact(value) } else { self.start_of_fact(index) };
        let Some(start) = start else { return false };
        if owner == Owner::Other && is_short_fact(value) {
            return true;
        }
        if !is_whole_key && !self.is_surely_fact(index, start) {
            self.doubt(index, NAME_NOT_KNOWN);
            return true;
        }
        let stays = if is_whole_key {
            self.has_other_meaning(index, value, index + 1)
        } else {
            self.can_be_set_in_project(index)
        };
        if stays {
            return true;
        }
        let (old_key, key) = self.key_without_prefix(index, start);
        match owner {
            Owner::Host => self.edit(old_key, format!("{}][{key}", self.same_quotes(index, RESULT_KEY))),
            Owner::Variables => {
                self.edit(self.tokens[index - 2].range.clone(), RESULT_KEY.to_string());
                self.edit(old_key, key);
            }
            Owner::Result | Owner::Other => self.doubt(index, NOT_SURELY_A_HOST),
        }
        true
    }

    /// The letters to replace, and with what. `'ansible_' + name` is only `name` without the prefix.
    fn key_without_prefix(&self, index: usize, start: &str) -> (Range<usize>, String) {
        let range = self.tokens[index].range.clone();
        match self.tokens.get(index + 2) {
            Some(name) if start.is_empty() => (range.start..name.range.start, String::new()),
            _ => (range, self.same_quotes(index, start)),
        }
    }

    /// What is after the prefix in `'ansible_' + name`, `'ansible_eth' ~ number` or `'ansible_%s' | format(name)`,
    /// if a fact can start with that.
    fn start_of_fact(&self, index: usize) -> Option<&'a str> {
        let start = self.tokens[index].value.strip_prefix(PREFIX)?;
        let is_joined = self.is_symbol_after(index, "+") || self.is_symbol_after(index, "~");
        let is_filled = start.contains(PLACEHOLDER) && self.is_symbol_after(index, "|");
        let known_start = start.split(PLACEHOLDER).next().unwrap_or(start);
        ((is_joined || is_filled) && can_start_fact(known_start)).then_some(start)
    }

    /// Whether a name that is put together can only be a fact, because of its start, of what comes after it or of
    /// the values that its variable has in the file.
    fn is_surely_fact(&self, index: usize, start: &str) -> bool {
        let Some(closing) = self.closing_bracket(index - 1) else { return false };
        // In `'ansible_' + a if b else c`, the prefix is not of `c`.
        let is_choice = self.tokens[index..closing].iter().any(|token| token.is_name("if") || token.is_name("or"));
        if is_choice {
            return false;
        }
        let is_start_of_interface = is_interface(&format!("{}0", start.replace(PLACEHOLDER, "")));
        let names_facts = || self.joined_variable(index).is_some_and(|name| self.variables.scopes.names_facts(name));
        is_start_of_interface || self.has_address_after(closing) || names_facts()
    }

    /// The `name` in `['ansible_' + name]` or `['ansible_%s' | format(name)]`, if there is nothing else in the key.
    fn joined_variable(&self, index: usize) -> Option<&'a str> {
        let after = &self.tokens[index + 1..];
        let (variable, rest) = match self.tokens[index].value.strip_prefix(PREFIX)? {
            "" => (after.get(1)?, after.get(2..)?),
            PLACEHOLDER if after.get(1)?.is_name("format") && after.get(4)?.is_symbol(")") => {
                (after.get(3)?, after.get(5..)?)
            }
            _ => return None,
        };
        let is_alone = rest.get(dash_replacement(rest)).is_some_and(|token| token.is_symbol("]"));
        (variable.kind == Kind::Name && is_alone).then_some(variable.value.as_str())
    }

    /// `map('extract', hostvars, 'ansible_fqdn')` or `map('extract', hostvars, ['ansible_eth0', 'mtu'])`.
    fn is_extracted(&self, index: usize) -> bool {
        let comma = if self.is_symbol_before(index, 1, "[") { 2 } else { 1 };
        self.is_symbol_before(index, comma, ",")
            && self.before(index, comma + 1).is_some_and(|token| token.is_name(HOSTVARS))
            && self.before(index, comma + 3).is_some_and(|token| token.is(Kind::Text, "extract"))
    }

    fn rewrite_extracted(&mut self, index: usize) {
        let name = &self.tokens[index].value;
        let Some(fact) = key_of_fact(name) else { return };
        if self.has_other_meaning(index, name, index) {
            return;
        }
        let path = format!("{}, {}", self.same_quotes(index, RESULT_KEY), self.same_quotes(index, fact));
        let is_in_list = self.is_symbol_before(index, 1, "[");
        let range = self.tokens[index].range.clone();
        match (is_in_list, self.notation) {
            (true, _) => self.edit(range, path),
            (false, Notation::Quoted(_)) => self.edit(range, format!("[{path}]")),
            (false, Notation::Dotted) => self.doubt(index, NAME_IN_A_TEXT),
        }
    }

    /// `map('extract', hostvars) | map(attribute='ansible_fqdn')` and other filters on whole hosts.
    fn is_attribute_of_hosts(&self, index: usize) -> bool {
        let is_named = self.is_symbol_before(index, 1, "=")
            && self.before(index, 2).is_some_and(|token| token.is_name("attribute"));
        let is_first = self.is_symbol_before(index, 1, "(")
            && self.before(index, 2).is_some_and(|token| FILTERS_BY_ATTRIBUTE.contains(&token.value.as_str()));
        let hosts = self.tokens[..index].iter().rposition(|token| token.is_name(HOSTVARS));
        (is_named || is_first) && hosts.is_some_and(|hosts| self.gets_whole_hosts(hosts, index))
    }

    /// Whether the filter with the word at `index` gets the hosts of `map('extract', hostvars)`, and not something
    /// that another filter took from them.
    fn gets_whole_hosts(&self, hosts: usize, index: usize) -> bool {
        let is_extracted = self.before(hosts, 2).is_some_and(|token| token.is(Kind::Text, "extract"));
        if !is_extracted || !self.is_symbol_after(hosts, ")") {
            return false;
        }
        let mut end = hosts + 1;
        while self.is_symbol_after(end, "|") {
            let filter = end + 2;
            end = self.end_of_filter(filter);
            if index < end {
                return true;
            }
            let keeps_hosts =
                self.tokens.get(filter).is_some_and(|name| KEEPING_FILTERS.contains(&name.value.as_str()));
            if !keeps_hosts {
                return false;
            }
        }
        false
    }

    /// The last word of `sort` or `sort(reverse=true)`.
    fn end_of_filter(&self, name: usize) -> usize {
        if self.is_symbol_after(name, "(") {
            self.closing_bracket(name + 1).unwrap_or(self.tokens.len())
        } else {
            name
        }
    }

    fn rewrite_attribute(&mut self, index: usize) {
        let value = &self.tokens[index].value;
        let name = first_key(value);
        let Some(fact) = key_of_fact(name) else { return };
        if self.has_other_meaning(index, name, index) {
            return;
        }
        let path = format!("{RESULT_KEY}.{fact}{}", &value[name.len()..]);
        self.edit(self.tokens[index].range.clone(), self.same_quotes(index, &path));
    }

    /// The text with the quotes that this token has in the file, which can be `\"` or `''`.
    fn same_quotes(&self, index: usize, text: &str) -> String {
        let range = self.tokens[index].range.clone();
        let quote = self.source.written(range.start..range.start + 1);
        format!("{quote}{text}{quote}")
    }

    fn edit(&mut self, letters: Range<usize>, text: String) {
        self.changes.edits.push(Edit { range: self.source.file_range(letters), text });
    }

    fn doubt(&mut self, index: usize, reason: &str) {
        let token = &self.tokens[index];
        let mut words = token.value.split(|letter: char| !is_name_letter(letter));
        let name = words.find(|word| fact_of(word).is_some()).unwrap_or(&token.value).to_string();
        let position = self.source.file_range(token.range.clone()).start;
        self.changes.doubts.push(Doubt { position, name, reason: reason.to_string() });
    }
}

/// The key in `ansible_facts` of a name, with or without prefix.
fn key_of_fact(name: &str) -> Option<&str> {
    fact_of(name).or(Some(name).filter(|name| is_short_fact(name)))
}

/// `ansible_eth0` in `ansible_eth0.mtu`.
fn first_key(path: &str) -> &str {
    path.split('.').next().unwrap_or(path)
}
