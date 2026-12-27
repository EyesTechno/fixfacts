//! Finds the Jinja of a file and changes its facts.

use crate::inventory;
use crate::jinja::{self, Expression};
use crate::project::View;
use crate::python;
use crate::rewrite::{rewrite, Changes, Notation, Variables};
use crate::scopes::Scopes;
use crate::source::Source;
use crate::yaml::{self, Broken, Scalar, Style};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Language {
    Yaml,
    /// The YAML of GitHub Actions, where `${{ }}` is not Jinja.
    Workflow,
    Template,
    /// An inventory in INI format.
    Inventory,
    /// `ansible.cfg`, which has no Jinja.
    Settings,
    /// Plugins and tests, which are never changed.
    Python,
}

/// A template, one text of a YAML file or one line of an inventory.
pub struct Part<'a> {
    pub source: Source<'a>,
    pub expressions: Vec<Expression>,
    notation: Notation,
}

/// Ansible reads the values of these keys as expressions, without `{{ }}`.
const CONDITIONS: [&str; 6] = ["when", "changed_when", "failed_when", "until", "break_when", "that"];
const DEBUG_MODULES: [&str; 2] = ["debug", "ansible.builtin.debug"];
/// `debug: var=ansible_fqdn`, in one line.
const DEBUG_ARGUMENT: &str = "var=";

/// The first line of a template can change `{{` for something else: `#jinja2: variable_start_string:'[%'`.
const TEMPLATE_OPTIONS: &str = "#jinja2:";
const DELIMITER_OPTION: &str = "_string";

pub fn convert(text: &str, language: Language, project: View) -> Result<Changes, String> {
    let mut all = Changes::default();
    if language == Language::Python {
        all.doubts = python::doubts(text);
    }
    for part in parts(text, language)? {
        let mut scopes = Scopes::default();
        for expression in &part.expressions {
            scopes.enter(expression);
            let variables = Variables { project, scopes: &scopes };
            let changes = rewrite(&part.source, expression, variables, part.notation);
            all.edits.extend(changes.edits);
            all.doubts.extend(changes.doubts);
        }
    }
    Ok(all)
}

pub fn parts(text: &str, language: Language) -> Result<Vec<Part<'_>>, String> {
    match language {
        Language::Template => template_part(text).map(|part| vec![part]),
        Language::Inventory => Ok(inventory::lines(text).map(|line| inventory_part(text, line)).collect()),
        Language::Settings | Language::Python => Ok(Vec::new()),
        Language::Yaml => yaml_parts(text),
        Language::Workflow => yaml_parts(text).map(without_github_expressions),
    }
}

fn yaml_parts(text: &str) -> Result<Vec<Part<'_>>, String> {
    let scalars = yaml::scalars(text).map_err(|Broken(position)| {
        let line = line_of(text, position);
        format!("the YAML that starts in line {line} never ends")
    })?;
    Ok(scalars.iter().filter(|scalar| !scalar.is_unsafe).map(|scalar| yaml_part(text, scalar)).collect())
}

fn without_github_expressions(mut parts: Vec<Part>) -> Vec<Part> {
    for Part { source, expressions, .. } in &mut parts {
        expressions.retain(|expression| !jinja::has_dollar_before(source, expression));
    }
    parts
}

fn template_part(text: &str) -> Result<Part<'_>, String> {
    let options = text.lines().next().unwrap_or_default();
    if options.starts_with(TEMPLATE_OPTIONS) && options.contains(DELIMITER_OPTION) {
        return Err("its first line changes the marks of Jinja".to_string());
    }
    let source = Source::literal(text, 0..text.len());
    Ok(Part { expressions: jinja::expressions(&source), source, notation: Notation::Quoted('\'') })
}

/// With a dot, because the values of a host are read as in a shell, which takes some quotes away.
fn inventory_part(text: &str, line: Range<usize>) -> Part<'_> {
    let source = Source::literal(text, line);
    Part { expressions: jinja::expressions(&source), source, notation: Notation::Dotted }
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
