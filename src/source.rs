//! A text as Jinja sees it, and where each of its letters is in the file. They differ inside the quotes of
//! YAML, where `\"` and `''` are one letter.

use std::ops::Range;

struct Letter {
    value: char,
    range: Range<usize>,
}

pub struct Source<'a> {
    file: &'a str,
    letters: Vec<Letter>,
}

/// A change in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

impl<'a> Source<'a> {
    /// A part of the file where each letter is itself.
    pub fn literal(file: &'a str, range: Range<usize>) -> Self {
        let start = range.start;
        let letter_at = |(offset, value): (usize, char)| {
            let position = start + offset;
            Letter { value, range: position..position + value.len_utf8() }
        };
        Self { file, letters: file[range].char_indices().map(letter_at).collect() }
    }

    /// The inside of `'...'` in YAML, where a quote is written twice.
    pub fn single_quoted(file: &'a str, range: Range<usize>) -> Self {
        Self::literal(file, range).with_pairs('\'', |second| second)
    }

    /// The inside of `"..."` in YAML, where a backslash gives another meaning to the next letter.
    pub fn double_quoted(file: &'a str, range: Range<usize>) -> Self {
        Self::literal(file, range).with_pairs('\\', |second| match second {
            'n' => '\n',
            't' => '\t',
            other => other,
        })
    }

    /// Joins each `first` and the letter after it into one letter.
    fn with_pairs(self, first: char, meaning: fn(char) -> char) -> Self {
        let mut joined = Vec::with_capacity(self.letters.len());
        let mut letters = self.letters.into_iter();
        while let Some(mut letter) = letters.next() {
            if letter.value == first {
                if let Some(second) = letters.next() {
                    letter.value = meaning(second.value);
                    letter.range.end = second.range.end;
                }
            }
            joined.push(letter);
        }
        Self { file: self.file, letters: joined }
    }

    pub fn len(&self) -> usize {
        self.letters.len()
    }

    pub fn at(&self, index: usize) -> Option<char> {
        self.letters.get(index).map(|letter| letter.value)
    }

    pub fn starts_with(&self, index: usize, text: &str) -> bool {
        text.chars().enumerate().all(|(offset, value)| self.at(index + offset) == Some(value))
    }

    pub fn text(&self, range: Range<usize>) -> String {
        self.letters[range].iter().map(|letter| letter.value).collect()
    }

    /// The part of the file with these letters, which are at least one.
    pub fn file_range(&self, range: Range<usize>) -> Range<usize> {
        self.letters[range.start].range.start..self.letters[range.end - 1].range.end
    }

    /// The letters as the file has them, with their backslashes.
    pub fn written(&self, range: Range<usize>) -> &'a str {
        &self.file[self.file_range(range)]
    }
}

/// Makes the changes, which are in order and do not overlap.
pub fn apply(text: &str, edits: &[Edit]) -> String {
    let mut result = String::with_capacity(text.len());
    let mut copied = 0;
    for edit in edits {
        result.push_str(&text[copied..edit.range.start]);
        result.push_str(&edit.text);
        copied = edit.range.end;
    }
    result.push_str(&text[copied..]);
    result
}
