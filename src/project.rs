//! What all the files of the project say about a name: whether it is a fact or a variable.

use crate::assignments::{assigned_names, gathered_facts};
use crate::convert::{line_of, Language};
use crate::facts::is_short_fact;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default)]
pub struct Project {
    /// The names that have a value of the project, and the first place where they get it.
    places: BTreeMap<String, String>,
    /// The facts without prefix that a task gathers.
    gathered: BTreeSet<String>,
}

#[derive(Debug, PartialEq)]
pub enum Meaning {
    Fact,
    Variable,
    /// With the reason.
    NotSure(String),
}

/// In the files of Docker Compose, `services` is not a variable of Ansible.
const COMPOSE_FILES: [&str; 2] = ["docker-compose", "compose."];

impl Project {
    pub fn add_file(&mut self, path: &str, text: &str, language: Language) {
        let file_name = Path::new(path).file_name().unwrap_or_default().to_string_lossy();
        let is_compose = COMPOSE_FILES.iter().any(|start| file_name.starts_with(start));
        for (name, position) in assigned_names(text, language) {
            if !(is_compose && is_short_fact(&name)) {
                self.places.entry(name).or_insert_with(|| format!("{path}:{}", line_of(text, position)));
            }
        }
        if language == Language::Yaml {
            self.gathered.extend(gathered_facts(text));
        }
    }

    pub fn meaning_of(&self, name: &str) -> Meaning {
        let is_gathered = !is_short_fact(name) || self.gathered.contains(name);
        match self.places.get(name) {
            Some(place) if is_gathered => Meaning::NotSure(format!("{place} gives it a value")),
            Some(_) => Meaning::Variable,
            None if is_gathered => Meaning::Fact,
            None => Meaning::NotSure("no task in these files gathers it or gives it a value".to_string()),
        }
    }

    /// The first name with a value of the project that is like that, and the place.
    pub fn find_assigned(&self, is_wanted: impl Fn(&str) -> bool) -> Option<(&str, &str)> {
        let mut places = self.places.iter().map(|(name, place)| (name.as_str(), place.as_str()));
        places.find(|(name, _)| is_wanted(name))
    }
}
