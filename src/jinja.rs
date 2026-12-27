//! Finds the expressions of a Jinja text and splits them into words. It does not need to understand them.

use crate::facts::is_name_letter;
use crate::source::Source;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Name,
    /// `'text'` or `"text"`. The value is without the quotes, and the range is with them.
    Text,
    Symbol,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: Kind,
    pub value: String,
    pub range: Range<usize>,
}

impl Token {
    pub fn is(&self, kind: Kind, value: &str) -> bool {
        self.kind == kind && self.value == value
    }

    pub fn is_symbol(&self, value: &str) -> bool {
        self.is(Kind::Symbol, value)
    }

    pub fn is_name(&self, value: &str) -> bool {
        self.is(Kind::Name, value)
    }
}

pub type Expression = Vec<Token>;

const COMPARISONS: [&str; 5] = ["==", "!=", "<=", ">=", "//"];
const END_OF_RAW: &str = "endraw";
const GITHUB_START: &str = "${{";

/// The inside of each `{{ }}` and `{% %}`, without comments and `raw` blocks.
pub fn expressions(source: &Source) -> Vec<Expression> {
    let mut expressions = Vec::new();
    let mut index = 0;
    while index < source.len() {
        if source.starts_with(index, "{#") {
            index = find(source, index + 2, "#}") + 2;
            continue;
        }
        let end = match (source.starts_with(index, "{{"), source.starts_with(index, "{%")) {
            (true, _) => "}}",
            (_, true) => "%}",
            _ => {
                index += 1;
                continue;
            }
        };
        let (expression, after) = read(source, index + 2, Some(end));
        index = after + end.len();
        if end == "%}" && starts_raw_block(&expression) {
            index = find(source, index, END_OF_RAW);
        }
        expressions.push(expression);
    }
    expressions
}

/// A text that is all one expression, as in `when: ansible_os_family == "Debian"`.
pub fn whole(source: &Source) -> Expression {
    read(source, 0, None).0
}

/// True for the inside of `${{ }}`.
pub fn has_dollar_before(source: &Source, expression: &[Token]) -> bool {
    let start = expression.first().map_or(0, |token| token.range.start);
    let is_space = |index: usize| source.at(index).is_some_and(char::is_whitespace);
    let marks_end = (0..start).rev().find(|&index| !is_space(index)).map_or(0, |last| last + 1);
    marks_end.checked_sub(GITHUB_START.len()).is_some_and(|start| source.starts_with(start, GITHUB_START))
}

/// `raw`, with or without the `-` that removes white space.
fn starts_raw_block(block: &[Token]) -> bool {
    let mut words = block.iter().filter(|token| !token.is_symbol("-"));
    words.next().is_some_and(|word| word.is_name("raw")) && words.next().is_none()
}

fn find(source: &Source, from: usize, text: &str) -> usize {
    (from..source.len()).find(|&index| source.starts_with(index, text)).unwrap_or(source.len())
}

/// The words until `end`, and where that is. A `}}` that closes two dictionaries is not the end.
fn read(source: &Source, start: usize, end: Option<&str>) -> (Expression, usize) {
    let mut tokens = Expression::new();
    let mut index = start;
    let mut open_braces = 0;
    while let Some(letter) = source.at(index) {
        if open_braces == 0 && end.is_some_and(|end| source.starts_with(index, end)) {
            break;
        }
        if letter.is_whitespace() {
            index += 1;
            continue;
        }
        match letter {
            '{' => open_braces += 1,
            '}' => open_braces -= 1,
            _ => {}
        }
        let token = read_token(source, index, letter);
        index = token.range.end;
        tokens.push(token);
    }
    (tokens, index)
}

fn read_token(source: &Source, start: usize, first: char) -> Token {
    if matches!(first, '\'' | '"') {
        return read_text(source, start, first);
    }
    if is_name_letter(first) {
        let is_inside = |index: &usize| source.at(*index).is_some_and(is_name_letter);
        let end = (start..).take_while(is_inside).last().map_or(start, |last| last + 1);
        let kind = if first.is_ascii_digit() { Kind::Symbol } else { Kind::Name };
        return Token { kind, value: source.text(start..end), range: start..end };
    }
    let is_comparison = COMPARISONS.iter().any(|comparison| source.starts_with(start, comparison));
    let end = start + if is_comparison { 2 } else { 1 };
    Token { kind: Kind::Symbol, value: source.text(start..end), range: start..end }
}

fn read_text(source: &Source, start: usize, quote: char) -> Token {
    let mut index = start + 1;
    while let Some(letter) = source.at(index) {
        if letter == quote {
            return Token { kind: Kind::Text, value: source.text(start + 1..index), range: start..index + 1 };
        }
        index += if letter == '\\' { 2 } else { 1 };
    }
    // The quote is never closed, so this is not a text.
    Token { kind: Kind::Symbol, value: quote.to_string(), range: start..start + 1 }
}

/// The names that a block such as `set`, `for` or `macro` gives a value to.
pub fn assigned_names(expression: &[Token]) -> Vec<&Token> {
    let Some(start) = expression.iter().position(|token| token.kind == Kind::Name) else { return Vec::new() };
    let (block, rest) = (expression[start].value.as_str(), &expression[start + 1..]);
    let is_call_with_names = rest.first().is_some_and(|token| token.is_symbol("("));
    match block {
        "set" => names_until(rest, "="),
        "for" => names_until(rest, "in"),
        "call" if !is_call_with_names => Vec::new(),
        "macro" | "call" => names_until(rest, ")"),
        "with" => rest.windows(2).filter(|pair| pair[1].is_symbol("=")).map(|pair| &pair[0]).collect(),
        "from" | "import" => {
            let names = rest.iter().skip_while(|token| block == "from" && !token.is_name("import"));
            names.filter(|token| token.kind == Kind::Name).collect()
        }
        _ => Vec::new(),
    }
}

/// Without the values of `macro show(name=value)`, which only use a name.
fn names_until<'a>(tokens: &'a [Token], end: &str) -> Vec<&'a Token> {
    let length = tokens.iter().position(|token| token.value == end).unwrap_or(tokens.len());
    let is_name = |index: &usize| tokens[*index].kind == Kind::Name;
    let is_value = |index: usize| index > 0 && tokens[index - 1].is_symbol("=");
    (0..length).filter(is_name).filter(|&index| !is_value(index)).map(|index| &tokens[index]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<Vec<String>> {
        let source = Source::literal(text, 0..text.len());
        let values = |expression: Expression| expression.into_iter().map(|token| token.value).collect();
        expressions(&source).into_iter().map(values).collect()
    }

    #[test]
    fn only_the_inside_of_the_braces_is_code() {
        assert_eq!(words("a {{ b.c }} d {% if e == 'f' %}"), [vec!["b", ".", "c"], vec!["if", "e", "==", "f"]]);
    }

    #[test]
    fn comments_and_raw_blocks_are_not_code() {
        assert_eq!(words("{# {{ a }} #}{% raw %}{{ b }}{% endraw %}{{ c }}"), [vec!["raw"], vec!["c"]]);
    }

    #[test]
    fn blocks_give_a_value_to_names() {
        for (block, names) in [
            ("set a = b", vec!["a"]),
            ("for a, b in c", vec!["a", "b"]),
            ("macro m(a, b=c)", vec!["m", "a", "b"]),
            ("call(a) m(b)", vec!["a"]),
            ("call m(a)", vec![]),
            ("with a = b, c = d", vec!["a", "c"]),
            ("from 'm.j2' import a as b", vec!["import", "a", "as", "b"]),
        ] {
            let template = format!("{{% {block} %}}");
            let expression = expressions(&Source::literal(&template, 0..template.len())).remove(0);
            let assigned: Vec<_> = assigned_names(&expression).iter().map(|token| token.value.as_str()).collect();
            assert_eq!(assigned, names, "{block}");
        }
    }

    #[test]
    fn braces_inside_a_text_or_a_dictionary_do_not_end_the_expression() {
        assert_eq!(words("{{ '}}' ~ {'a': {}} }}{{ b }}").len(), 2);
        assert_eq!(words("{{ {'a': {}}}}{{ b }}").len(), 2);
    }
}
