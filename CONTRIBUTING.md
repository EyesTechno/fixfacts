# Contributing

## A name that it changes wrongly, or that it misses

Open an issue with the lines of the file and its path in the project, such as `roles/web/tasks/main.yml`: the same name can be a fact in one place and a variable in another. If the project gives a value to that name somewhere, add that part too. Take out private names first.

## Run the checks

You need [Rust](https://rustup.rs) 1.80 or later. There are no dependencies, and the tests do not need Ansible.

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets -- --deny warnings
```

GitHub runs the same, on Linux, macOS and Windows.

## Where each thing is

| Question | Files |
| --- | --- |
| Which names are facts? | `src/facts.rs` |
| Where is the Jinja of a file? | `src/yaml.rs`, `src/inventory.rs`, `src/source.rs`, `src/jinja.rs` |
| Is this name a variable of the project? | `src/assignments.rs`, `src/scopes.rs`, `src/reach.rs`, `src/units.rs`, `src/references.rs`, `src/project.rs` |
| What does the new text say? | `src/convert.rs`, `src/rewrite.rs` |
| What does the person see? | `src/totals.rs`, `src/annotations.rs` |
| Which files are read? | `src/files.rs` |

`src/python.rs` finds the plugins that read facts by their old name. They are only reported.

## Make a change

1. Add a test that fails: `tests/facts.rs` for what a file becomes, `tests/commands.rs` for the options.
2. For a fact that is missing, add its name to the list in `src/facts.rs`, in alphabetical order, and say in the pull request which module gathers it.
3. When it is not clear whether a name is a fact, the program has to leave it and say it. A playbook that no longer works is worse than a name that stays old.
4. Only the names change. The rest of the file, with its comments and its spaces, has to stay the same.
