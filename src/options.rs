//! What the person asked for in the command line.

use std::path::PathBuf;

pub const HELP: &str = "\
fixfacts: changes ansible_os_family to ansible_facts['os_family'] in playbooks, roles and templates

Usage: fixfacts [--write | --check] [PATH]...

Without options it only shows the changes. Without paths it looks in this folder.

Options:
      --write     Change the files
      --check     Show only the lines, and fail if there is something to change
  -h, --help      Show this help
  -V, --version   Show the version

It ends with 1 if --check finds something to change, and with 2 if a file could not be read, written or
understood. The places to look at do not make it fail.
";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mode {
    Show,
    Write,
    Check,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Help,
    Version,
    Fix { mode: Mode, paths: Vec<PathBuf> },
}

pub fn parse(arguments: impl Iterator<Item = String>) -> Result<Action, String> {
    let mut mode = Mode::Show;
    let mut paths = Vec::new();
    for argument in arguments {
        let asked = match argument.as_str() {
            "-h" | "--help" => return Ok(Action::Help),
            "-V" | "--version" => return Ok(Action::Version),
            "--write" => Mode::Write,
            "--check" => Mode::Check,
            option if option.starts_with('-') => return Err(format!("there is no option {option}; see --help")),
            path => {
                paths.push(PathBuf::from(path));
                continue;
            }
        };
        if mode != Mode::Show && mode != asked {
            return Err("--write and --check cannot go together".to_string());
        }
        mode = asked;
    }
    if paths.is_empty() {
        paths.push(PathBuf::from("."));
    }
    Ok(Action::Fix { mode, paths })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(arguments: &[&str]) -> Result<Action, String> {
        parse(arguments.iter().map(|argument| argument.to_string()))
    }

    #[test]
    fn it_only_shows_this_folder_by_default() {
        assert_eq!(parsed(&[]), Ok(Action::Fix { mode: Mode::Show, paths: vec![PathBuf::from(".")] }));
    }

    #[test]
    fn it_does_not_write_and_check_at_once() {
        assert!(parsed(&["--write", "--check"]).is_err());
    }

    #[test]
    fn an_unknown_option_is_an_error() {
        assert!(parsed(&["--wirte"]).unwrap_err().contains("--wirte"));
    }
}
