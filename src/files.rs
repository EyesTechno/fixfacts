//! Finds the files of an Ansible project, and writes them.

use crate::convert::Language;
use crate::inventory::is_inventory;
use crate::settings;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub struct File {
    pub path: PathBuf,
    /// `None` if only the content can say it.
    language: Option<Language>,
    /// Whether the person gave this path, and not a folder.
    is_asked: bool,
}

impl File {
    /// `None` if Ansible does not read this file.
    pub fn language(&self, content: &str) -> Option<Language> {
        let by_content = || is_inventory(content).then_some(Language::Inventory);
        let for_asked = || self.is_asked.then_some(Language::Template);
        self.language.or_else(by_content).or_else(for_asked)
    }
}

const TEMPLATE_FOLDER: &str = "templates";
const VARIABLE_FOLDERS: [&str; 2] = ["group_vars", "host_vars"];
const GITHUB_FOLDER: &str = ".github";
const ACTION_FOLDERS: [&str; 2] = ["workflows", "actions"];
/// Folders of git and of installed packages.
const SKIPPED_FOLDERS: [&str; 7] = [".git", ".ansible", ".cache", ".tox", ".venv", "venv", "node_modules"];

/// The files that Ansible can read as Jinja. A path that is a file is always one of them.
pub fn find(paths: &[PathBuf]) -> Result<Vec<File>, String> {
    let mut files = Vec::new();
    for path in paths {
        let kind = fs::metadata(path).map_err(|error| describe(path, &error))?;
        if kind.is_dir() {
            add_folder(path, &mut files)?;
        } else {
            files.push(File { path: path.clone(), language: language_of(path), is_asked: true });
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
            let language = language_of(&path);
            if language.is_some() || can_be_inventory(&path) {
                files.push(File { path, language, is_asked: false });
            }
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
        Some("yml" | "yaml") if is_of_github_actions(folder) => Some(Language::Workflow),
        Some("yml" | "yaml") => Some(Language::Yaml),
        _ if path.file_name().is_some_and(|name| name == settings::FILE_NAME) => Some(Language::Settings),
        Some("py") => Some(Language::Python),
        Some("md" | "txt" | "sh") => None,
        _ if is_in(&VARIABLE_FOLDERS) => Some(Language::Yaml),
        _ => None,
    }
}

fn is_of_github_actions(folder: &Path) -> bool {
    let parts: Vec<_> = folder.iter().collect();
    parts.windows(2).any(|pair| pair[0] == GITHUB_FOLDER && ACTION_FOLDERS.iter().any(|name| pair[1] == *name))
}

/// `hosts`, `production` or `inventory.ini`.
fn can_be_inventory(path: &Path) -> bool {
    path.extension().map_or(true, |extension| extension == "ini")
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
