//! The lines that GitHub Actions shows next to the code of a pull request, as ansible-lint also writes them.

use crate::options::Mode;
use std::path::MAIN_SEPARATOR;

pub enum Level {
    /// Something to change, which makes `--check` fail.
    Error,
    /// A place to look at.
    Warning,
}

/// Whether to write them. GitHub gives this variable to all that runs there.
pub fn are_wanted(mode: Mode) -> bool {
    mode == Mode::Check && std::env::var_os("GITHUB_ACTIONS").is_some_and(|value| value == "true")
}

pub fn annotation(level: Level, path: &str, line: usize, message: &str) -> String {
    let level = match level {
        Level::Error => "error",
        Level::Warning => "warning",
    };
    // GitHub does not find `./site.yml`, or `.\site.yml` of Windows.
    let path = path.replace(MAIN_SEPARATOR, "/");
    let path = escaped(path.strip_prefix("./").unwrap_or(&path)).replace(':', "%3A").replace(',', "%2C");
    format!("::{level} file={path},line={line}::{}", escaped(message))
}

fn escaped(text: &str) -> String {
    text.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_of_github_are_escaped() {
        let written = annotation(Level::Warning, "./a,b:c.j2", 3, "100 %\nof x: y, z");
        assert_eq!(written, "::warning file=a%2Cb%3Ac.j2,line=3::100 %25%0Aof x: y, z");
    }
}
