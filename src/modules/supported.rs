//! The set of module names ransible runs natively (kept in sync with the dispatch in `mod.rs`
//! by the `supported_matches_dispatch` test) and one-line descriptions for `ransible doc`.

/// Native module names handled by `run` (without collection prefix).
pub const SUPPORTED: &[&str] = &[
    "acl",
    "add_host",
    "alternatives",
    "apk",
    "apt",
    "apt_key",
    "apt_repository",
    "archive",
    "assemble",
    "assert",
    "async_status",
    "at",
    "authorized_key",
    "blockinfile",
    "brew",
    "capabilities",
    "command",
    "copy",
    "cron",
    "cronvar",
    "crypttab",
    "deb822_repository",
    "debconf",
    "debug",
    "dnf",
    "dnf5",
    "dnf_config_manager",
    "docker_compose",
    "docker_compose_v2",
    "docker_container",
    "docker_image",
    "docker_network",
    "docker_volume",
    "podman_container",
    "podman_image",
    "podman_network",
    "podman_play",
    "podman_pod",
    "podman_volume",
    "expect",
    "fail",
    "fetch",
    "file",
    "filesystem",
    "find",
    "firewalld",
    "firewalld_info",
    "flatpak",
    "gather_facts",
    "gem",
    "get_url",
    "getent",
    "git",
    "git_config",
    "group",
    "group_by",
    "homebrew",
    "homebrew_services",
    "hostname",
    "htpasswd",
    "include_vars",
    "ini_file",
    "ip6tables",
    "iptables",
    "kernel_blacklist",
    "k8s",
    "k8s_info",
    "k8s_scale",
    "known_hosts",
    "launchd",
    "lineinfile",
    "lineinfile_multi",
    "locale_gen",
    "lvg",
    "lvol",
    "meta",
    "modprobe",
    "mount",
    "mount_facts",
    "mysql_db",
    "mysql_query",
    "mysql_user",
    "mysql_variables",
    "nmcli",
    "noop",
    "opkg",
    "npm",
    "package",
    "package_facts",
    "pacman",
    "parted",
    "patch",
    "pids",
    "dpkg_selections",
    "subversion",
    "sysvinit",
    "pause",
    "ping",
    "pip",
    "postgresql_db",
    "postgresql_ext",
    "postgresql_privs",
    "postgresql_query",
    "postgresql_user",
    "pkgng",
    "portage",
    "raw",
    "reboot",
    "replace",
    "rhel_facts",
    "slackpkg",
    "sysupgrade",
    "rpm_key",
    "script",
    "seboolean",
    "sefcontext",
    "selinux",
    "service",
    "service_facts",
    "set_fact",
    "set_stats",
    "setup",
    "shell",
    "shutdown",
    "slurp",
    "snap",
    "ssh_config",
    "stat",
    "synchronize",
    "sysctl",
    "sysrc",
    "systemd",
    "systemd_service",
    "tempfile",
    "template",
    "timezone",
    "ufw",
    "unarchive",
    "uri",
    "user",
    "usb_facts",
    "validate_argument_spec",
    "wait_for",
    "wait_for_connection",
    "yum",
    "xbps",
    "xml",
    "zfs",
    "zpool",
    "yum_repository",
    "zypper",
];

/// Actions the executor handles itself (not in `run`).
pub const EXECUTOR_ACTIONS: &[&str] = &[
    "include_tasks",
    "import_tasks",
    "include_role",
    "import_role",
    "import_playbook",
    "block",
];

/// `(module, one-line description)` for `ransible doc`.
pub const DOCS: &[(&str, &str)] = &[
    ("acl", "Set and retrieve file ACL information"),
    (
        "add_host",
        "Add a host (and alternatively a group) to the ansible-playbook in-memory inventory",
    ),
    (
        "alternatives",
        "Manages alternative programs for common commands",
    ),
    ("apk", "Manages apk packages"),
    ("apt", "Manages apt packages"),
    ("apt_key", "Add or remove an apt key"),
    ("apt_repository", "Add and remove APT repositories"),
    (
        "archive",
        "Creates a compressed archive of one or more files or trees",
    ),
    ("assemble", "Assemble configuration files from fragments"),
    ("assert", "Asserts given expressions are true"),
    ("async_status", "Obtain status of asynchronous task"),
    (
        "at",
        "Schedule the execution of a command or script file via the at command",
    ),
    ("authorized_key", "Adds or removes an SSH authorized key"),
    (
        "blockinfile",
        "Insert/update/remove a text block surrounded by marker lines",
    ),
    ("brew", "Package manager for Homebrew/Linuxbrew"),
    ("capabilities", "Manage Linux capabilities"),
    ("command", "Execute commands on targets"),
    ("copy", "Copy files to remote locations"),
    ("cron", "Manage cron.d and crontab entries"),
    ("cronvar", "Manage variables in crontabs"),
    ("crypttab", "Encrypted Linux block devices"),
    (
        "deb822_repository",
        "Add and remove deb822 formatted repositories",
    ),
    ("debconf", "Configure a .deb package"),
    ("debug", "Print statements during execution"),
    ("dnf", "Manages packages with the dnf package manager"),
    (
        "dnf_config_manager",
        "Enable or disable dnf repositories using config-manager",
    ),
    (
        "docker_compose_v2",
        "Manage multi-container Docker applications with Docker Compose V2",
    ),
    ("docker_container", "Manage docker containers"),
    ("docker_image", "Manage docker images"),
    ("docker_network", "Manage Docker networks"),
    ("docker_volume", "Manage Docker volumes"),
    ("podman_container", "Manage podman containers"),
    ("podman_image", "Manage podman images"),
    ("podman_network", "Manage podman networks"),
    (
        "podman_play",
        "Play/tear down a Kubernetes YAML with podman",
    ),
    ("podman_pod", "Manage podman pods"),
    ("podman_volume", "Manage podman volumes"),
    ("expect", "Executes a command and responds to prompts"),
    ("fail", "Fail with custom message"),
    ("fetch", "Fetch files from remote nodes"),
    ("file", "Manage files and file properties"),
    ("filesystem", "Makes a filesystem"),
    ("find", "Return a list of files based on specific criteria"),
    (
        "firewalld",
        "Manage arbitrary ports/services with firewalld",
    ),
    ("firewalld_info", "Gather information about firewalld"),
    ("flatpak", "Install and remove flatpaks"),
    ("gather_facts", "Gathers facts about remote hosts"),
    ("gem", "Manage Ruby gems"),
    (
        "get_url",
        "Downloads files from HTTP, HTTPS, or FTP to the remote server",
    ),
    ("getent", "A wrapper to the unix getent utility"),
    ("git", "Deploy software (or files) from git checkouts"),
    ("git_config", "Read and write git configuration"),
    ("group", "Add or remove groups"),
    ("group_by", "Create Ansible groups based on facts"),
    ("homebrew", "Package manager for Homebrew/Linuxbrew"),
    ("homebrew_services", "Services manager for Homebrew"),
    ("hostname", "Manage hostname"),
    ("htpasswd", "Manage user files for basic authentication"),
    (
        "include_vars",
        "Load variables from files, dynamically within a task",
    ),
    ("ini_file", "Tweak settings in INI files"),
    ("ip6tables", "Modify ip6tables rules"),
    ("iptables", "Modify iptables rules"),
    ("kernel_blacklist", "Blacklist kernel modules"),
    ("k8s", "Manage Kubernetes objects"),
    ("k8s_info", "Describe Kubernetes objects"),
    ("k8s_scale", "Scale a Kubernetes resource"),
    (
        "known_hosts",
        "Add or remove a host from the known_hosts file",
    ),
    ("opkg", "Package manager for OpenWrt and Openembedded/Yocto"),
    ("launchd", "Manage macOS services"),
    ("lineinfile", "Manage lines in text files"),
    ("locale_gen", "Creates or removes locales"),
    ("lvg", "Configure LVM volume groups"),
    ("lvol", "Configure LVM logical volumes"),
    ("meta", "Execute Ansible actions"),
    ("modprobe", "Load or unload kernel modules"),
    ("mount", "Control active and configured mount points"),
    ("mount_facts", "Retrieve mount information"),
    (
        "mysql_db",
        "Add or remove MySQL databases from a remote host",
    ),
    ("mysql_query", "Run MySQL queries"),
    ("mysql_user", "Adds or removes a user from a MySQL database"),
    ("mysql_variables", "Manage MySQL global variables"),
    ("nmcli", "Manage Networking"),
    ("npm", "Manage node.js packages with npm"),
    ("package", "Generic OS package manager"),
    ("package_facts", "Package information as facts"),
    ("pacman", "Manage packages with pacman"),
    ("parted", "Configure block device partitions"),
    ("patch", "Apply patch files using the GNU patch tool"),
    (
        "pids",
        "Retrieves process IDs list if the process is running otherwise return empty list",
    ),
    ("dpkg_selections", "Dpkg package selection selections"),
    ("subversion", "Deploy a subversion repository"),
    ("sysvinit", "Manage SysV services"),
    ("pause", "Pause playbook execution"),
    (
        "ping",
        "Try to connect to host, verify a usable python and return pong on success",
    ),
    ("pkgng", "Manage binary packages for FreeBSD using pkgng"),
    ("portage", "Package manager for Gentoo"),
    ("pip", "Manages Python library dependencies"),
    (
        "postgresql_db",
        "Add or remove PostgreSQL databases from a remote host",
    ),
    (
        "postgresql_ext",
        "Add or remove PostgreSQL extensions from a database",
    ),
    (
        "postgresql_privs",
        "Grant or revoke privileges on PostgreSQL database objects",
    ),
    ("postgresql_query", "Run PostgreSQL queries"),
    (
        "postgresql_user",
        "Create, alter, or remove a user (role) from a PostgreSQL server instance",
    ),
    ("raw", "Executes a low-down and dirty command"),
    ("reboot", "Reboot a machine"),
    ("shutdown", "Shut down a machine"),
    (
        "replace",
        "Replace all instances of a particular string in a file using a back-referenced regular expression",
    ),
    (
        "rhel_facts",
        "Facts module to set or override RHEL specific facts",
    ),
    ("slackpkg", "Package manager for Slackware using slackpkg"),
    ("sysupgrade", "Manage OpenBSD system upgrades"),
    ("rpm_key", "Adds or removes a gpg key from the rpm db"),
    (
        "script",
        "Runs a local script on a remote node after transferring it",
    ),
    ("seboolean", "Toggles SELinux booleans"),
    (
        "sefcontext",
        "Manages SELinux file context mapping definitions",
    ),
    ("selinux", "Change policy and state of SELinux"),
    ("service", "Manage services"),
    (
        "service_facts",
        "Return service state information as fact data",
    ),
    ("set_fact", "Set host variable(s) and fact(s)"),
    (
        "set_stats",
        "Define and display stats for the current ansible run",
    ),
    ("setup", "Gather facts about remote hosts"),
    ("shell", "Execute shell commands on targets"),
    ("slurp", "Slurps a file from remote nodes"),
    ("snap", "Manages snaps"),
    ("ssh_config", "Manage SSH config for user"),
    ("stat", "Retrieve file or file system status"),
    (
        "synchronize",
        "A wrapper around rsync to make common tasks in your playbooks quick and easy",
    ),
    ("sysctl", "Manage entries in sysctl.conf"),
    ("sysrc", "Manage rc.conf entries on FreeBSD"),
    ("systemd", "Manage systemd units"),
    ("systemd_service", "Manage systemd units"),
    ("tempfile", "Creates temporary files and directories"),
    ("template", "Template a file out to a target host"),
    ("timezone", "Configure timezone setting"),
    ("ufw", "Manage firewall with UFW"),
    (
        "unarchive",
        "Unpacks an archive after (optionally) copying it from the local machine",
    ),
    ("uri", "Interacts with webservices"),
    ("user", "Manage user accounts"),
    ("usb_facts", "Allows listing information about USB devices"),
    ("validate_argument_spec", "Validate role argument specs"),
    ("wait_for", "Waits for a condition before continuing"),
    (
        "wait_for_connection",
        "Waits until remote system is reachable/usable",
    ),
    ("xbps", "Manage packages with XBPS"),
    ("xml", "Manage bits and pieces of XML files or strings"),
    ("yum", "Manages packages with the yum package manager"),
    ("yum_repository", "Add or remove YUM repositories"),
    (
        "zfs",
        "Manage ZFS file systems, volumes, clones and snapshots",
    ),
    ("zpool", "Manage ZFS zpools"),
    ("zypper", "Manage packages on SUSE with zypper"),
];

/// True when `name` (optionally a FQCN) is a module/action ransible knows.
pub fn is_supported(name: &str) -> bool {
    let short = name.rsplit('.').next().unwrap_or(name);
    SUPPORTED.contains(&short) || EXECUTOR_ACTIONS.contains(&short) || short.starts_with("win_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_matches_dispatch() {
        let src = include_str!("mod.rs");
        let start = src.find("pub fn run(").expect("run()");
        let body = &src[start..];
        let end = body
            .find("other => bail!(\"unsupported module")
            .expect("fallback arm");
        let mut found = std::collections::BTreeSet::new();
        for line in body[..end].lines() {
            let t = line.trim();
            if let Some((pat, _)) = t.split_once("=>")
                && pat.trim().starts_with('"')
            {
                for part in pat.split('|') {
                    let p = part.trim().trim_matches('"');
                    if !p.is_empty()
                        && p.chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                    {
                        found.insert(p.to_string());
                    }
                }
            }
        }
        for n in &found {
            assert!(
                SUPPORTED.contains(&n.as_str()),
                "{n} missing from SUPPORTED"
            );
        }
        for n in SUPPORTED {
            assert!(
                body[..end].contains(&format!("\"{n}\"")),
                "{n} in SUPPORTED but not dispatched"
            );
        }
    }

    #[test]
    fn docs_only_describe_supported_modules() {
        for (n, _) in DOCS {
            assert!(SUPPORTED.contains(n), "{n} documented but not supported");
        }
    }
}
