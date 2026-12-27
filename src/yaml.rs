//! Finds the texts of a YAML file, where they are and under which keys. It keeps no values: the rest of the
//! program only needs to know which parts of the file Ansible reads as Jinja.

use crate::source::Source;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Style {
    Plain,
    /// Without quotes, inside `[ ]` or `{ }`. It cannot have brackets or commas.
    PlainInFlow,
    Single,
    Double,
    /// After `|` or `>`.
    Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scalar {
    pub style: Style,
    /// Without the quotes.
    pub range: Range<usize>,
    pub is_key: bool,
    /// Marked with `!unsafe`: Ansible does not read it as Jinja.
    pub is_unsafe: bool,
    /// The nearest key that it is under, and the one above that.
    pub key: String,
    pub parent: String,
}

impl Scalar {
    pub fn source<'a>(&self, file: &'a str) -> Source<'a> {
        let range = self.range.clone();
        match self.style {
            Style::Single => Source::single_quoted(file, range),
            Style::Double => Source::double_quoted(file, range),
            Style::Plain | Style::PlainInFlow | Style::Block => Source::literal(file, range),
        }
    }
}

/// The position where the file stops being YAML that this module understands.
#[derive(Debug, PartialEq)]
pub struct Broken(pub usize);

/// A key whose value is not finished.
struct OpenKey {
    column: usize,
    name: String,
}

/// The column of the keys in `{ }`, which are deeper than any line.
const FLOW_COLUMN: usize = usize::MAX;

struct Scanner<'a> {
    text: &'a str,
    position: usize,
    open_keys: Vec<OpenKey>,
    scalars: Vec<Scalar>,
}

pub fn scalars(text: &str) -> Result<Vec<Scalar>, Broken> {
    let mut scanner = Scanner { text, position: 0, open_keys: Vec::new(), scalars: Vec::new() };
    if text.starts_with('\u{feff}') {
        scanner.position = '\u{feff}'.len_utf8();
    }
    while scanner.position < text.len() {
        scanner.read_line()?;
    }
    Ok(scanner.scalars)
}

impl Scanner<'_> {
    fn byte(&self) -> Option<u8> {
        self.byte_at(self.position)
    }

    fn byte_at(&self, position: usize) -> Option<u8> {
        self.text.as_bytes().get(position).copied()
    }

    fn is_space_at(&self, position: usize) -> bool {
        self.byte_at(position).map_or(true, |byte| byte.is_ascii_whitespace())
    }

    /// Whether `-`, `?` or `:` is alone here, and not the start of `-x`.
    fn is_indicator(&self, letter: u8) -> bool {
        self.byte() == Some(letter) && self.is_space_at(self.position + 1)
    }

    fn skip_spaces(&mut self) -> usize {
        let start = self.position;
        while matches!(self.byte(), Some(b' ' | b'\t')) {
            self.position += 1;
        }
        self.position - start
    }

    fn is_at_end_of_line(&self) -> bool {
        matches!(self.byte(), None | Some(b'\n' | b'\r' | b'#'))
    }

    fn end_of_line(&self, from: usize) -> usize {
        let rest = &self.text.as_bytes()[from..];
        rest.iter().position(|&byte| byte == b'\n').map_or(self.text.len(), |length| from + length)
    }

    fn go_to_next_line(&mut self) {
        self.position = (self.end_of_line(self.position) + 1).min(self.text.len());
    }

    fn read_line(&mut self) -> Result<(), Broken> {
        let line = self.position;
        let mut column = self.skip_spaces();
        if self.is_at_end_of_line() || self.text[line..].starts_with('%') {
            self.go_to_next_line();
            return Ok(());
        }
        let is_document_mark = self.text[line..].starts_with("---") || self.text[line..].starts_with("...");
        if is_document_mark && self.is_space_at(line + 3) {
            self.open_keys.clear();
            self.position = line + 3;
            column = 3 + self.skip_spaces();
        }
        let mut dash = None;
        while self.is_indicator(b'-') || self.is_indicator(b'?') {
            self.open_keys.retain(|key| key.column <= column);
            dash = Some(column);
            self.position += 1;
            column += 1 + self.skip_spaces();
        }
        if !self.is_at_end_of_line() {
            self.read_node(column, dash)?;
        }
        self.go_to_next_line();
        Ok(())
    }

    /// A value, or a key and the value that is in the same line.
    fn read_node(&mut self, column: usize, dash: Option<usize>) -> Result<(), Broken> {
        self.open_keys.retain(|key| key.column < column);
        let is_unsafe = self.skip_properties();
        if let Some(name) = self.read_key()? {
            self.open_keys.push(OpenKey { column, name });
            self.skip_spaces();
            let is_unsafe = self.skip_properties();
            return match self.is_at_end_of_line() {
                true => Ok(()),
                false => self.read_value(Some(column), is_unsafe),
            };
        }
        let parent = dash.or(self.open_keys.last().map(|key| key.column));
        self.read_value(parent, is_unsafe)
    }

    /// Skips tags and anchors, as in `!vault` and `&name`. Says whether there was an `!unsafe`.
    fn skip_properties(&mut self) -> bool {
        let mut is_unsafe = false;
        while matches!(self.byte(), Some(b'!' | b'&')) {
            let start = self.position;
            while !self.is_space_at(self.position) {
                self.position += 1;
            }
            is_unsafe |= &self.text[start..self.position] == "!unsafe";
            self.skip_spaces();
        }
        is_unsafe
    }

    /// Goes after the `:` if there is a key here. If not, it does not move.
    fn read_key(&mut self) -> Result<Option<String>, Broken> {
        let start = self.position;
        let (style, range) = match self.byte() {
            Some(b'"' | b'\'') => self.skip_quoted()?,
            Some(b'[' | b'{' | b'|' | b'>') => return Ok(None),
            _ => {
                let end = self.end_of_plain_line(true);
                self.position = end;
                (Style::Plain, start..end)
            }
        };
        self.skip_spaces();
        if !self.is_indicator(b':') {
            self.position = start;
            return Ok(None);
        }
        self.position += 1;
        let name = self.text[range.clone()].trim_end().to_string();
        self.add(style, range, true, false);
        Ok(Some(name))
    }

    /// `parent` is the column of the key or dash that this value belongs to.
    fn read_value(&mut self, parent: Option<usize>, is_unsafe: bool) -> Result<(), Broken> {
        match self.byte() {
            Some(b'"' | b'\'') => {
                let (style, range) = self.skip_quoted()?;
                self.add(style, range, false, is_unsafe);
            }
            Some(b'[' | b'{') => self.read_flow()?,
            Some(b'|' | b'>') => self.read_block(parent, is_unsafe),
            _ => {
                let start = self.position;
                let end = self.end_of_plain(parent);
                self.position = end;
                self.add(Style::Plain, start..end, false, is_unsafe);
            }
        }
        Ok(())
    }

    fn add(&mut self, style: Style, range: Range<usize>, is_key: bool, is_unsafe: bool) {
        let mut names = self.open_keys.iter().rev().map(|key| key.name.clone());
        let key = names.next().unwrap_or_default();
        let parent = names.next().unwrap_or_default();
        self.scalars.push(Scalar { style, range, is_key, is_unsafe, key, parent });
    }

    /// Goes after the closing quote, which can be in another line.
    fn skip_quoted(&mut self) -> Result<(Style, Range<usize>), Broken> {
        let start = self.position;
        let quote = self.byte();
        let style = if quote == Some(b'"') { Style::Double } else { Style::Single };
        self.position += 1;
        while let Some(byte) = self.byte() {
            let is_quote = Some(byte) == quote;
            let is_doubled = is_quote && style == Style::Single && self.byte_at(self.position + 1) == quote;
            if is_doubled || (byte == b'\\' && style == Style::Double) {
                self.position += 2;
                continue;
            }
            self.position += 1;
            if is_quote {
                return Ok((style, start + 1..self.position - 1));
            }
        }
        Err(Broken(start))
    }

    /// Where a text without quotes ends in this line. `: ` ends a key, but a value cannot have it.
    fn end_of_plain_line(&self, is_key: bool) -> usize {
        let line_end = self.end_of_line(self.position);
        let mut end = self.position;
        while end < line_end {
            let ends_key = is_key && self.byte_at(end) == Some(b':') && self.is_space_at(end + 1);
            let is_comment = self.is_space_at(end) && self.byte_at(end + 1) == Some(b'#');
            if ends_key || is_comment {
                break;
            }
            end += 1;
        }
        self.position + self.text[self.position..end].trim_end().len()
    }

    /// A text without quotes goes on in the next lines while they are deeper than its key.
    fn end_of_plain(&mut self, parent: Option<usize>) -> usize {
        let mut end = self.end_of_plain_line(false);
        while let Some(next) = self.continuation_after(end, parent) {
            self.position = next;
            end = self.end_of_plain_line(false);
        }
        end
    }

    fn continuation_after(&self, end: usize, parent: Option<usize>) -> Option<usize> {
        let next = self.text.len() - self.text[end..].trim_start().len();
        let line = self.text[end..next].rfind('\n').map(|offset| end + offset + 1)?;
        let is_comment = matches!(self.byte_at(next), None | Some(b'#'));
        (!is_comment && is_deeper(next - line, parent)).then_some(next)
    }

    /// A text after `|` or `>` has all the lines that are deeper than its key.
    fn read_block(&mut self, parent: Option<usize>, is_unsafe: bool) {
        self.go_to_next_line();
        let start = self.position;
        let mut end = start;
        while self.position < self.text.len() {
            let column = self.skip_spaces();
            let is_blank = matches!(self.byte(), None | Some(b'\n' | b'\r'));
            if !is_blank && !is_deeper(column, parent) {
                break;
            }
            self.go_to_next_line();
            if !is_blank {
                end = self.position;
            }
        }
        self.add(Style::Block, start..end, false, is_unsafe);
        // The caller goes to the next line, so this has to be the last one of the block.
        self.position = end.max(start).saturating_sub(1);
    }

    /// `[a, b]` or `{a: b}`, in one line or in several.
    fn read_flow(&mut self) -> Result<(), Broken> {
        let start = self.position;
        let depth = self.open_keys.len();
        self.position += 1;
        let mut is_unsafe = false;
        while let Some(byte) = self.byte() {
            match byte {
                b']' | b'}' => {
                    self.position += 1;
                    self.open_keys.truncate(depth);
                    return Ok(());
                }
                b',' => {
                    self.position += 1;
                    self.open_keys.truncate(depth);
                }
                b'[' | b'{' => self.read_flow()?,
                b'#' => self.go_to_next_line(),
                b'!' | b'&' => is_unsafe = self.skip_properties(),
                b':' => self.position += 1,
                _ if byte.is_ascii_whitespace() => self.position += 1,
                _ => {
                    self.read_flow_scalar(is_unsafe)?;
                    is_unsafe = false;
                }
            }
        }
        Err(Broken(start))
    }

    fn read_flow_scalar(&mut self, is_unsafe: bool) -> Result<(), Broken> {
        let (style, range) = match self.byte() {
            Some(b'"' | b'\'') => self.skip_quoted()?,
            _ => {
                let start = self.position;
                self.position = self.end_of_plain_in_flow();
                (Style::PlainInFlow, start..self.position)
            }
        };
        self.skip_spaces();
        let is_key = match style {
            Style::PlainInFlow => self.is_indicator(b':'),
            _ => self.byte() == Some(b':'),
        };
        self.add(style, range.clone(), is_key, is_unsafe);
        if is_key {
            let name = self.text[range].to_string();
            self.open_keys.push(OpenKey { column: FLOW_COLUMN, name });
        }
        Ok(())
    }

    fn end_of_plain_in_flow(&self) -> usize {
        let line_end = self.end_of_line(self.position);
        let mut end = self.position + 1;
        while end < line_end {
            let is_separator = matches!(self.byte_at(end), Some(b',' | b'[' | b']' | b'{' | b'}'));
            let ends_key = self.byte_at(end) == Some(b':') && self.is_space_at(end + 1);
            let is_comment = self.is_space_at(end) && self.byte_at(end + 1) == Some(b'#');
            if is_separator || ends_key || is_comment {
                break;
            }
            end += 1;
        }
        self.position + self.text[self.position..end].trim_end().len()
    }
}

fn is_deeper(column: usize, parent: Option<usize>) -> bool {
    parent.map_or(true, |parent| column > parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each text with its keys, as `parent/key: text`.
    fn texts(yaml: &str) -> Vec<String> {
        let describe = |scalar: Scalar| {
            let text = &yaml[scalar.range.clone()];
            format!("{}/{}: {}", scalar.parent, scalar.key, text)
        };
        scalars(yaml).unwrap().into_iter().filter(|scalar| !scalar.is_key).map(describe).collect()
    }

    #[test]
    fn a_text_knows_its_keys() {
        let yaml = "- hosts: all\n  tasks:\n  - debug:\n      var: a\n    when:\n    - b\n    - c # why\n  - d\n";
        assert_eq!(texts(yaml), ["/hosts: all", "debug/var: a", "tasks/when: b", "tasks/when: c", "/tasks: d"]);
    }

    #[test]
    fn a_text_can_have_several_lines() {
        assert_eq!(texts("when: a\n  and b\n\n  or c\nx: y\n"), ["/when: a\n  and b\n\n  or c", "/x: y"]);
        assert_eq!(texts("when:\n  a\n  and b\nx: y\n"), ["/when: a\n  and b", "/x: y"]);
        assert_eq!(texts("a: \"b\n  c\"\nd: e\n"), ["/a: b\n  c", "/d: e"]);
    }

    #[test]
    fn a_block_ends_where_its_key_does() {
        assert_eq!(
            texts("- a: |\n    b\n\n    # c\n  d: >-\n    e\n- f\n"),
            ["/a:     b\n\n    # c\n", "/d:     e\n", "/: f"]
        );
    }

    #[test]
    fn lists_and_dictionaries_in_a_line() {
        assert_eq!(texts("a: {b: c, d: [e, \"f, g\"]}\nh: [i]\n"), ["a/b: c", "a/d: e", "a/d: f, g", "/h: i"]);
    }

    #[test]
    fn a_quote_that_never_closes_is_an_error() {
        assert_eq!(scalars("a: b\nc: 'd\n"), Err(Broken(8)));
    }

    #[test]
    fn a_text_marked_as_unsafe_says_so() {
        assert!(scalars("a: !unsafe 'b'\n").unwrap()[1].is_unsafe);
    }
}
