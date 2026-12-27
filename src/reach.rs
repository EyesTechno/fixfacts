//! Where the value that a test gives to a name can arrive: to what the test runs, and not to the roles that it
//! never mentions. A value of any other file can arrive everywhere, and also the one of a test, when in doubt.

use crate::assignments::short_name;
use crate::convert::Language;
use crate::references::{places_in, Place};
use crate::units::{portable, project_folder, unit_of, Kind, Unit};
use crate::yaml::{self, Scalar};
use crate::Text;
use std::collections::{BTreeMap, BTreeSet};

const OWNERS_OF_ROLES: [&str; 2] = ["roles", "dependencies"];
const MODULES_WITH_ROLE: [&str; 2] = ["include_role", "import_role"];
/// `import_role: name=web`, in one line.
const NAME_ARGUMENT: &str = "name=";
const MODULES_WITH_FILE: [&str; 4] = ["include_tasks", "import_tasks", "include", IMPORT_PLAYBOOK];
const IMPORT_PLAYBOOK: &str = "import_playbook";
/// Only a play has one of these.
const KEYS_OF_PLAY: [&str; 2] = ["hosts", IMPORT_PLAYBOOK];
/// Where Ansible looks for roles, which does not mean that it runs all of them.
const SEARCH_PATHS: [&str; 2] = ["roles_path", "collections_path"];
/// If the project itself is a role, its tests may call it by a name that no folder has.
const FOLDERS_OF_ROLE: [&str; 2] = ["tasks/", "meta/"];
/// The configuration of Molecule can be here. Other hidden files are of CI and other tools, which run each test in
/// a command of its own.
const HIDDEN_FOLDER_OF_MOLECULE: &str = ".config";

#[derive(Default)]
pub struct Reach {
    /// The folder that has all the files. Every other path here starts in it.
    project_folder: String,
    units: Vec<Unit>,
    /// The unit of each file, by its path in the project.
    unit_of_file: BTreeMap<String, usize>,
    /// What each unit runs or reads.
    mentions: Vec<Mentions>,
    /// The files of tests that only their test reads.
    enclosed: BTreeSet<String>,
}

/// The parts of the project where a value can arrive.
#[derive(Debug, Clone, PartialEq)]
pub enum Arrival {
    Everywhere,
    Units(BTreeSet<usize>),
}

#[derive(Default)]
struct Mentions {
    units: BTreeSet<usize>,
    /// It runs something whose name is only known when it runs.
    has_unknown: bool,
}

impl Reach {
    pub fn new(texts: &[Text]) -> Self {
        let paths: Vec<_> = texts.iter().map(|text| portable(&text.path)).collect();
        let project_folder = project_folder(paths.iter().map(String::as_str));
        let mut reach = Self { project_folder, ..Self::default() };
        texts.iter().for_each(|text| reach.add_unit(text));
        for text in texts.iter().filter(|text| text.language == Language::Yaml) {
            let path = reach.path_in_project(&text.path);
            if !is_of_other_tool(&path) {
                reach.add_mentions(&path, &text.content);
            }
        }
        reach
    }

    /// Where the values of a file can arrive: to all that is with it in a run, which can start in any part.
    pub fn of_values_in(&self, path: &str) -> Arrival {
        let path = self.path_in_project(path);
        if !self.enclosed.contains(&path) {
            return Arrival::Everywhere;
        }
        let source = self.unit_of_file[&path];
        let mut units = BTreeSet::new();
        for (start, unit) in self.units.iter().enumerate() {
            let run = self.run_from(start);
            if !run.contains(&source) {
                continue;
            }
            let has_unknown = run.iter().any(|&unit| self.mentions[unit].has_unknown);
            if has_unknown || !unit.is_test() {
                return Arrival::Everywhere;
            }
            units.extend(run);
        }
        // A scenario of Molecule is there to run something, so here it was not found.
        let is_only_test = units.iter().all(|&unit| self.units[unit].is_test());
        if is_only_test && self.units[source].is_of_molecule() {
            return Arrival::Everywhere;
        }
        Arrival::Units(units)
    }

    pub fn arrives(&self, arrival: &Arrival, reader: &str) -> bool {
        match arrival {
            Arrival::Everywhere => true,
            Arrival::Units(units) => units.contains(&self.unit_of_file[&self.path_in_project(reader)]),
        }
    }

    pub fn is_test(&self, path: &str) -> bool {
        self.units[self.unit_of_file[&self.path_in_project(path)]].is_test()
    }

    fn path_in_project(&self, path: &str) -> String {
        let path = portable(path);
        path.strip_prefix(&self.project_folder).unwrap_or(&path).trim_start_matches('/').to_string()
    }

    /// All that `start` runs or reads, and what that runs.
    fn run_from(&self, start: usize) -> BTreeSet<usize> {
        let mut run = BTreeSet::from([start]);
        let mut pending = vec![start];
        while let Some(unit) = pending.pop() {
            let new = self.mentions[unit].units.iter().filter(|unit| run.insert(**unit));
            pending.extend(new);
        }
        run
    }

    fn add_unit(&mut self, text: &Text) {
        let path = self.path_in_project(&text.path);
        let unit = unit_of(&path);
        if is_enclosed(&unit, text) {
            self.enclosed.insert(path.clone());
        }
        let has_playbooks = matches!(unit.kind, Kind::Scenario | Kind::Tests);
        let folder = self.index_of(unit);
        let is_playbook = has_playbooks && text.language == Language::Yaml && has_plays(&text.content);
        let index = if is_playbook {
            // Each playbook runs alone, with the variables and tasks that are next to it.
            let playbook = self.index_of(Unit { folder: path.clone(), kind: Kind::Playbook });
            self.mentions[playbook].units.insert(folder);
            playbook
        } else {
            folder
        };
        self.unit_of_file.insert(path, index);
    }

    fn index_of(&mut self, unit: Unit) -> usize {
        self.units.iter().position(|other| *other == unit).unwrap_or_else(|| {
            self.units.push(unit);
            self.mentions.push(Mentions::default());
            self.units.len() - 1
        })
    }

    fn add_mentions(&mut self, path: &str, text: &str) {
        let unit = self.unit_of_file[path];
        let Ok(scalars) = yaml::scalars(text) else {
            self.mentions[unit].has_unknown = true;
            return;
        };
        for scalar in scalars.iter().filter(|scalar| !scalar.is_key && !is_search_path(scalar)) {
            let value = &text[scalar.range.clone()];
            let places = match short_name(&scalar.key) {
                IMPORT_PLAYBOOK => places_in(&format!("./{value}")),
                _ => places_in(value),
            };
            self.mentions[unit].has_unknown |= has_unknown_file(scalar, value);
            let mentioned = self.units_at(places, path);
            match role_in(scalar, value) {
                Some(role) if mentioned.is_empty() => self.add_role(unit, role),
                _ => self.mentions[unit].units.extend(mentioned),
            }
        }
    }

    fn add_role(&mut self, unit: usize, role: &str) {
        let name = role.rsplit(['/', '.']).next().unwrap_or(role).trim();
        if name.contains("}}") {
            self.mentions[unit].has_unknown = true;
            return;
        }
        let named: Vec<_> = (0..self.units.len()).filter(|&index| self.units[index].is_role_called(name)).collect();
        let is_in_tests = self.units[unit].is_test();
        let is_only_in_tests = named.iter().all(|&index| self.units[index].is_test());
        // The project does not use the role of a test if it has another one with that name.
        let usable = |index: &usize| is_in_tests || is_only_in_tests || !self.units[*index].is_test();
        let project = if named.is_empty() { self.project_as_role() } else { None };
        self.mentions[unit].units.extend(named.into_iter().filter(usable).chain(project));
    }

    fn project_as_role(&self) -> Option<usize> {
        let is_role_file = |path: &str| FOLDERS_OF_ROLE.iter().any(|folder| path.contains(folder));
        let is_project = |unit: usize| self.units[unit].kind == Kind::Project;
        let mut files = self.unit_of_file.iter().map(|(path, &unit)| (path, unit));
        files.find(|(path, unit)| is_project(*unit) && is_role_file(path)).map(|(_, unit)| unit)
    }

    /// The parts of the project in the places that a file mentions.
    fn units_at(&self, places: Vec<Place>, file: &str) -> BTreeSet<usize> {
        let folder_of_file = file.rsplit_once('/').map_or("", |(folder, _)| folder);
        let folder_of_unit = unit_of(file).folder;
        let mut found = BTreeSet::new();
        for place in places {
            let from = |folder: &str| place.seen_from(folder).map(|path| self.units_in(&path, place.is_start));
            let folders = [folder_of_file, folder_of_unit.as_str(), ""];
            let nearest = folders.into_iter().filter_map(from).find(|units| !units.is_empty());
            found.extend(nearest.unwrap_or_else(|| self.units_that_end_with(&place)));
        }
        found
    }

    /// The part with this file or folder. If it is a folder with several parts, all of them.
    fn units_in(&self, path: &str, is_start: bool) -> BTreeSet<usize> {
        let is_there =
            |file: &str| file.strip_prefix(path).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
        let files = self.unit_of_file.iter().filter(|(file, _)| path.is_empty() || is_there(file));
        let units: BTreeSet<_> = files.map(|(_, &unit)| unit).collect();
        let is_whole_project = path.is_empty() && !is_start;
        let is_place_of_tests = unit_of(&format!("{path}/file")).is_test();
        let is_meant = |unit: &Unit| match is_whole_project {
            true => unit.kind == Kind::Project,
            false => is_place_of_tests || !unit.is_test(),
        };
        units.into_iter().filter(|&unit| is_meant(&self.units[unit])).collect()
    }

    /// For `{{ folder }}/web/vars/main.yml`, where only the end is known.
    fn units_that_end_with(&self, place: &Place) -> BTreeSet<usize> {
        let Some(end) = place.known_end() else { return BTreeSet::new() };
        let has_end = |file: &str| file == end || file.ends_with(&format!("/{end}"));
        self.unit_of_file.iter().filter(|(file, _)| has_end(file)).map(|(_, &unit)| unit).collect()
    }
}

/// `.travis.yml` or `.github/workflows/test.yml`.
fn is_of_other_tool(path: &str) -> bool {
    path.split('/').any(|part| part.starts_with('.') && part != ".." && part != HIDDEN_FOLDER_OF_MOLECULE)
}

fn is_search_path(scalar: &Scalar) -> bool {
    let key = scalar.key.to_lowercase();
    SEARCH_PATHS.iter().any(|name| key.contains(name))
}

/// Whether this includes a file whose name is all in a variable.
fn has_unknown_file(scalar: &Scalar, value: &str) -> bool {
    let is_file = MODULES_WITH_FILE.contains(&short_name(&scalar.key))
        || (scalar.key == "file" && MODULES_WITH_FILE.contains(&short_name(&scalar.parent)));
    is_file && value.starts_with("{{") && value.ends_with("}}")
}

/// The name of the role that this text asks for.
fn role_in<'a>(scalar: &Scalar, value: &'a str) -> Option<&'a str> {
    let (key, parent) = (short_name(&scalar.key), short_name(&scalar.parent));
    if MODULES_WITH_ROLE.contains(&key) {
        return value.split_whitespace().find_map(|argument| argument.strip_prefix(NAME_ARGUMENT));
    }
    let is_in_list = OWNERS_OF_ROLES.contains(&key);
    let is_named = key == "name" && (OWNERS_OF_ROLES.contains(&parent) || MODULES_WITH_ROLE.contains(&parent));
    (is_in_list || is_named || key == "role").then_some(value)
}

/// Whether only the test itself reads the file. An inventory or a file with variables can also be for a command
/// that is not in the project, as in `ansible-playbook -i tests/inventory site.yml`.
fn is_enclosed(unit: &Unit, text: &Text) -> bool {
    match unit.kind {
        Kind::Project | Kind::Role => false,
        Kind::TestRole | Kind::Scenario | Kind::Playbook => true,
        Kind::Tests => match text.language {
            Language::Yaml => is_list(&text.content),
            Language::Template => true,
            Language::Workflow | Language::Inventory | Language::Settings | Language::Python => false,
        },
    }
}

/// Whether a YAML file has plays or tasks, and not variables.
fn is_list(text: &str) -> bool {
    let mut lines = text.lines().filter(|line| !line.trim().is_empty() && !line.starts_with(['#', '%']));
    lines.find(|line| !line.starts_with("---")).is_some_and(|line| line.trim_start().starts_with("- "))
}

fn has_plays(text: &str) -> bool {
    let is_key_of_play = |scalar: &Scalar| {
        scalar.is_key && scalar.key.is_empty() && KEYS_OF_PLAY.contains(&short_name(&text[scalar.range.clone()]))
    };
    is_list(text) && yaml::scalars(text).is_ok_and(|scalars| scalars.iter().any(is_key_of_play))
}
