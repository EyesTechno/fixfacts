//! What all the files of the project say about a name: whether it is a fact or a variable.

use crate::assignments::{assigned_names, gathered_facts};
use crate::convert::{line_of, Language};
use crate::facts::is_short_fact;
use crate::reach::{Arrival, Reach};
use crate::Text;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::Path;

pub struct Project {
    reach: Reach,
    /// The names that have a value of the project, and the places where they get it.
    places: BTreeMap<String, Vec<Place>>,
    /// The facts without prefix that a task gathers, and until where.
    gathered: BTreeMap<String, Vec<Arrival>>,
}

struct Place {
    /// `site.yml:4`
    name: String,
    is_in_test: bool,
    arrival: Arrival,
}

/// The project as one of its files sees it.
#[derive(Clone, Copy)]
pub struct View<'a> {
    project: &'a Project,
    reader: &'a str,
}

#[derive(Debug, PartialEq)]
pub enum Meaning {
    Fact,
    Variable,
    /// With the reason.
    NotSure(String),
}

/// The start of the names of the files of Docker Compose, where `services` is not a variable of Ansible.
const COMPOSE_FILES: [&str; 2] = ["docker-compose", "compose."];
/// The same for the files and folders of CI, which can also have `packages: write`.
const CI_FILES: [&str; 5] = [".github", ".gitlab-ci", ".travis", ".drone", ".woodpecker"];

impl Project {
    pub fn new(texts: &[Text]) -> Self {
        let mut project = Self { reach: Reach::new(texts), places: BTreeMap::new(), gathered: BTreeMap::new() };
        texts.iter().for_each(|text| project.add_file(text));
        project
    }

    fn add_file(&mut self, Text { path, language, content }: &Text) {
        let is_of_other_tool = is_of_other_tool(path);
        let mut names = assigned_names(content, *language);
        names.retain(|(name, _)| !(is_of_other_tool && is_short_fact(name)));
        let gathered = if *language == Language::Yaml { gathered_facts(content) } else { Vec::new() };
        if names.is_empty() && gathered.is_empty() {
            return;
        }
        let arrival = self.reach.of_values_in(path);
        let is_in_test = self.reach.is_test(path);
        for (name, position) in names {
            let place =
                Place { name: format!("{path}:{}", line_of(content, position)), is_in_test, arrival: arrival.clone() };
            self.places.entry(name).or_default().push(place);
        }
        for name in gathered {
            self.gathered.entry(name).or_default().push(arrival.clone());
        }
    }

    pub fn seen_from<'a>(&'a self, reader: &'a str) -> View<'a> {
        View { project: self, reader }
    }
}

fn is_of_other_tool(path: &str) -> bool {
    let starts_with = |part: &OsStr, starts: &[&str]| {
        let part = part.to_string_lossy();
        starts.iter().any(|start| part.starts_with(start))
    };
    let path = Path::new(path);
    let is_compose = path.file_name().is_some_and(|name| starts_with(name, &COMPOSE_FILES));
    is_compose || path.iter().any(|part| starts_with(part, &CI_FILES))
}

impl<'a> View<'a> {
    pub fn meaning_of(self, name: &str) -> Meaning {
        let gathered = self.project.gathered.get(name);
        let is_gathered =
            !is_short_fact(name) || gathered.is_some_and(|arrivals| arrivals.iter().any(|arrival| self.gets(arrival)));
        let places = self.project.places.get(name).map_or(&[][..], Vec::as_slice);
        match self.first_of(places) {
            Some(place) if is_gathered => Meaning::NotSure(self.reason(place)),
            Some(_) => Meaning::Variable,
            None if is_gathered => Meaning::Fact,
            None => Meaning::NotSure("no task in these files gathers it or gives it a value".to_string()),
        }
    }

    /// The first name with a value of the project that is like that, and why it matters here.
    pub fn find_assigned(self, is_wanted: impl Fn(&str) -> bool) -> Option<String> {
        let mut names = self.project.places.iter().filter(|(name, _)| is_wanted(name));
        names.find_map(|(name, places)| {
            self.first_of(places).map(|place| format!("{} gives a value to {name}", place.name))
        })
    }

    /// A place out of the tests says more than one in them.
    fn first_of(self, places: &'a [Place]) -> Option<&'a Place> {
        let here = || places.iter().filter(|place| self.gets(&place.arrival));
        here().find(|place| !place.is_in_test).or_else(|| here().next())
    }

    fn gets(self, arrival: &Arrival) -> bool {
        self.project.reach.arrives(arrival, self.reader)
    }

    fn reason(self, place: &Place) -> String {
        let is_only_for_test = place.is_in_test && !self.project.reach.is_test(self.reader);
        let end = if is_only_for_test { " in a test that can run this" } else { "" };
        format!("{} gives it a value{end}", place.name)
    }
}
