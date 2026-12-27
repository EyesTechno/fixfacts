# fixfacts

Changes `ansible_os_family` to `ansible_facts['os_family']` in your playbooks, roles and templates, **before Ansible 2.24 stops reading the old names**.

If you see this warning, it is for you:

```
[DEPRECATION WARNING]: INJECT_FACTS_AS_VARS default to `True` is deprecated, top-level facts will not be
auto injected after the change. This feature will be removed from ansible-core version 2.24.
```

```console
$ fixfacts
./roles/web/tasks/main.yml:4
- when: ansible_os_family == "Debian"
+ when: ansible_facts['os_family'] == "Debian"
./roles/web/tasks/main.yml:8
- msg: "http://{{ ansible_default_ipv4.address }} as {{ ansible_user }}"
+ msg: "http://{{ ansible_facts['default_ipv4'].address }} as {{ ansible_user }}"
./roles/web/templates/hosts.j2:2
- {{ hostvars[host]['ansible_' + iface].ipv4.address }} {{ host }}
+ {{ hostvars[host]['ansible_facts'][iface].ipv4.address }} {{ host }}
3 facts to change in 2 files
Nothing is written yet: use --write for that
```

`ansible_user` stays, because it is not a fact.

## Install

[Download the program](https://github.com/EyesTechno/fixfacts/releases/latest) for Linux, macOS or Windows and put it in a folder of your `PATH`. On Linux and macOS, this gets the right one:

```bash
case $(uname -sm) in
  'Darwin arm64') target=aarch64-apple-darwin ;;
  'Darwin x86_64') target=x86_64-apple-darwin ;;
  'Linux aarch64') target=aarch64-unknown-linux-musl ;;
  *) target=x86_64-unknown-linux-musl ;;
esac
curl -fsSL "https://github.com/EyesTechno/fixfacts/releases/latest/download/fixfacts-$target.tar.gz" | tar -xz
sudo mkdir -p /usr/local/bin && sudo install "fixfacts-$target/fixfacts" /usr/local/bin/
```

Or build it with [Rust](https://rustup.rs) 1.80 or later:

```bash
cargo install --git https://github.com/EyesTechno/fixfacts
```

## Use

```bash
fixfacts                    # show the changes in this folder
fixfacts --write            # make them
fixfacts --check roles/     # for CI: show the lines and fail if there are any
```

It looks at `.yml`, `.yaml` and `.j2` files, at everything inside a `templates` folder and at inventories in INI format. Commit your work before `--write`, so that `git diff` shows what changed and `git restore .` undoes it.

With `--check` it ends with 1 if there is something to change. It ends with 2 if it could not read, write or understand a file, and changes the others. The places that it only tells you to look at do not make it fail. A project of 6,448 files takes about one second. In GitHub Actions, `--check` also puts the changes and those places next to the code of the pull request.

With [pre-commit](https://pre-commit.com), which installs Rust if you do not have it, add this:

```yaml
repos:
  - repo: https://github.com/EyesTechno/fixfacts
    rev: v0.2.1
    hooks:
      - id: fixfacts
```

It looks at the whole project in each commit, and not only at the files that changed.

Then try your playbooks as Ansible 2.24 will run them:

```bash
ANSIBLE_INJECT_FACT_VARS=False ansible-playbook site.yml
```

If your `ansible.cfg` has `inject_facts_as_vars`, it tells you what that means. `True` keeps the old names, also in Ansible 2.24, and hides the warning. `False` turns them off now.

`ansible_facts` works since Ansible 2.5, so the new code also runs in old versions.

## Why not search and replace?

| In your files | What has to happen |
| --- | --- |
| `ansible_host`, `ansible_user`, `ansible_python_interpreter`, `ansible_check_mode`, `ansible_local` | Nothing: Ansible keeps these |
| `'{{ ansible_fqdn }}'` | Other quotes: `'{{ ansible_facts["fqdn"] }}'` |
| `{ role: web, when: ansible_system == 'Linux' }` | A dot, because YAML does not allow brackets there: `ansible_facts.system` |
| `web1 name={{ansible_fqdn}}` in an INI inventory | Also a dot, because Ansible takes the quotes away: `ansible_facts.fqdn` |
| `hostvars[host].ansible_fqdn` | `hostvars[host].ansible_facts['fqdn']` |
| `map('extract', hostvars, ['ansible_eth0', 'mtu'])` | `['ansible_facts', 'eth0', 'mtu']` |
| `result.ansible_facts.ansible_fqdn` | Nothing: the result of a module keeps the prefix |
| `setup: filter=ansible_mounts`, titles and comments of YAML | Nothing: they are not code |

When it cannot know, it changes nothing and tells you where to look:

```
./site.yml:8: look at ansible_domain, because ./site.yml:4 gives it a value
Nothing to change
1 place to look at, left as before: ansible_domain (1)
```

There the project has its own `ansible_domain`, for example with `set_fact`, and `ansible_facts['domain']` would be another value. It looks for that in the files that you give it, so give it the whole project, with its `group_vars` and inventories, and not only a role.

A value from a playbook of `molecule` or `tests` counts only for the roles and files that the playbook runs. The other roles change. If it runs a role whose name is in a variable, or if the value is in an inventory or a file of variables of `tests`, it counts for the whole project.

A name that is put together, as in `vars['ansible_' + x]`, changes only if it is surely a fact: when `.ipv4`, `.ipv6` or `.macaddress` comes after it, or when `x` goes through `ansible_interfaces` or a list of facts in the same template. If not, `x` could be `user` or `host`, which are not in `ansible_facts`.

## Facts without the prefix

Ansible 2.24 also stops reading `packages` of `package_facts`, `services` of `service_facts`, `getent_passwd` and the others of `getent`, and `mount_points` and `aggregate_mounts` of `mount_facts`. But those names can be anything, so they change only if a task in your files gathers them and nothing gives them another value. `packages` and `services` also have to be used as the dictionary that the fact is:

```diff
- when: "'nginx' in packages"
+ when: "'nginx' in ansible_facts['packages']"
```

A list such as `name: "{{ packages }}"` stays.

## How well it works

Measured with merged pull requests in which people made this same change by hand, comparing their result with that of `fixfacts` on the files from before.

This is the first result with 80 pull requests, each of another owner, that nobody had looked at before:

| | fixfacts | Search and replace |
| --- | ---: | ---: |
| Changes made, of the 1,384 that people made | 1,261 (91.1 %) | 1,375 (99.3 %) |
| Files that YAML or Jinja can no longer read | 0 of 426 | 24 of 439 |

- In the 426 files, PyYAML and Jinja2 read the same structure and the same expressions as before, apart from the new names.
- Of the 123 that it did not make, it reported 66. They are of two projects that give their own value to `ansible_fqdn` or `ansible_default_ipv4`, one with `set_fact` and the other in a test, and there a person has to decide.
- The other 57 are not facts to change: 48 are arguments of a project's own modules with the name `ansible_os_family`, 7 are mentions in titles, descriptions and messages, and 2 were already inside `ansible_facts`.
- It made 195 changes that people had not made. All have the name of a fact that Ansible gathers, and nothing in the files of the pull request gives them another value.
- Our test playbook, with its template and inventory, fails in ansible-core 2.21 with the old names turned off. After the change it runs, and gives the same values as before.

Earlier versions made 97.6 % of the changes of 92 other pull requests, and 92.3 % of the changes of the first 305.

Search and replace here means the same list of facts, in all the lines that are not comments.

## What it does not do

- Facts of your own modules, and network interfaces with an unusual name, unless `.ipv4`, `.ipv6` or `.macaddress` comes after it.
- Python code, such as plugins. It only tells you where one reads `task_vars['ansible_fqdn']` or something like that.

## Development

[CONTRIBUTING.md](CONTRIBUTING.md) says how to run the tests, where each thing is and what to send when a name is wrong.

## Licence

[MIT](LICENSE)
