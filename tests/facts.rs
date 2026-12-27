//! What happens to each way of using a fact.

mod project;

use project::{error_of, Project};

const PLAYBOOK: &str = "site.yml";
const TEMPLATE: &str = "templates/hosts.j2";

/// Checks what a file becomes, and gives what the program said.
fn assert_becomes(name: &str, path: &str, before: &str, after: &str) -> String {
    let project = Project::new(name);
    project.write(path, before);
    let output = project.run(&["--write"]);
    assert_eq!(project.read(path), after);
    error_of(&output)
}

fn assert_stays(name: &str, path: &str, text: &str) -> String {
    assert_becomes(name, path, text, text)
}

#[test]
fn a_fact_between_braces_gets_the_quotes_that_fit() {
    assert_becomes(
        "quotes",
        PLAYBOOK,
        "a: \"{{ ansible_fqdn }}\"\nb: '{{ ansible_fqdn }}'\nc: on {{ ansible_fqdn }}\n",
        "a: \"{{ ansible_facts['fqdn'] }}\"\nb: '{{ ansible_facts[\"fqdn\"] }}'\nc: on {{ ansible_facts['fqdn'] }}\n",
    );
}

#[test]
fn a_condition_has_no_braces() {
    assert_becomes(
        "condition",
        PLAYBOOK,
        "- command: ls\n  when:\n    - ansible_os_family == \"Debian\"\n    - \"ansible_env.HOME is defined\"\n",
        "- command: ls\n  when:\n    - ansible_facts['os_family'] == \"Debian\"\n    - \"ansible_facts['env'].HOME is defined\"\n",
    );
}

#[test]
fn a_condition_can_have_several_lines() {
    assert_becomes(
        "long_condition",
        PLAYBOOK,
        "- command: ls\n  when: >\n    ansible_system == 'Linux'\n    and ansible_memtotal_mb > 1024\n",
        "- command: ls\n  when: >\n    ansible_facts['system'] == 'Linux'\n    and ansible_facts['memtotal_mb'] > 1024\n",
    );
}

#[test]
fn inside_braces_of_yaml_there_is_a_dot_because_brackets_are_not_allowed() {
    assert_becomes(
        "flow",
        PLAYBOOK,
        "roles:\n  - { role: web, when: ansible_os_family == 'RedHat' }\n",
        "roles:\n  - { role: web, when: ansible_facts.os_family == 'RedHat' }\n",
    );
}

#[test]
fn debug_reads_its_variable_without_braces() {
    assert_becomes(
        "debug",
        PLAYBOOK,
        "- debug:\n    var: ansible_mounts\n- debug: var=ansible_mounts\n",
        "- debug:\n    var: ansible_facts['mounts']\n- debug: var=ansible_facts.mounts\n",
    );
}

#[test]
fn the_facts_of_another_host() {
    assert_becomes(
        "hostvars",
        TEMPLATE,
        "{{ hostvars[host]['ansible_fqdn'] }} {{ hostvars[host].ansible_eth0.ipv4.address }}\n",
        "{{ hostvars[host]['ansible_facts']['fqdn'] }} {{ hostvars[host].ansible_facts['eth0'].ipv4.address }}\n",
    );
}

#[test]
fn quotes_with_a_backslash_keep_it() {
    assert_becomes(
        "escaped",
        PLAYBOOK,
        "a: \"{{ hostvars[\\\"db\\\"][\\\"ansible_fqdn\\\"] }}\"\nb: '{{ hostvars[''db''][''ansible_fqdn''] }}'\n",
        "a: \"{{ hostvars[\\\"db\\\"][\\\"ansible_facts\\\"][\\\"fqdn\\\"] }}\"\n\
         b: '{{ hostvars[''db''][''ansible_facts''][''fqdn''] }}'\n",
    );
}

#[test]
fn an_interface_whose_name_is_in_a_variable() {
    assert_becomes(
        "interface",
        TEMPLATE,
        "{{ hostvars[host]['ansible_' + iface]['ipv4'] }} {{ vars['ansible_' ~ iface].ipv4 }} {{ vars['ansible_eth' ~ n] }}\n",
        "{{ hostvars[host]['ansible_facts'][iface]['ipv4'] }} {{ ansible_facts[iface].ipv4 }} {{ ansible_facts['eth' ~ n] }}\n",
    );
}

#[test]
fn a_name_in_a_variable_that_may_not_be_a_fact_is_reported() {
    let text = "{{ vars['ansible_' + x] }}\n\
                {{ hostvars[host]['ansible_' ~ x] }}\n\
                {{ vars['ansible_' + x + '_id'] }}\n\
                {{ vars['ansible_%s' | format(x)] }}\n\
                {{ vars['ansible_user_' ~ x] }}\n\
                {{ vars['ansible_' + x if x else y].ipv4 }}\n";
    let said = assert_stays("unknown_name", TEMPLATE, text);
    assert_eq!(said.matches("it may not be a fact").count(), 6, "{said}");
    assert!(said.contains("hosts.j2:1: look at ansible_, because"), "{said}");
}

#[test]
fn a_variable_that_only_has_names_of_facts_in_the_file() {
    assert_becomes(
        "known_name",
        TEMPLATE,
        "{% for x in ansible_interfaces | sort %}{{ vars['ansible_' + x | replace('-', '_')].mtu }}{% endfor %}\n\
         {% for x in ['fqdn', 'domain'] %}{{ hostvars[host]['ansible_%s' | format(x)] }}{% endfor %}\n",
        "{% for x in ansible_facts['interfaces'] | sort %}{{ ansible_facts[x | replace('-', '_')].mtu }}{% endfor %}\n\
         {% for x in ['fqdn', 'domain'] %}{{ hostvars[host]['ansible_facts']['%s' | format(x)] }}{% endfor %}\n",
    );
}

#[test]
fn an_interface_with_an_unusual_name_has_an_address() {
    assert_becomes(
        "unusual",
        TEMPLATE,
        "{{ ansible_br_lan.ipv4.address }} {{ ansible_br_lan }}\n",
        "{{ ansible_facts['br_lan'].ipv4.address }} {{ ansible_br_lan }}\n",
    );
}

#[test]
fn facts_of_a_list_of_hosts() {
    assert_becomes(
        "extract",
        TEMPLATE,
        "{{ all | map('extract', hostvars, 'ansible_fqdn') }}\n\
         {{ all | map('extract', hostvars, ['ansible_eth0', 'mtu']) }}\n\
         {{ all | map('extract', hostvars) | map(attribute='ansible_eth0.mtu') }}\n",
        "{{ all | map('extract', hostvars, ['ansible_facts', 'fqdn']) }}\n\
         {{ all | map('extract', hostvars, ['ansible_facts', 'eth0', 'mtu']) }}\n\
         {{ all | map('extract', hostvars) | map(attribute='ansible_facts.eth0.mtu') }}\n",
    );
}

#[test]
fn an_attribute_of_what_another_filter_gives_is_reported() {
    let text = "{{ all | map('extract', hostvars) | map(attribute='result') | map(attribute='ansible_fqdn') }}\n\
                {{ all | map('extract', hostvars) | list + results | map(attribute='ansible_fqdn') }}\n\
                {{ results(hostvars) | map(attribute='ansible_fqdn') }}\n";
    let said = assert_stays("not_hosts", TEMPLATE, text);
    assert_eq!(said.matches("look at ansible_fqdn, because").count(), 3, "{said}");
    assert_becomes(
        "filtered_hosts",
        TEMPLATE,
        "{{ all | map('extract', hostvars) | selectattr('ansible_lo', 'defined') | map(attribute='ansible_fqdn') }}\n",
        "{{ all | map('extract', hostvars) | selectattr('ansible_facts.lo', 'defined') | map(attribute='ansible_facts.fqdn') }}\n",
    );
}

#[test]
fn variables_that_are_not_facts_stay() {
    let text = "a: \"{{ ansible_host }} {{ ansible_user }} {{ ansible_python_interpreter }} {{ ansible_local.app }}\"\n\
                b: \"{{ ansible_managed }} {{ ansible_check_mode }} {{ ansible_play_hosts }} {{ ansible_version.full }}\"\n";
    assert_stays("not_facts", PLAYBOOK, text);
}

#[test]
fn the_result_of_a_module_keeps_the_prefix() {
    let text = "a: \"{{ result.ansible_facts.ansible_fqdn }} {{ result['ansible_facts']['ansible_fqdn'] }}\"\n";
    let said = assert_stays("result", PLAYBOOK, text);
    assert!(!said.contains("look at"), "{said}");
}

#[test]
fn what_is_not_code_stays() {
    let text = "# {{ ansible_fqdn }}\nname: Show ansible_fqdn\nmsg: !unsafe \"{{ ansible_fqdn }}\"\n";
    assert_stays("not_code", PLAYBOOK, text);
    let template =
        "{# {{ ansible_fqdn }} #} {% raw %}{{ ansible_fqdn }}{% endraw %} ansible_fqdn {{ f(ansible_fqdn=1) }}\n";
    assert_stays("not_code_template", TEMPLATE, template);
}

#[test]
fn a_comment_of_the_result_is_code_for_jinja() {
    assert_becomes("shell_comment", TEMPLATE, "# Host: {{ ansible_fqdn }}\n", "# Host: {{ ansible_facts['fqdn'] }}\n");
}

#[test]
fn a_name_that_the_project_sets_is_reported() {
    let text = "- set_fact:\n    ansible_domain: example.com\n- debug:\n    msg: \"{{ ansible_domain }}\"\n";
    let said = assert_stays("set", PLAYBOOK, text);
    assert!(said.contains("site.yml:4: look at ansible_domain, because "), "{said}");
    assert!(said.contains("site.yml:2 gives it a value"), "{said}");
}

#[test]
fn a_key_that_is_only_data_does_not_set_the_name() {
    assert_becomes(
        "data",
        PLAYBOOK,
        "- debug:\n    msg:\n      ansible_domain: \"{{ ansible_domain }}\"\n",
        "- debug:\n    msg:\n      ansible_domain: \"{{ ansible_facts['domain'] }}\"\n",
    );
}

/// Another file of the project gives a value to `ansible_domain`, and a task that uses it has to stay.
#[test]
fn any_file_of_the_project_can_set_the_name() {
    for (number, (path, text)) in [
        ("defaults/main.yml", "ansible_domain: example.com\n"),
        ("group_vars/all", "ansible_domain: example.com\n"),
        ("host_vars/web.example.com", "ansible_domain: example.com\n"),
        ("hosts", "[web]\nweb1 ansible_host=192.0.2.1 ansible_domain=example.com\n"),
        ("inventory.ini", "[web:vars]\nansible_domain = example.com\n"),
        ("hosts.yml", "all:\n  hosts:\n   web:\n      ansible_domain: example.com\n"),
        ("play.yml", "- hosts: all\n  roles:\n    - role: web\n      ansible_domain: example.com\n"),
        ("play.yml", "- hosts: all\n  roles:\n    - { role: web, ansible_domain: example.com }\n"),
        ("play.yml", "- hosts: all\n  vars_prompt:\n    - name: ansible_domain\n"),
        ("tasks/a.yml", "- ansible.builtin.include_vars:\n    file: a.yml\n    name: ansible_domain\n"),
        ("tasks/a.yml", "- add_host: name=web ansible_domain=example.com\n"),
        ("tasks/a.yml", "- ansible.legacy.set_fact:\n    ansible_domain: example.com\n"),
        ("tasks/a.yml", "- command: ls\n  loop: [1]\n  loop_control:\n    index_var: ansible_domain\n"),
        ("templates/a.j2", "{% with ansible_domain = 'example.com' %}{% endwith %}\n"),
        ("not_understood.yml", "ansible_domain: 'example.com\n"),
    ]
    .iter()
    .enumerate()
    {
        let project = Project::new(&format!("set_by_{number}"));
        let task = "- debug:\n    msg: \"{{ ansible_domain }}\"\n";
        project.write(path, text);
        project.write("tasks/main.yml", task);
        let said = error_of(&project.run(&["--write"]));
        assert_eq!(project.read("tasks/main.yml"), task, "{text}");
        assert!(said.contains("main.yml:2: look at ansible_domain, because "), "{text}{said}");
    }
}

const USE_OF_DOMAIN: &str = "- debug:\n    msg: \"{{ ansible_domain }}\"\n";
const CHANGED_USE_OF_DOMAIN: &str = "- debug:\n    msg: \"{{ ansible_facts['domain'] }}\"\n";

/// Two roles that use `ansible_domain`, `web` and `db`, and `common`, which `web` needs. A test gives it a value.
fn project_with_test(name: &str, path: &str, text: &str) -> (Project, String) {
    let project = Project::new(name);
    for role in ["web", "db", "common"] {
        project.write(&format!("roles/{role}/tasks/main.yml"), USE_OF_DOMAIN);
    }
    project.write("roles/web/meta/main.yml", "dependencies:\n  - role: acme.servers.common\n");
    project.write(path, text);
    let said = error_of(&project.run(&["--write"]));
    (project, said)
}

#[test]
fn a_value_of_a_test_stops_only_what_the_test_runs() {
    let vars = "  vars:\n    ansible_domain: example.com\n";
    for (number, (path, run)) in [
        ("molecule/default/converge.yml", "  roles:\n    - web\n"),
        ("molecule/default/converge.yml", "  roles:\n    - { role: acme.servers.web }\n"),
        ("molecule/default/converge.yml", "  roles:\n    - role: \"{{ playbook_dir }}/../../roles/web\"\n"),
        ("tests/web/site.yml", "  tasks:\n    - ansible.builtin.include_role:\n        name: web\n"),
        ("tests/site.yml", "  tasks:\n    - import_role: name=web\n"),
        ("tests/render.yml", "  vars_files:\n    - ../roles/web/meta/main.yml\n"),
        ("tests/ansible.yml", "  tasks:\n    - import_tasks: \"{{ playbook_dir }}/../roles/web/tasks/main.yml\"\n"),
        ("roles/web/molecule/default/converge.yml", "  tasks:\n    - include_tasks: ../../tasks/main.yml\n"),
    ]
    .iter()
    .enumerate()
    {
        let (project, said) =
            project_with_test(&format!("test_of_role_{number}"), path, &format!("- hosts: all\n{vars}{run}"));
        for role in ["web", "common"] {
            assert_eq!(project.read(&format!("roles/{role}/tasks/main.yml")), USE_OF_DOMAIN, "{path} {run}{said}");
        }
        assert_eq!(project.read("roles/db/tasks/main.yml"), CHANGED_USE_OF_DOMAIN, "{path} {run}{said}");
        assert!(said.contains(":3 gives it a value in a test that can run this"), "{said}");
    }
}

#[test]
fn a_value_of_a_scenario_arrives_at_the_playbooks_that_it_shares() {
    let project = Project::new("shared_scenario");
    project.write("roles/web/tasks/main.yml", USE_OF_DOMAIN);
    project.write("roles/db/tasks/main.yml", USE_OF_DOMAIN);
    let platforms = "provisioner:\n  playbooks:\n    converge: ../shared/converge.yml\n  inventory:\n    \
                     host_vars:\n      web1:\n        ansible_domain: example.com\n";
    project.write("molecule/debian/molecule.yml", platforms);
    project.write("molecule/shared/converge.yml", "- hosts: all\n  roles: [web]\n");
    project.run(&["--write"]);
    assert_eq!(project.read("roles/web/tasks/main.yml"), USE_OF_DOMAIN);
    assert_eq!(project.read("roles/db/tasks/main.yml"), CHANGED_USE_OF_DOMAIN);
}

/// The test can run anything, or the value can be for something that is not the test.
#[test]
fn a_value_of_a_test_that_is_not_understood_stops_all_the_project() {
    let play = "- hosts: all\n  vars:\n    ansible_domain: example.com\n";
    for (number, (path, text)) in [
        ("molecule/default/converge.yml", format!("{play}  roles:\n    - \"{{{{ name }}}}\"\n")),
        ("molecule/default/converge.yml", format!("{play}  roles:\n    - \"../../roles/{{{{ name }}}}\"\n")),
        ("molecule/default/verify.yml", format!("{play}  tasks:\n    - include_tasks: \"{{{{ name }}}}\"\n")),
        ("molecule/default/molecule.yml", "host_vars:\n  web1:\n    ansible_domain: example.com\n".to_string()),
        ("tests/inventory/hosts", "[web]\nweb1 ansible_domain=example.com\n".to_string()),
        ("tests/vars.yml", "ansible_domain: example.com\n".to_string()),
        ("playbooks/web.yml", format!("{play}  roles: [web]\n")),
    ]
    .iter()
    .enumerate()
    {
        let (project, said) = project_with_test(&format!("test_of_all_{number}"), path, text);
        assert_eq!(project.read("roles/db/tasks/main.yml"), USE_OF_DOMAIN, "{path} {text}{said}");
    }
}

/// Molecule runs each of its playbooks in a command of its own.
#[test]
fn a_value_of_a_playbook_does_not_arrive_at_the_others_of_its_scenario() {
    let play = "- hosts: all\n  vars:\n    ansible_domain: example.com\n";
    let project = Project::new("two_playbooks");
    project.write("roles/web/tasks/main.yml", USE_OF_DOMAIN);
    project.write("molecule/default/converge.yml", "- hosts: all\n  roles: [web]\n");
    project.write("molecule/default/verify.yml", play);
    project.run(&["--write"]);
    assert_eq!(project.read("roles/web/tasks/main.yml"), CHANGED_USE_OF_DOMAIN);
}

#[test]
fn a_test_that_the_project_runs_is_as_any_other_playbook() {
    let project = Project::new("test_in_project");
    project.write("roles/web/tasks/main.yml", USE_OF_DOMAIN);
    project.write("tests/facts.yml", "- hosts: all\n  tasks:\n    - set_fact:\n        ansible_domain: a\n");
    project.write("site.yml", "- import_playbook: tests/facts.yml\n- hosts: all\n  roles: [web]\n");
    project.run(&["--write"]);
    assert_eq!(project.read("roles/web/tasks/main.yml"), USE_OF_DOMAIN);
}

#[test]
fn the_folder_of_the_project_can_have_any_name() {
    let play = "- hosts: all\n  vars:\n    ansible_domain: example.com\n";
    for (number, folder) in ["tests/acme", ".work/acme", "molecule/acme"].iter().enumerate() {
        let project = Project::new(&format!("folder_{number}"));
        project.write(&format!("{folder}/site.yml"), play);
        project.write(&format!("{folder}/tests/web.yml"), &format!("{play}  roles: [web]\n"));
        for role in ["web", "db"] {
            project.write(&format!("{folder}/roles/{role}/tasks/main.yml"), USE_OF_DOMAIN);
        }
        let said = error_of(&project.run(&["--write", folder]));
        for role in ["web", "db"] {
            assert_eq!(project.read(&format!("{folder}/roles/{role}/tasks/main.yml")), USE_OF_DOMAIN, "{said}");
        }
        assert!(said.contains("site.yml:3 gives it a value\n"), "{said}");

        project.write(&format!("{folder}/site.yml"), "- hosts: all\n  roles: [web, db]\n");
        project.run(&["--write", folder]);
        assert_eq!(project.read(&format!("{folder}/roles/web/tasks/main.yml")), USE_OF_DOMAIN, "{folder}");
        assert_eq!(project.read(&format!("{folder}/roles/db/tasks/main.yml")), CHANGED_USE_OF_DOMAIN, "{folder}");
    }
}

#[test]
fn a_test_runs_the_role_of_the_repository_with_any_name() {
    let project = Project::new("role_of_repository");
    project.write("tasks/main.yml", USE_OF_DOMAIN);
    project.write("tests/test.yml", "- hosts: all\n  vars:\n    ansible_domain: a\n  roles:\n    - acme.web\n");
    project.run(&["--write"]);
    assert_eq!(project.read("tasks/main.yml"), USE_OF_DOMAIN);
}

#[test]
fn a_fact_that_only_a_test_gathers_is_not_known_in_the_project() {
    let project = Project::new("gathered_in_test");
    let use_of_packages = "- debug:\n    msg: \"{{ packages.nginx }}\"\n";
    project.write("roles/web/tasks/main.yml", use_of_packages);
    project
        .write("tests/plugins/site.yml", &format!("- hosts: all\n  tasks:\n    - package_facts:\n{use_of_packages}"));
    let said = error_of(&project.run(&["--write"]));
    assert_eq!(project.read("roles/web/tasks/main.yml"), use_of_packages);
    assert!(said.contains("look at packages, because no task in these files gathers it"), "{said}");
}

#[test]
fn a_name_that_the_project_sets_stays_in_every_way_of_using_it() {
    let text = "{% set ansible_eth0 = {} %}{% set ansible_br_lan = {} %}\n\
                {{ all | map('extract', hostvars, 'ansible_eth0') }}\n\
                {{ all | map('extract', hostvars) | map(attribute='ansible_eth0.mtu') }}\n\
                {{ ansible_br_lan.ipv4.address }}\n\
                {{ vars['ansible_' + iface].ipv4.address }}\n";
    let said = assert_stays("set_every_way", TEMPLATE, text);
    assert_eq!(said.matches("hosts.j2:1 gives").count(), 4, "{said}");
}

#[test]
fn an_inventory_in_ini_format_gets_a_dot() {
    assert_becomes(
        "inventory",
        "production",
        "[web]\nweb1 ansible_host=192.0.2.1 name={{ansible_fqdn}}\n; {{ ansible_fqdn }}\n\
         [web:vars]\naddress='{{ ansible_eth0.ipv4.address }}'\n",
        "[web]\nweb1 ansible_host=192.0.2.1 name={{ansible_facts.fqdn}}\n; {{ ansible_fqdn }}\n\
         [web:vars]\naddress='{{ ansible_facts.eth0.ipv4.address }}'\n",
    );
}

#[test]
fn python_code_is_only_reported() {
    let said = assert_stays("python", "action_plugins/a.py", "import b\nname = task_vars['ansible_fqdn']\n");
    assert!(said.contains("a.py:2: look at ansible_fqdn, because this Python code"), "{said}");
}

#[test]
fn a_file_that_only_looks_like_an_inventory_stays() {
    assert_stays("not_inventory", "settings.ini", "[main]\nname={{ ansible_fqdn }}\n");
}

const GATHER: &str = "- package_facts:\n- ansible.builtin.service_facts:\n- getent:\n    database: passwd\n";

#[test]
fn facts_without_prefix_that_the_project_gathers() {
    assert_becomes(
        "short",
        PLAYBOOK,
        &format!(
            "{GATHER}- debug: msg=\"{{{{ getent_passwd.root[4] }}}} {{{{ hostvars[host]['packages']['nginx'] }}}}\"\n  \
             when:\n    - \"'nginx' in packages\"\n    - services['nginx.service'].state == 'running'\n"
        ),
        &format!(
            "{GATHER}- debug: msg=\"{{{{ ansible_facts['getent_passwd'].root[4] }}}} \
             {{{{ hostvars[host]['ansible_facts']['packages']['nginx'] }}}}\"\n  \
             when:\n    - \"'nginx' in ansible_facts['packages']\"\n    \
             - ansible_facts['services']['nginx.service'].state == 'running'\n"
        ),
    );
}

#[test]
fn a_name_without_prefix_that_nobody_gathers_is_reported() {
    let said = assert_stays("not_gathered", TEMPLATE, "{{ getent_group.docker[1] }} {{ packages['nginx'] }}\n");
    assert!(said.contains("look at getent_group, because no task in these files gathers it"), "{said}");
    assert!(said.contains("look at packages, because no task in these files gathers it"), "{said}");
}

#[test]
fn a_name_without_prefix_with_another_value_stays() {
    let use_of_packages = "- debug:\n    msg: \"{{ packages['nginx'] }}\"\n";
    let assigned = format!("- set_fact:\n    packages: {{}}\n{use_of_packages}");
    let said = assert_stays("assigned_and_gathered", PLAYBOOK, &format!("{GATHER}{assigned}"));
    assert!(said.contains("look at packages, because "), "{said}");
    assert!(said.contains("site.yml:6 gives it a value"), "{said}");
    let said = assert_stays("only_assigned", PLAYBOOK, &assigned);
    assert!(!said.contains("look at"), "{said}");
}

#[test]
fn a_file_of_another_tool_gives_no_value_to_a_name_without_prefix() {
    let use_of_services = "- debug:\n    msg: \"{{ services['nginx.service'] }}\"\n";
    let text = format!("{GATHER}{use_of_services}");
    let changed = text.replace("services['", "ansible_facts['services']['");
    for (number, (path, expected)) in [
        (".travis.yml", &changed),
        ("roles/web/.gitlab-ci.yml", &changed),
        (".github/workflows/test.yml", &changed),
        ("docker-compose.yml", &changed),
        ("roles/docker-compose/defaults/main.yml", &text),
        (".vars/main.yml", &text),
    ]
    .iter()
    .enumerate()
    {
        let project = Project::new(&format!("other_tool_{number}"));
        project.write(PLAYBOOK, &text);
        project.write(path, "services: {}\n");
        project.run(&["--write"]);
        assert_eq!(project.read(PLAYBOOK), **expected, "{path}");
    }
}

#[test]
fn a_list_of_packages_is_not_the_fact() {
    let text = format!("{GATHER}- apt:\n    name: \"{{{{ packages }}}}\"\n");
    let said = assert_stays("list", PLAYBOOK, &text);
    assert!(said.contains("look at packages, because it is not used as the dictionary"), "{said}");
}

#[test]
fn other_things_called_packages_or_services_stay() {
    let text = "{% block services %}{{ item.packages }} {{ item['services'] }} {{ result.ansible_facts.packages }}\n\
                {{ f(packages=1) }} {{ 'packages' }} {{ x | services }} {{ services() }}{% endblock services %}\n";
    let project = Project::new("other_names");
    project.write("tasks/main.yml", GATHER);
    project.write(TEMPLATE, text);
    let said = error_of(&project.run(&["--write"]));
    assert_eq!(project.read(TEMPLATE), text);
    assert!(!said.contains("look at"), "{said}");
}

#[test]
fn an_owner_that_is_not_known_is_reported() {
    let said = assert_stays("owner", TEMPLATE, "{% for host in hosts %}{{ host.ansible_fqdn }}{% endfor %}\n");
    assert!(said.contains("hosts.j2:1: look at ansible_fqdn"), "{said}");
}

#[test]
fn a_name_in_a_text_is_reported() {
    let said = assert_stays("text", PLAYBOOK, "- debug:\n  when: \"'ansible_fqdn' in hostvars[host]\"\n");
    assert!(said.contains("site.yml:2: look at ansible_fqdn"), "{said}");
}

#[test]
fn a_template_with_other_marks_is_reported() {
    let text = "#jinja2: variable_start_string:'[%'\n[% ansible_fqdn %] {{ ansible_fqdn }}\n";
    let said = assert_stays("marks", TEMPLATE, text);
    assert!(said.contains("its first line changes the marks of Jinja"), "{said}");
}

#[test]
fn an_expression_of_github_actions_is_not_jinja() {
    let steps = |command: &str| format!("jobs:\n  test:\n    steps:\n      - run: {command}\n");
    let of_github = "tox -e py${{ matrix.ansible_python }} ${{matrix.ansible_distribution}}";
    for (number, path) in [".github/workflows/test.yml", ".github/actions/test/action.yml"].iter().enumerate() {
        let said = assert_stays(&format!("github_{number}"), path, &steps(of_github));
        assert!(!said.contains("look at"), "{said}");
    }
    let jinja = steps("ansible all -m debug -a 'msg={{ ansible_fqdn }}'");
    let project = Project::new("github_jinja");
    project.write(".github/workflows/test.yml", &jinja);
    project.run(&["--write"]);
    assert!(project.read(".github/workflows/test.yml").contains("ansible_facts["));
    let said = assert_stays("dollar_in_playbook", PLAYBOOK, "- shell: echo ${{ item.ansible_fqdn }}\n");
    assert!(said.contains("look at ansible_fqdn"), "{said}");
}
