//! The parts of a project that Ansible runs as a whole: a role, a scenario of Molecule, a target of `ansible-test`
//! or a folder of tests. What is in none of them, such as the playbooks, is one more, with an empty name.

use std::path::{Component, Path};

const ROLES: &str = "roles";
const MOLECULE: &str = "molecule";
/// `tests/integration/targets/NAME` is a test of a collection.
const TARGETS: [&str; 2] = ["integration", "targets"];
const TEST_FOLDERS: [&str; 2] = ["tests", "test"];
/// The folders of a role. The role is the folder that has them.
const ROLE_FOLDERS: [&str; 7] = ["tasks", "handlers", "defaults", "vars", "meta", "templates", "files"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// The playbooks, the inventories and the rest. Also the role of a repository that is only one role.
    Project,
    Role,
    /// A role that only the tests have.
    TestRole,
    /// A scenario of Molecule or a target of `ansible-test`, which has all that it runs with.
    Scenario,
    /// Any other folder with tests.
    Tests,
    /// One playbook of a scenario or of a folder with tests. Its folder is the whole path.
    Playbook,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// `molecule/default` or `roles/web`, or the path of a playbook.
    pub folder: String,
    pub kind: Kind,
}

impl Unit {
    pub fn is_test(&self) -> bool {
        !matches!(self.kind, Kind::Project | Kind::Role)
    }

    pub fn is_of_molecule(&self) -> bool {
        self.kind == Kind::Scenario && self.folder.rsplit('/').nth(1) == Some(MOLECULE)
    }

    /// A target of `ansible-test` is also a role.
    pub fn is_role_called(&self, name: &str) -> bool {
        let is_role = matches!(self.kind, Kind::Role | Kind::TestRole | Kind::Scenario) && !self.is_of_molecule();
        is_role && self.folder.rsplit('/').next() == Some(name)
    }
}

/// The path of a file with `/` in all the systems, and without the `./` of the start.
pub fn portable(path: &str) -> String {
    let parts = Path::new(path).components().filter(|part| *part != Component::CurDir);
    parts.map(|part| part.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

/// The folder that has all the files. What is above it, as in `/home/me/test/project`, says nothing about them.
pub fn project_folder<'a>(files: impl Iterator<Item = &'a str>) -> String {
    let folder = files.map(parent).reduce(common_start).unwrap_or_default();
    let is_only_roles = folder.rsplit('/').next() == Some(ROLES);
    if is_only_roles { parent(folder) } else { folder }.to_string()
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn common_start<'a>(one: &'a str, other: &str) -> &'a str {
    let is_start =
        |folder: &str| other.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let mut folder = one;
    while !folder.is_empty() && !is_start(folder) {
        folder = parent(folder);
    }
    folder
}

/// The part of the project that has this file. The path is a portable one.
pub fn unit_of(path: &str) -> Unit {
    let mut folders: Vec<_> = path.split('/').collect();
    folders.pop();
    let mut unit = Unit { folder: String::new(), kind: Kind::Project };
    for start in 0..folders.len() {
        if let Some((kind, length)) = unit_that_starts(&folders, start, unit.is_test()) {
            unit = Unit { folder: folders[..start + length].join("/"), kind };
        }
    }
    unit
}

/// What `folders[start]` is, and how many folders the name of that part has from there.
fn unit_that_starts(folders: &[&str], start: usize, is_in_test: bool) -> Option<(Kind, usize)> {
    let is_name_of_role = start > 0 && folders[start - 1] == ROLES;
    // `tasks/test/main.yml` is not a test.
    let is_inside_role = folders[..start].iter().any(|folder| ROLE_FOLDERS.contains(folder));
    if is_name_of_role || is_inside_role {
        return None;
    }
    let has_name = folders.len() > start + 1;
    match folders[start] {
        ROLES if has_name => {
            let kind = if is_in_test { Kind::TestRole } else { Kind::Role };
            Some((kind, 2 + folders_before_role_folder(&folders[start + 2..]).unwrap_or(0)))
        }
        MOLECULE if has_name => Some((Kind::Scenario, 2)),
        // A file such as `molecule/prepare.yml`, which several scenarios can use.
        MOLECULE => Some((Kind::Tests, 1)),
        folder if folder == TARGETS[1] && has_name && start > 0 && folders[start - 1] == TARGETS[0] => {
            Some((Kind::Scenario, 2))
        }
        folder if TEST_FOLDERS.contains(&folder) => {
            let rest = &folders[start + 1..];
            Some((Kind::Tests, 1 + folders_before_role_folder(rest).unwrap_or(rest.len())))
        }
        _ => None,
    }
}

/// One in `group/web/tasks` after `roles/group`, where the role is `web`.
fn folders_before_role_folder(folders: &[&str]) -> Option<usize> {
    folders.iter().position(|folder| ROLE_FOLDERS.contains(folder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_file_is_in_a_part_of_the_project() {
        for (path, folder, kind) in [
            ("site.yml", "", Kind::Project),
            ("tasks/main.yml", "", Kind::Project),
            ("tasks/test/main.yml", "", Kind::Project),
            ("roles/requirements.yml", "", Kind::Project),
            ("roles/web/tasks/main.yml", "roles/web", Kind::Role),
            ("roles/vars/tasks/main.yml", "roles/vars", Kind::Role),
            ("roles/test/tasks/main.yml", "roles/test", Kind::Role),
            ("roles/group/web/tasks/main.yml", "roles/group/web", Kind::Role),
            ("roles/web/molecule/default/converge.yml", "roles/web/molecule/default", Kind::Scenario),
            ("molecule/default/tasks/a.yml", "molecule/default", Kind::Scenario),
            ("molecule/default/roles/web/tasks/a.yml", "molecule/default/roles/web", Kind::TestRole),
            ("molecule/prepare.yml", "molecule", Kind::Tests),
            ("tests/integration/targets/web/tasks/main.yml", "tests/integration/targets/web", Kind::Scenario),
            ("tests/test.yml", "tests", Kind::Tests),
            ("tests/tasks/a.yml", "tests", Kind::Tests),
            ("tests/web/site.yml", "tests/web", Kind::Tests),
            ("tests/roles/web/tasks/main.yml", "tests/roles/web", Kind::TestRole),
        ] {
            assert_eq!(unit_of(path), Unit { folder: folder.to_string(), kind }, "{path}");
        }
    }

    #[test]
    fn the_folder_of_the_project_has_all_the_files() {
        for (files, folder) in [
            (&["/home/test/a/site.yml", "/home/test/a/roles/web/tasks/main.yml"][..], "/home/test/a"),
            (&["roles/web/a.yml", "roles/webserver/a.yml"], ""),
            (&["group/web/a.yml", "group/webserver/a.yml"], "group"),
            (&["roles/web/a.yml", "site.yml"], ""),
            (&["roles/web/a.yml"], "roles/web"),
            (&[], ""),
        ] {
            assert_eq!(project_folder(files.iter().copied()), folder, "{files:?}");
        }
    }

    #[test]
    fn a_path_is_the_same_in_all_the_systems() {
        assert_eq!(portable("./roles/web"), "roles/web");
        #[cfg(windows)]
        assert_eq!(portable(".\\roles\\web"), "roles/web");
    }
}
