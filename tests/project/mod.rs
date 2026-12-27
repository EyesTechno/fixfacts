//! A folder with an Ansible project, and what the program does with it.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const GITHUB: &str = "GITHUB_ACTIONS";

pub struct Project(PathBuf);

impl Project {
    /// The name has to be different in each test, because they run at the same time.
    pub fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("fixfacts-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    pub fn write(&self, path: &str, text: &str) {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    /// As in the computer of a person, also when GitHub runs the tests.
    pub fn run(&self, arguments: &[&str]) -> Output {
        self.command(arguments).env_remove(GITHUB).output().unwrap()
    }

    /// The command as it runs in GitHub Actions.
    pub fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fixfacts"));
        command.args(arguments).current_dir(&self.0).env(GITHUB, "true");
        command
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        // A folder that stays in the temporary one does no harm.
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn error_of(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}
