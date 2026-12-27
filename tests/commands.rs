//! The options, and which files the program looks at.

mod project;

use project::{error_of, Project};
use std::process::Output;

const OLD: &str = "- debug:\n    msg: \"{{ ansible_fqdn }}\"\n";
const NEW: &str = "- debug:\n    msg: \"{{ ansible_facts['fqdn'] }}\"\n";

fn output_of(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn it_shows_the_changes_and_writes_nothing() {
    let project = Project::new("show");
    project.write("site.yml", OLD);
    let output = project.run(&["site.yml"]);
    let shown = "site.yml:2\n- msg: \"{{ ansible_fqdn }}\"\n+ msg: \"{{ ansible_facts['fqdn'] }}\"\n";
    assert_eq!(output_of(&output), shown);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(project.read("site.yml"), OLD);
}

#[test]
fn check_fails_until_the_changes_are_made() {
    let project = Project::new("check");
    project.write("site.yml", OLD);
    let output = project.run(&["--check", "site.yml"]);
    assert_eq!(output_of(&output), "site.yml:2: msg: \"{{ ansible_fqdn }}\"\n");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(project.read("site.yml"), OLD);
    project.run(&["--write"]);
    assert_eq!(project.run(&["--check"]).status.code(), Some(0));
}

#[test]
fn a_second_run_changes_nothing() {
    let project = Project::new("second");
    project.write("site.yml", OLD);
    project.run(&["--write"]);
    assert_eq!(project.read("site.yml"), NEW);
    project.run(&["--write"]);
    assert_eq!(project.read("site.yml"), NEW);
}

#[test]
fn it_looks_at_yaml_and_templates_and_not_at_the_rest() {
    let project = Project::new("which");
    let template = "{{ ansible_fqdn }}\n";
    for path in ["a.yaml", "b.j2", "roles/web/templates/motd", "README.md", ".tox/c.j2", "venv/d.j2"] {
        project.write(path, if path == "a.yaml" { OLD } else { template });
    }
    project.run(&["--write"]);
    assert_eq!(project.read("a.yaml"), NEW);
    for path in ["b.j2", "roles/web/templates/motd"] {
        assert_eq!(project.read(path), "{{ ansible_facts['fqdn'] }}\n", "{path}");
    }
    for path in ["README.md", ".tox/c.j2", "venv/d.j2"] {
        assert_eq!(project.read(path), template, "{path}");
    }
}

#[test]
fn windows_line_endings_stay() {
    let project = Project::new("crlf");
    project.write("site.yml", &OLD.replace('\n', "\r\n"));
    project.run(&["--write"]);
    assert_eq!(project.read("site.yml"), NEW.replace('\n', "\r\n"));
}

#[test]
fn a_file_that_is_not_yaml_does_not_stop_the_others() {
    let project = Project::new("broken");
    let broken = "a: 'never closed {{ ansible_fqdn }}\n";
    project.write("broken.yml", broken);
    project.write("site.yml", OLD);
    let output = project.run(&["--write"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("broken.yml: left as it is"), "{}", error_of(&output));
    assert_eq!(project.read("broken.yml"), broken);
    assert_eq!(project.read("site.yml"), NEW);
}

#[test]
fn it_explains_the_option_of_ansible_and_leaves_it() {
    for (value, meaning) in [("True", "keeps the old names"), ("False", "already turns the old names off")] {
        let project = Project::new(&format!("option_{value}"));
        let settings = format!("[defaults]\ninject_facts_as_vars = {value}\n");
        project.write("ansible.cfg", &settings);
        let output = project.run(&["--write"]);
        let expected = format!("ansible.cfg:2: inject_facts_as_vars = {value} {meaning}");
        assert!(error_of(&output).contains(&expected), "{}", error_of(&output));
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(project.read("ansible.cfg"), settings);
    }
}

#[test]
fn a_place_to_look_at_is_in_the_summary_and_does_not_fail() {
    let project = Project::new("doubt");
    project.write("site.yml", "- set_fact:\n    ansible_domain: a\n- debug:\n    msg: \"{{ ansible_domain }}\"\n");
    let output = project.run(&["--check"]);
    let summary = "Nothing to change\n1 place to look at, left as before: ansible_domain (1)\n";
    assert!(error_of(&output).ends_with(summary), "{}", error_of(&output));
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn check_writes_annotations_only_in_github() {
    let project = Project::new("annotations");
    project.write("site.yml", OLD);
    project.write("motd.j2", "{% set ansible_domain = 1 %}\n{{ ansible_domain }}\n{{ vars['ansible_' + x] }}\n");
    let said = error_of(&project.command(&["--check"]).output().unwrap());
    let change = "::error file=site.yml,line=2::change it to: msg: \"{{ ansible_facts['fqdn'] }}\"\n";
    for annotation in [change, "::warning file=motd.j2,line=3::look at ansible_, because "] {
        assert!(said.contains(annotation), "{said}");
    }
    assert!(!error_of(&project.run(&["--check"])).contains("::"));
}

#[test]
fn a_path_that_does_not_exist_is_an_error() {
    let output = Project::new("missing").run(&["nothing.yml"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(error_of(&output).contains("nothing.yml"));
}
