use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

mod assignments;
mod convert;
mod facts;
mod files;
mod inventory;
mod jinja;
mod options;
mod project;
mod python;
mod rewrite;
mod scopes;
mod settings;
mod source;
mod yaml;

use convert::{line_of, Language};
use options::{Action, Mode, HELP};
use project::Project;

const VERSION: &str = concat!("fixfacts ", env!("CARGO_PKG_VERSION"), "\n");
const NEEDS_CHANGES: u8 = 1;
const FAILURE: u8 = 2;

struct Text {
    path: String,
    language: Language,
    content: String,
}

#[derive(Default)]
struct Totals {
    changes: usize,
    files: usize,
    doubts: usize,
    failures: usize,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("fixfacts: {message}");
            ExitCode::from(FAILURE)
        }
    }
}

fn run() -> Result<u8, String> {
    let (mode, paths) = match options::parse(std::env::args().skip(1))? {
        Action::Help => return print(HELP).map(|()| 0),
        Action::Version => return print(VERSION).map(|()| 0),
        Action::Fix { mode, paths } => (mode, paths),
    };
    let mut texts = Vec::new();
    for file in files::find(&paths)? {
        let Some(content) = files::read(&file.path)? else { continue };
        if let Some(language) = file.language(&content) {
            texts.push(Text { path: file.path.display().to_string(), language, content });
        }
    }
    // Any file of the project can give a value to a name, so this looks at all of them before any change.
    let mut project = Project::default();
    for Text { path, language, content } in &texts {
        project.add_file(path, content, *language);
    }
    texts.iter().filter(|text| text.language == Language::Settings).for_each(explain_option);
    let mut totals = Totals::default();
    for text in &texts {
        fix(text, &project, mode, &mut totals)?;
    }
    report(&totals, mode);
    Ok(match (totals.failures, mode) {
        (1.., _) => FAILURE,
        (0, Mode::Check) if totals.changes > 0 => NEEDS_CHANGES,
        _ => 0,
    })
}

fn explain_option(settings: &Text) {
    if let Some((position, meaning)) = settings::meaning_of_option(&settings.content) {
        eprintln!("{}:{}: {meaning}", settings.path, line_of(&settings.content, position));
    }
}

/// A file that cannot be understood stays as it is and does not stop the others.
fn fix(text: &Text, project: &Project, mode: Mode, totals: &mut Totals) -> Result<(), String> {
    let Text { path, language, content } = text;
    let changes = match convert::convert(content, *language, project) {
        Ok(changes) => changes,
        Err(_) if !facts::mentions_fact(content) => return Ok(()),
        Err(reason) => {
            eprintln!("{path}: left as it is, because {reason}");
            totals.failures += 1;
            return Ok(());
        }
    };
    for doubt in &changes.doubts {
        eprintln!("{path}:{}: look at {}, because {}", line_of(content, doubt.position), doubt.name, doubt.reason);
    }
    totals.doubts += changes.doubts.len();
    if changes.edits.is_empty() {
        return Ok(());
    }
    totals.changes += changes.edits.len();
    totals.files += 1;
    let fixed = source::apply(content, &changes.edits);
    match mode {
        Mode::Show | Mode::Check => print(&changed_lines(path, content, &fixed, mode)),
        Mode::Write => files::write(Path::new(path), &fixed),
    }
}

/// A change never adds or removes lines, so the old ones and the new ones go in pairs.
fn changed_lines(path: &str, old: &str, new: &str, mode: Mode) -> String {
    let pairs = old.lines().zip(new.lines()).enumerate().filter(|(_, (old, new))| old != new);
    let describe = |(index, (old, new)): (usize, (&str, &str))| match mode {
        Mode::Check => format!("{path}:{}: {}\n", index + 1, old.trim()),
        Mode::Show | Mode::Write => format!("{path}:{}\n- {}\n+ {}\n", index + 1, old.trim(), new.trim()),
    };
    pairs.map(describe).collect()
}

fn report(totals: &Totals, mode: Mode) {
    let action = if mode == Mode::Write { "changed" } else { "to change" };
    let Totals { changes, files, doubts, failures } = totals;
    eprintln!("{changes} facts {action} in {files} files, {doubts} to look at, {failures} files not understood");
    if mode == Mode::Show && *changes > 0 {
        eprintln!("Nothing is written yet: use --write for that");
    }
}

/// `fixfacts | head -1` closes the pipe early, and that is not a failure.
fn print(text: &str) -> Result<(), String> {
    let mut output = io::stdout();
    match output.write_all(text.as_bytes()).and_then(|()| output.flush()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => std::process::exit(0),
        written => written.map_err(|error| error.to_string()),
    }
}
