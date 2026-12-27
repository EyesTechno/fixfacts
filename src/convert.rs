//! Finds the Jinja of a file and changes its facts.

use crate::facts::fact_of;
use crate::jinja::{self, Expression};
use crate::rewrite::{rewrite, Changes, Notation, SetNames, Variables};
use crate::scopes::Scopes;
use crate::source::Source;
use crate::yaml::{self, Broken, Scalar, Style};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Language {
    Yaml,
    Template,
}

/// A template, or one text of a YAML file.
struct Part<'a> {
    source: Source<'a>,
    expressions: Vec<Expression>,
    notation: Notation,
}

/// Ansible reads the values of these keys as expressions, without `{{ }}`.
const CONDITIONS: [&str; 6] = ["when", "changed_when", "failed_when", "until", "break_when", "that"];
const DEBUG_MODULES: [&str; 2] = ["debug", "ansible.builtin.debug"];
/// `debug: var=ansible_fqdn`, in one line.
const DEBUG_ARGUMENT: &str = "var=";
const SET_FACT_MODULES: [&str; 2] = ["set_fact", "ansible.builtin.set_fact"];
/// The values of these keys are names for a variable.
const NAMING_KEYS: [&str; 2] = ["register", "loop_var"];

/// The first line of a template can change `{{` for something else: `#jinja2: variable_start_string:'[%'`.
const TEMPLATE_OPTIONS: &str = "#jinja2:";
const DELIMITER_OPTION: &str = "_string";

pub fn convert(text: &str, language: Language, set_names: &SetNames) -> Result<Changes, String> {
    let mut all = Changes::default();
    for part in parts(text, language)? {
        let mut scopes = Scopes::default();
        for expression in &part.expressions {
            scopes.enter(expression);
            let variables = Variables { set_names, scopes: &scopes };
            let changes = rewrite(&part.source, expression, variables, part.notation);
            all.edits.extend(changes.edits);
            all.doubts.extend(changes.doubts);
        }
    }
    Ok(all)
}

/// The names of facts that a file gives a value to, and where. They are variables of the project.
pub fn set_names(text: &str, language: Language) -> Vec<(String, usize)> {
    let mut names = Vec::new();
    for Part { source, expressions, .. } in parts(text, language).unwrap_or_default() {
        for token in expressions.iter().flat_map(|expression| jinja::assigned_names(expression)) {
            names.push((token.value.clone(), source.file_range(token.range.clone()).start));
        }
    }
    if language == Language::Yaml {
        for scalar in yaml::scalars(text).unwrap_or_default() {
            let names_here = names_set_by(&scalar, &text[scalar.range.clone()]);
            names.extend(names_here.into_iter().map(|name| (name, scalar.range.start)));
        }
    }
    names.retain(|(name, _)| fact_of(name).is_some());
    names
}

fn names_set_by(scalar: &Scalar, value: &str) -> Vec<String> {
    let key = scalar.key.as_str();
    let is_set_fact = SET_FACT_MODULES.contains(&key);
    if scalar.is_key {
        // The keys that are under no other key are the variables of a file such as `defaults/main.yml`.
        let is_variable = is_set_fact || key == "vars" || key.is_empty();
        return if is_variable { vec![value.to_string()] } else { Vec::new() };
    }
    if NAMING_KEYS.contains(&key) {
        return vec![value.to_string()];
    }
    if is_set_fact {
        let arguments = value.split_whitespace().filter_map(|argument| argument.split_once('='));
        return arguments.map(|(name, _)| name.to_string()).collect();
    }
    Vec::new()
}

fn parts(text: &str, language: Language) -> Result<Vec<Part<'_>>, String> {
    match language {
        Language::Template => template_part(text).map(|part| vec![part]),
        Language::Yaml => {
            let scalars = yaml::scalars(text).map_err(|Broken(position)| {
                let line = line_of(text, position);
                format!("the YAML that starts in line {line} never ends")
            })?;
            Ok(scalars.iter().filter(|scalar| !scalar.is_unsafe).map(|scalar| yaml_part(text, scalar)).collect())
        }
    }
}

fn template_part(text: &str) -> Result<Part<'_>, String> {
    let options = text.lines().next().unwrap_or_default();
    if options.starts_with(TEMPLATE_OPTIONS) && options.contains(DELIMITER_OPTION) {
        return Err("its first line changes the marks of Jinja".to_string());
    }
    let source = Source::literal(text, 0..text.len());
    Ok(Part { expressions: jinja::expressions(&source), source, notation: Notation::Quoted('\'') })
}

fn yaml_part<'a>(text: &'a str, scalar: &Scalar) -> Part<'a> {
    let is_debug_argument =
        DEBUG_MODULES.contains(&scalar.key.as_str()) && text[scalar.range.clone()].starts_with(DEBUG_ARGUMENT);
    if is_debug_argument && scalar.style == Style::Plain {
        let source = Source::literal(text, scalar.range.start + DEBUG_ARGUMENT.len()..scalar.range.end);
        return Part { expressions: vec![jinja::whole(&source)], source, notation: Notation::Dotted };
    }
    let source = scalar.source(text);
    let expressions = if is_expression(scalar) { vec![jinja::whole(&source)] } else { jinja::expressions(&source) };
    Part { expressions, source, notation: notation_in(scalar.style) }
}

fn is_expression(scalar: &Scalar) -> bool {
    let is_debug_variable = scalar.key == "var" && DEBUG_MODULES.contains(&scalar.parent.as_str());
    !scalar.is_key && (is_debug_variable || CONDITIONS.contains(&scalar.key.as_str()))
}

fn notation_in(style: Style) -> Notation {
    match style {
        Style::Single => Notation::Quoted('"'),
        Style::Double | Style::Plain | Style::Block => Notation::Quoted('\''),
        Style::PlainInFlow => Notation::Dotted,
    }
}

/// For people, who count from 1.
pub fn line_of(text: &str, position: usize) -> usize {
    text[..position].matches('\n').count() + 1
}
