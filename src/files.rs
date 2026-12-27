//! Finds the files of an Ansible project, and writes them.

use crate::convert::Language;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub struct File {
    pub path: PathBuf,
    pub language: Language,
}

const TEMPLATE_FOLDER: &str = "templates";
const VARIABLE_FOLDERS: [&str; 2] = ["group_vars", "host_vars"];
/// Folders of git and of installed packages.
const SKIPPED_FOLDERS: [&str; 7] = [".git", ".ansible", ".cache", ".tox", ".venv", "venv", "node_modules"];

/// The files that Ansible reads as Jinja. A path that is a file is always one of them.
pub fn find(paths: &[PathBuf]) -> Result<Vec<File>, String> {
    let mut files = Vec::new();
    for path in paths {
        let kind = fs::metadata(path).map_err(|error| describe(path, &error))?;
        if kind.is_dir() {
            add_folder(path, &mut files)?;
        } else {
            files.push(File { path: path.clone(), language: language_of(path).unwrap_or(Language::Template) });
        }
    }
    files.sort_by(|one, other| one.path.cmp(&other.path));
    files.dedup_by(|one, other| one.path == other.path);
    Ok(files)
}

/// Links are not followed, because they can go out of the project.
fn add_folder(folder: &Path, files: &mut Vec<File>) -> Result<(), String> {
    for entry in fs::read_dir(folder).map_err(|error| describe(folder, &error))? {
        let entry = entry.map_err(|error| describe(folder, &error))?;
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| describe(&path, &error))?;
        if kind.is_dir() && !is_skipped(&entry.file_name()) {
            add_folder(&path, files)?;
        } else if kind.is_file() {
            files.extend(language_of(&path).map(|language| File { path, language }));
        }
    }
    Ok(())
}

fn is_skipped(folder: &OsStr) -> bool {
    SKIPPED_FOLDERS.iter().any(|skipped| folder == *skipped)
}

/// All that is in `templates` is a template, also a `.yml`. The variables of a host or group are YAML, also in a
/// file with only its name, such as `host_vars/web.example.com`.
fn language_of(path: &Path) -> Option<Language> {
    let folder = path.parent().unwrap_or(path);
    let is_in = |names: &[&str]| folder.components().any(|part| names.iter().any(|name| part.as_os_str() == *name));
    match path.extension().and_then(OsStr::to_str) {
        Some("j2" | "jinja" | "jinja2") => Some(Language::Template),
        _ if is_in(&[TEMPLATE_FOLDER]) => Some(Language::Template),
        Some("yml" | "yaml") => Some(Language::Yaml),
        Some("md" | "txt" | "py" | "sh") => None,
        _ if is_in(&VARIABLE_FOLDERS) => Some(Language::Yaml),
        _ => None,
    }
}

/// `None` if it is not a text, such as a picture in `templates`.
pub fn read(path: &Path) -> Result<Option<String>, String> {
    let bytes = fs::read(path).map_err(|error| describe(path, &error))?;
    Ok(String::from_utf8(bytes).ok())
}

/// Writes a copy and puts it in the place of the file, so that a full disk cannot leave half a file.
pub fn write(path: &Path, text: &str) -> Result<(), String> {
    let target = fs::canonicalize(path).map_err(|error| describe(path, &error))?;
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".fixfacts-{}", std::process::id()));
    let copy = target.with_file_name(name);
    let written = fs::metadata(&target).and_then(|original| {
        fs::write(&copy, text)?;
        fs::set_permissions(&copy, original.permissions())?;
        fs::rename(&copy, &target)
    });
    written.map_err(|error| {
        // The copy may not exist, and the first error is the one that matters.
        let _ = fs::remove_file(&copy);
        describe(path, &error)
    })
}

fn describe(path: &Path, error: &io::Error) -> String {
    format!("{}: {error}", path.display())
}
