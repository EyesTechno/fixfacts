//! Changes the facts of one Jinja expression.
//!
//! The same name can be a variable, a key of `hostvars`, a key of the result of a module (which keeps the
//! prefix) or just a text. What is not surely a fact stays as it is, and is reported as a doubt.

use crate::facts::{fact_of, is_interface, is_name_letter, mentions_fact, PREFIX};
use crate::jinja::{Kind, Token};
use crate::source::{Edit, Source};
use std::collections::HashMap;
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

/// The facts that the project gives a value to, and the place where it does.
pub type SetNames = HashMap<String, String>;

#[derive(Debug, Default)]
pub struct Changes {
    pub edits: Vec<Edit>,
    pub doubts: Vec<Doubt>,
}

const NOT_SURELY_A_HOST: &str = "it is not clear if this is the facts of a host or the result of a module";
const NAME_IN_A_TEXT: &str = "the name is in a text";

const HOSTVARS: &str = "hostvars";
const VARS: &str = "vars";
const RESULT_KEY: &str = "ansible_facts";

/// Filters whose first argument is the name of an attribute.
const FILTERS_BY_ATTRIBUTE: [&str; 3] = ["selectattr", "rejectattr", "groupby"];
/// Only the facts of a network interface have these, so they tell that a name such as `ansible_br_lan` is one.
const INTERFACE_KEYS: [&str; 3] = ["ipv4", "ipv6", "macaddress"];

pub fn rewrite(source: &Source, tokens: &[Token], set_names: &SetNames, notation: Notation) -> Changes {
    let mut rewriter = Rewriter { source, tokens, set_names, notation, changes: Changes::default() };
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
    set_names: &'a SetNames,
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
        let Some(fact) = self.fact_at(index) else { return };
        let is_filter = self.is_symbol_before(index, 1, "|");
        let is_argument_name = self.is_symbol_after(index, "=");
        if is_filter || is_argument_name {
            return;
        }
        let is_attribute = self.is_symbol_before(index, 1, ".");
        let owner = if is_attribute { self.owner_before(index - 1) } else { Owner::Host };
        match owner {
            Owner::Result => {}
            _ if self.is_set_in_project(index) => {}
            Owner::Host => self.edit(self.tokens[index].range.clone(), self.reference(&fact)),
            Owner::Variables | Owner::Other => self.doubt(index, NOT_SURELY_A_HOST),
        }
    }

    /// Reports the name if the project gives it a value, which `ansible_facts` would not have.
    fn is_set_in_project(&mut self, index: usize) -> bool {
        let place = self.set_names.get(&self.tokens[index].value);
        if let Some(place) = place {
            self.doubt(index, &format!("{place} gives it a value"));
        }
        place.is_some()
    }

    /// The name of the fact in this token. A name that is not known is an interface if it has an address.
    fn fact_at(&self, index: usize) -> Option<String> {
        let value = &self.tokens[index].value;
        if let Some(fact) = fact_of(value) {
            return Some(fact.to_string());
        }
        let is_key = self.is_symbol_after(index, ".") || self.is_symbol_after(index, "[");
        let key = self.tokens.get(index + 2)?;
        let has_address = is_key && INTERFACE_KEYS.contains(&key.value.as_str());
        value.strip_prefix(PREFIX).filter(|_| has_address).map(str::to_string)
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
        let mut depth = 0;
        for index in (0..=closing).rev() {
            match self.tokens[index].value.as_str() {
                "]" if self.tokens[index].kind == Kind::Symbol => depth += 1,
                "[" if self.tokens[index].kind == Kind::Symbol => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                return Some(index);
            }
        }
        None
    }

    fn rewrite_text(&mut self, index: usize) {
        let value = self.tokens[index].value.as_str();
        if !value.contains(PREFIX) {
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
        if mentions_fact(value) || value.ends_with(PREFIX) {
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
        let start = if is_whole_key { fact_of(value) } else { self.start_of_interface(index) };
        let Some(start) = start else { return false };
        if self.is_set_in_project(index) {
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
    /// if that can only be the name of an interface.
    fn start_of_interface(&self, index: usize) -> Option<&'a str> {
        let start = self.tokens[index].value.strip_prefix(PREFIX)?;
        let is_joined = self.is_symbol_after(index, "+") || self.is_symbol_after(index, "~");
        let is_filled = start.starts_with("%s") && self.is_symbol_after(index, "|");
        let can_be_interface = start.is_empty() || is_interface(&format!("{start}0"));
        ((is_joined && can_be_interface) || is_filled).then_some(start)
    }

    /// `map('extract', hostvars, 'ansible_fqdn')` or `map('extract', hostvars, ['ansible_eth0', 'mtu'])`.
    fn is_extracted(&self, index: usize) -> bool {
        let comma = if self.is_symbol_before(index, 1, "[") { 2 } else { 1 };
        self.is_symbol_before(index, comma, ",")
            && self.before(index, comma + 1).is_some_and(|token| token.is_name(HOSTVARS))
            && self.before(index, comma + 3).is_some_and(|token| token.is(Kind::Text, "extract"))
    }

    fn rewrite_extracted(&mut self, index: usize) {
        let Some(fact) = fact_of(&self.tokens[index].value) else { return };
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
        let has_whole_hosts = hosts.is_some_and(|hosts| self.is_symbol_after(hosts, ")"));
        (is_named || is_first) && has_whole_hosts
    }

    fn rewrite_attribute(&mut self, index: usize) {
        let value = &self.tokens[index].value;
        let name = value.split('.').next().unwrap_or(value);
        let Some(fact) = fact_of(name) else { return };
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
