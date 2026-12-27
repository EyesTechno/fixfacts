//! Which `ansible_*` variables are facts. The others, such as `ansible_host`, `ansible_user`,
//! `ansible_python_interpreter` or `ansible_check_mode`, are not in `ansible_facts` and stay as they are.
//! `ansible_local` is a fact, but Ansible keeps it as a variable too.

pub const PREFIX: &str = "ansible_";

/// What the `setup` module gathers, in Unix and in Windows, without the prefix. Two are of other modules:
/// `network_resources` and `chocolatey`.
const FACTS: &[&str] = &[
    "all_ipv4_addresses",
    "all_ipv6_addresses",
    "apparmor",
    "architecture",
    "architecture2",
    "bios_date",
    "bios_vendor",
    "bios_version",
    "board_asset_tag",
    "board_name",
    "board_serial",
    "board_vendor",
    "board_version",
    "chassis_asset_tag",
    "chassis_serial",
    "chassis_vendor",
    "chassis_version",
    "chocolatey",
    "cmdline",
    "container",
    "date_time",
    "default_ipv4",
    "default_ipv6",
    "device_links",
    "devices",
    "distribution",
    "distribution_cpe_name",
    "distribution_file_parsed",
    "distribution_file_path",
    "distribution_file_search_string",
    "distribution_file_variety",
    "distribution_major_version",
    "distribution_minor_version",
    "distribution_release",
    "distribution_version",
    "dns",
    "domain",
    "effective_group_id",
    "effective_user_id",
    "env",
    "fibre_channel_wwn",
    "fips",
    "firmware_version",
    "form_factor",
    "fqdn",
    "hostname",
    "hostnqn",
    "interfaces",
    "ip_addresses",
    "is_chroot",
    "iscsi_iqn",
    "kernel",
    "kernel_version",
    "lastboot",
    "loadavg",
    "locally_reachable_ips",
    "lpar_info",
    "lsb",
    "lvm",
    "machine",
    "machine_id",
    "memfree_mb",
    "memory_mb",
    "memtotal_mb",
    "model",
    "mounts",
    "netbios_name",
    "network_resources",
    "nodename",
    "os_family",
    "os_install_date",
    "os_installation_type",
    "os_name",
    "os_product_type",
    "osrevision",
    "osversion",
    "owner_contact",
    "owner_name",
    "pagefilefree_mb",
    "pagefiletotal_mb",
    "pkg_mgr",
    "powershell_version",
    "proc_cmdline",
    "processor",
    "processor_cores",
    "processor_count",
    "processor_nproc",
    "processor_threads_per_core",
    "processor_vcpus",
    "product_name",
    "product_serial",
    "product_uuid",
    "product_version",
    "python",
    "python_version",
    "real_group_id",
    "real_user_id",
    "reboot_pending",
    "selinux",
    "selinux_python_present",
    "service_mgr",
    "ssh_host_key_dsa_public",
    "ssh_host_key_dsa_public_keytype",
    "ssh_host_key_ecdsa_public",
    "ssh_host_key_ecdsa_public_keytype",
    "ssh_host_key_ed25519_public",
    "ssh_host_key_ed25519_public_keytype",
    "ssh_host_key_rsa_public",
    "ssh_host_key_rsa_public_keytype",
    "swap_allocated_mb",
    "swap_reserved_mb",
    "swapfree_mb",
    "swaptotal_mb",
    "system",
    "system_capabilities",
    "system_capabilities_enforced",
    "system_description",
    "system_vendor",
    "systemd",
    "uptime_seconds",
    "user_dir",
    "user_gecos",
    "user_gid",
    "user_id",
    "user_shell",
    "user_sid",
    "user_uid",
    "userspace_architecture",
    "userspace_bits",
    "vgs",
    "virtualization_role",
    "virtualization_tech_guest",
    "virtualization_tech_host",
    "virtualization_type",
    "win_rm_certificate_expires",
    "win_rm_certificate_thumbprint",
    "windows_domain",
    "windows_domain_member",
    "windows_domain_role",
];

/// Facts of other modules: `ansible_net_version` of the network ones, `ansible_ec2_ami_id` of `ec2_metadata_facts`,
/// `ansible_zfs_pools` of `zpool_facts` and `ansible_libvirt_pools` of `virt_pool`.
const FAMILIES: [&str; 4] = ["net_", "ec2_", "zfs_", "libvirt_"];

/// Facts that never have the prefix, and the module that gathers them.
const SHORT_FACTS: [(&str, &str); 4] = [
    ("packages", "package_facts"),
    ("services", "service_facts"),
    ("mount_points", "mount_facts"),
    ("aggregate_mounts", "mount_facts"),
];
/// The module `getent` gathers `getent_passwd` from the database `passwd`.
pub const GETENT: &str = "getent";

/// The letters before the number of a network interface, as in `eth0`, `enp0s3` or `docker0`.
const INTERFACE_KINDS: &[&str] = &[
    "bond",
    "br",
    "bridge",
    "docker",
    "em",
    "en",
    "eno",
    "enp",
    "ens",
    "enx",
    "eth",
    "ib",
    "igb",
    "ix",
    "lxcbr",
    "lxdbr",
    "tailscale",
    "tap",
    "team",
    "tun",
    "utun",
    "venet",
    "veth",
    "virbr",
    "vlan",
    "vmbr",
    "vmnet",
    "vtnet",
    "wg",
    "wlan",
    "wlp",
    "wwan",
];

/// The name in `ansible_facts` of a variable: `os_family` for `ansible_os_family`.
pub fn fact_of(variable: &str) -> Option<&str> {
    let name = variable.strip_prefix(PREFIX)?;
    let is_fact = FACTS.contains(&name) || FAMILIES.iter().any(|family| name.starts_with(family)) || is_interface(name);
    is_fact.then_some(name)
}

/// Whether this can be a fact without prefix. It can also be a variable, so the project has to say what it is.
pub fn is_short_fact(name: &str) -> bool {
    let is_of_getent = name.strip_prefix(GETENT).is_some_and(|database| database.starts_with('_'));
    is_of_getent || SHORT_FACTS.iter().any(|(fact, _)| *fact == name)
}

pub fn short_facts_of(module: &str) -> impl Iterator<Item = &'static str> + '_ {
    SHORT_FACTS.iter().filter(move |(_, gatherer)| *gatherer == module).map(|(fact, _)| *fact)
}

/// These names are also common for lists that somebody gives to a role.
pub fn is_common_name(name: &str) -> bool {
    name == "packages" || name == "services"
}

pub fn is_interface(name: &str) -> bool {
    let number = name.find(|letter: char| !letter.is_ascii_lowercase()).unwrap_or(name.len());
    let (kind, rest) = name.split_at(number);
    name == "lo" || (INTERFACE_KINDS.contains(&kind) && rest.starts_with(|first: char| first.is_ascii_digit()))
}

/// Whether a fact can have a name that starts with this, as `eth` or `ssh_host_key_`.
pub fn can_start_fact(start: &str) -> bool {
    let has_start = |name: &&str| name.starts_with(start) || (!start.is_empty() && start.starts_with(name));
    FACTS.iter().any(|name| name.starts_with(start))
        || FAMILIES.iter().any(has_start)
        || is_interface(&format!("{start}0"))
}

/// Whether a text has the name of a fact in it, as `[*].ansible_fqdn` has.
pub fn mentions_fact(text: &str) -> bool {
    text.split(|letter: char| !is_name_letter(letter)).any(|word| fact_of(word).is_some())
}

pub fn is_name_letter(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_lose_the_prefix() {
        assert_eq!(fact_of("ansible_os_family"), Some("os_family"));
        assert_eq!(fact_of("ansible_net_version"), Some("net_version"));
    }

    #[test]
    fn network_interfaces_are_facts() {
        for name in ["ansible_eth0", "ansible_enp0s3", "ansible_bond0_100", "ansible_lo"] {
            assert!(fact_of(name).is_some(), "{name}");
        }
    }

    #[test]
    fn connection_and_magic_variables_are_not_facts() {
        for name in ["ansible_host", "ansible_user", "ansible_python_interpreter", "ansible_version", "ansible_local"] {
            assert_eq!(fact_of(name), None, "{name}");
        }
    }
}
