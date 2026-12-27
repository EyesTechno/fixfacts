//! The paths that a text of a YAML file mentions, as in `include_tasks: ../common/{{ name }}.yml`.

/// Stands for the `{{ }}` of a path, whose value is not known.
const UNKNOWN: char = '\0';
const SEPARATORS: [char; 13] = [' ', '\t', '\n', '\r', '\'', '"', '`', '=', ',', ';', ':', '(', ')'];
const ENDINGS_OF_LIST: [char; 4] = ['[', ']', '|', '~'];

#[derive(Debug, PartialEq)]
pub struct Place {
    /// Without the part that is not known: `../common/` in the example.
    path: String,
    /// It starts with a value that is not known, such as `{{ playbook_dir }}`.
    has_unknown_folder: bool,
    /// The rest is not known, so it can be anything that is in the folder.
    pub is_start: bool,
}

impl Place {
    fn new(word: &str) -> Option<Self> {
        let rest = word.trim_start_matches(UNKNOWN);
        let has_unknown_folder = rest.len() < word.len();
        let is_absolute = word.starts_with('/');
        let is_path = rest.contains('/') || (rest == ".." && !has_unknown_folder);
        if is_absolute || !is_path || (has_unknown_folder && !rest.starts_with('/')) {
            return None;
        }
        let known = rest.find([UNKNOWN, '*']).map(|end| &rest[..end]);
        let path = known.map_or(rest, |known| &known[..known.rfind('/').map_or(0, |slash| slash + 1)]);
        let path = path.trim_matches('/').to_string();
        (known.is_none() || !path.is_empty()).then_some(Self { path, has_unknown_folder, is_start: known.is_some() })
    }

    /// The path in the project if it is written from this folder. `None` if it goes out of the project.
    pub fn seen_from(&self, folder: &str) -> Option<String> {
        let mut parts: Vec<_> = folder.split('/').filter(|part| !part.is_empty()).collect();
        for part in self.path.split('/') {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop()?),
                name => parts.push(name),
            }
        }
        Some(parts.join("/"))
    }

    /// `web/vars/main.yml` for `{{ folder }}/web/vars/main.yml`. Only a name, such as `main.yml`, says too little.
    pub fn known_end(&self) -> Option<&str> {
        let is_known = self.has_unknown_folder && !self.is_start && !self.path.contains("..");
        (is_known && self.path.contains('/')).then_some(self.path.as_str())
    }
}

pub fn places_in(text: &str) -> Vec<Place> {
    let mut outside = String::new();
    let mut places = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        let (expression, next) = after.split_once("}}").unwrap_or((after, ""));
        places.extend(words(expression).filter_map(Place::new));
        outside.push_str(before);
        outside.push(UNKNOWN);
        rest = next;
    }
    outside.push_str(rest);
    places.extend(words(&outside).filter_map(Place::new));
    places
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter| SEPARATORS.contains(&letter) || ENDINGS_OF_LIST.contains(&letter))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The places of a text in `molecule/default/converge.yml`, with `*` if the rest is not known.
    fn seen(text: &str) -> Vec<String> {
        let place_name = |place: Place| {
            let path = place.seen_from("molecule/default").unwrap_or("outside".to_string());
            format!("{path}{}", if place.is_start { "*" } else { "" })
        };
        places_in(text).into_iter().map(place_name).collect()
    }

    #[test]
    fn a_path_is_seen_from_the_folder_of_its_file() {
        assert_eq!(seen("../common/verify.yml"), ["molecule/common/verify.yml"]);
        assert_eq!(seen("{{ playbook_dir }}/../../roles/web"), ["roles/web"]);
        assert_eq!(seen("../.."), [""]);
        assert_eq!(seen("../../../other"), ["outside"]);
        assert_eq!(seen("ansible-playbook -i a/hosts ../../site.yml"), ["molecule/default/a/hosts", "site.yml"]);
        assert_eq!(seen("{{ lookup('file', '../a.txt') }}"), ["molecule/a.txt"]);
    }

    #[test]
    fn a_path_can_be_known_only_until_a_folder() {
        assert_eq!(seen("../../roles/{{ name }}/tasks/main.yml"), ["roles*"]);
        assert_eq!(seen("../../roles/web/vars/{{ system }}.yml"), ["roles/web/vars*"]);
    }

    #[test]
    fn a_text_without_paths_has_no_places() {
        for text in ["Install nginx", "main.yml", "/etc/hosts", "https://example.com/a", "{{ a }}/{{ b }}", "{{ a }}"] {
            assert_eq!(seen(text), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn the_end_of_a_path_can_be_all_that_is_known() {
        let end = |text| places_in(text).remove(0).known_end().map(str::to_string);
        assert_eq!(end("{{ folder }}/web/vars/main.yml").as_deref(), Some("web/vars/main.yml"));
        assert_eq!(end("{{ folder }}/main.yml"), None);
        assert_eq!(end("web/vars/main.yml"), None);
    }
}
