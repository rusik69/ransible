//! Base configuration definitions for `ansible-config dump`, generated from
//! ansible-core 2.22 `ansible-config list --format json` and base dump.
//! Regenerate with `tests/tools/genbaseconfig.py` when upgrading ansible-core.

pub struct BaseOption {
    pub name: &'static str,
    pub kind: &'static str,
    pub env: &'static [&'static str],
    pub ini: &'static [(&'static str, &'static str)],
    pub default_display: &'static str,
}

pub static BASE_OPTIONS: &[BaseOption] = &[
    BaseOption {
        name: "ACTION_WARNINGS",
        kind: "boolean",
        env: &["ANSIBLE_ACTION_WARNINGS"],
        ini: &[("defaults", "action_warnings")],
        default_display: "True",
    },
    BaseOption {
        name: "AGNOSTIC_BECOME_PROMPT",
        kind: "boolean",
        env: &["ANSIBLE_AGNOSTIC_BECOME_PROMPT"],
        ini: &[("privilege_escalation", "agnostic_become_prompt")],
        default_display: "True",
    },
    BaseOption {
        name: "ALLOW_BROKEN_CONDITIONALS",
        kind: "boolean",
        env: &["ANSIBLE_ALLOW_BROKEN_CONDITIONALS"],
        ini: &[("defaults", "allow_broken_conditionals")],
        default_display: "False",
    },
    BaseOption {
        name: "ALLOW_EMBEDDED_TEMPLATES",
        kind: "boolean",
        env: &["ANSIBLE_ALLOW_EMBEDDED_TEMPLATES"],
        ini: &[("defaults", "allow_embedded_templates")],
        default_display: "True",
    },
    BaseOption {
        name: "ANSIBLE_COW_ACCEPTLIST",
        kind: "list",
        env: &["ANSIBLE_COW_ACCEPTLIST"],
        ini: &[("defaults", "cowsay_enabled_stencils")],
        default_display: "['bud-frogs', 'bunny', 'cheese', 'daemon', 'default', 'dragon', 'elephant-in-snake', 'elephant', 'eyes', 'hellokitty', 'kitty', 'luke-koala', 'meow', 'milk', 'moofasa', 'moose', 'ren', 'sheep', 'small', 'stegosaurus', 'stimpy', 'supermilker', 'three-eyes', 'turkey', 'turtle', 'tux', 'udder', 'vader-koala', 'vader', 'www']",
    },
    BaseOption {
        name: "ANSIBLE_COW_PATH",
        kind: "string",
        env: &["ANSIBLE_COW_PATH"],
        ini: &[("defaults", "cowpath")],
        default_display: "None",
    },
    BaseOption {
        name: "ANSIBLE_COW_SELECTION",
        kind: "str",
        env: &["ANSIBLE_COW_SELECTION"],
        ini: &[("defaults", "cow_selection")],
        default_display: "default",
    },
    BaseOption {
        name: "ANSIBLE_FORCE_COLOR",
        kind: "boolean",
        env: &["ANSIBLE_FORCE_COLOR"],
        ini: &[("defaults", "force_color")],
        default_display: "False",
    },
    BaseOption {
        name: "ANSIBLE_HOME",
        kind: "path",
        env: &["ANSIBLE_HOME"],
        ini: &[("defaults", "home")],
        default_display: "{{ANSIBLE_HOME}}",
    },
    BaseOption {
        name: "ANSIBLE_NOCOLOR",
        kind: "boolean",
        env: &["ANSIBLE_NOCOLOR", "NO_COLOR"],
        ini: &[("defaults", "nocolor")],
        default_display: "False",
    },
    BaseOption {
        name: "ANSIBLE_NOCOWS",
        kind: "boolean",
        env: &["ANSIBLE_NOCOWS"],
        ini: &[("defaults", "nocows")],
        default_display: "False",
    },
    BaseOption {
        name: "ANSIBLE_PIPELINING",
        kind: "boolean",
        env: &["ANSIBLE_PIPELINING"],
        ini: &[("defaults", "pipelining"), ("connection", "pipelining")],
        default_display: "False",
    },
    BaseOption {
        name: "ANY_ERRORS_FATAL",
        kind: "boolean",
        env: &["ANSIBLE_ANY_ERRORS_FATAL"],
        ini: &[("defaults", "any_errors_fatal")],
        default_display: "False",
    },
    BaseOption {
        name: "BECOME_ALLOW_SAME_USER",
        kind: "boolean",
        env: &["ANSIBLE_BECOME_ALLOW_SAME_USER"],
        ini: &[("privilege_escalation", "become_allow_same_user")],
        default_display: "False",
    },
    BaseOption {
        name: "BECOME_PASSWORD_FILE",
        kind: "path",
        env: &["ANSIBLE_BECOME_PASSWORD_FILE"],
        ini: &[("defaults", "become_password_file")],
        default_display: "None",
    },
    BaseOption {
        name: "BECOME_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_BECOME_PLUGINS"],
        ini: &[("defaults", "become_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/become', '/usr/share/ansible/plugins/become']",
    },
    BaseOption {
        name: "CACHE_PLUGIN",
        kind: "str",
        env: &["ANSIBLE_CACHE_PLUGIN"],
        ini: &[("defaults", "fact_caching")],
        default_display: "memory",
    },
    BaseOption {
        name: "CACHE_PLUGIN_CONNECTION",
        kind: "str",
        env: &["ANSIBLE_CACHE_PLUGIN_CONNECTION"],
        ini: &[("defaults", "fact_caching_connection")],
        default_display: "None",
    },
    BaseOption {
        name: "CACHE_PLUGIN_PREFIX",
        kind: "str",
        env: &["ANSIBLE_CACHE_PLUGIN_PREFIX"],
        ini: &[("defaults", "fact_caching_prefix")],
        default_display: "ansible_facts",
    },
    BaseOption {
        name: "CACHE_PLUGIN_TIMEOUT",
        kind: "integer",
        env: &["ANSIBLE_CACHE_PLUGIN_TIMEOUT"],
        ini: &[("defaults", "fact_caching_timeout")],
        default_display: "86400",
    },
    BaseOption {
        name: "CALLBACKS_ENABLED",
        kind: "list",
        env: &["ANSIBLE_CALLBACKS_ENABLED"],
        ini: &[("defaults", "callbacks_enabled")],
        default_display: "[]",
    },
    BaseOption {
        name: "COLLECTIONS_ON_ANSIBLE_VERSION_MISMATCH",
        kind: "str",
        env: &["ANSIBLE_COLLECTIONS_ON_ANSIBLE_VERSION_MISMATCH"],
        ini: &[("defaults", "collections_on_ansible_version_mismatch")],
        default_display: "warning",
    },
    BaseOption {
        name: "COLLECTIONS_PATHS",
        kind: "pathspec",
        env: &["ANSIBLE_COLLECTIONS_PATH"],
        ini: &[("defaults", "collections_path")],
        default_display: "['{{ANSIBLE_HOME}}/collections', '/usr/share/ansible/collections']",
    },
    BaseOption {
        name: "COLLECTIONS_SCAN_SYS_PATH",
        kind: "boolean",
        env: &["ANSIBLE_COLLECTIONS_SCAN_SYS_PATH"],
        ini: &[("defaults", "collections_scan_sys_path")],
        default_display: "True",
    },
    BaseOption {
        name: "COLOR_CHANGED",
        kind: "str",
        env: &["ANSIBLE_COLOR_CHANGED"],
        ini: &[("colors", "changed")],
        default_display: "yellow",
    },
    BaseOption {
        name: "COLOR_CONSOLE_PROMPT",
        kind: "str",
        env: &["ANSIBLE_COLOR_CONSOLE_PROMPT"],
        ini: &[("colors", "console_prompt")],
        default_display: "white",
    },
    BaseOption {
        name: "COLOR_DEBUG",
        kind: "str",
        env: &["ANSIBLE_COLOR_DEBUG"],
        ini: &[("colors", "debug")],
        default_display: "dark gray",
    },
    BaseOption {
        name: "COLOR_DEPRECATE",
        kind: "str",
        env: &["ANSIBLE_COLOR_DEPRECATE"],
        ini: &[("colors", "deprecate")],
        default_display: "purple",
    },
    BaseOption {
        name: "COLOR_DIFF_ADD",
        kind: "str",
        env: &["ANSIBLE_COLOR_DIFF_ADD"],
        ini: &[("colors", "diff_add")],
        default_display: "green",
    },
    BaseOption {
        name: "COLOR_DIFF_LINES",
        kind: "str",
        env: &["ANSIBLE_COLOR_DIFF_LINES"],
        ini: &[("colors", "diff_lines")],
        default_display: "cyan",
    },
    BaseOption {
        name: "COLOR_DIFF_REMOVE",
        kind: "str",
        env: &["ANSIBLE_COLOR_DIFF_REMOVE"],
        ini: &[("colors", "diff_remove")],
        default_display: "red",
    },
    BaseOption {
        name: "COLOR_DOC_CONSTANT",
        kind: "str",
        env: &["ANSIBLE_COLOR_DOC_CONSTANT"],
        ini: &[("colors", "doc_constant")],
        default_display: "dark gray",
    },
    BaseOption {
        name: "COLOR_DOC_DEPRECATED",
        kind: "str",
        env: &["ANSIBLE_COLOR_DOC_DEPRECATED"],
        ini: &[("colors", "doc_deprecated")],
        default_display: "magenta",
    },
    BaseOption {
        name: "COLOR_DOC_LINK",
        kind: "str",
        env: &["ANSIBLE_COLOR_DOC_LINK"],
        ini: &[("colors", "doc_link")],
        default_display: "cyan",
    },
    BaseOption {
        name: "COLOR_DOC_MODULE",
        kind: "str",
        env: &["ANSIBLE_COLOR_DOC_MODULE"],
        ini: &[("colors", "doc_module")],
        default_display: "yellow",
    },
    BaseOption {
        name: "COLOR_DOC_PLUGIN",
        kind: "str",
        env: &["ANSIBLE_COLOR_DOC_PLUGIN"],
        ini: &[("colors", "doc_plugin")],
        default_display: "yellow",
    },
    BaseOption {
        name: "COLOR_DOC_REFERENCE",
        kind: "str",
        env: &["ANSIBLE_COLOR_DOC_REFERENCE"],
        ini: &[("colors", "doc_reference")],
        default_display: "magenta",
    },
    BaseOption {
        name: "COLOR_ERROR",
        kind: "str",
        env: &["ANSIBLE_COLOR_ERROR"],
        ini: &[("colors", "error")],
        default_display: "red",
    },
    BaseOption {
        name: "COLOR_HIGHLIGHT",
        kind: "str",
        env: &["ANSIBLE_COLOR_HIGHLIGHT"],
        ini: &[("colors", "highlight")],
        default_display: "white",
    },
    BaseOption {
        name: "COLOR_INCLUDED",
        kind: "str",
        env: &["ANSIBLE_COLOR_INCLUDED"],
        ini: &[("colors", "included")],
        default_display: "cyan",
    },
    BaseOption {
        name: "COLOR_OK",
        kind: "str",
        env: &["ANSIBLE_COLOR_OK"],
        ini: &[("colors", "ok")],
        default_display: "green",
    },
    BaseOption {
        name: "COLOR_SKIP",
        kind: "str",
        env: &["ANSIBLE_COLOR_SKIP"],
        ini: &[("colors", "skip")],
        default_display: "cyan",
    },
    BaseOption {
        name: "COLOR_UNREACHABLE",
        kind: "str",
        env: &["ANSIBLE_COLOR_UNREACHABLE"],
        ini: &[("colors", "unreachable")],
        default_display: "bright red",
    },
    BaseOption {
        name: "COLOR_VERBOSE",
        kind: "str",
        env: &["ANSIBLE_COLOR_VERBOSE"],
        ini: &[("colors", "verbose")],
        default_display: "blue",
    },
    BaseOption {
        name: "COLOR_WARN",
        kind: "str",
        env: &["ANSIBLE_COLOR_WARN"],
        ini: &[("colors", "warn")],
        default_display: "bright purple",
    },
    BaseOption {
        name: "CONFIG_FILE",
        kind: "path",
        env: &[],
        ini: &[],
        default_display: "None",
    },
    BaseOption {
        name: "CONNECTION_FACTS_MODULES",
        kind: "dict",
        env: &[],
        ini: &[],
        default_display: "{'asa': 'ansible.legacy.asa_facts', 'cisco.asa.asa': 'cisco.asa.asa_facts', 'eos': 'ansible.legacy.eos_facts', 'arista.eos.eos': 'arista.eos.eos_facts', 'frr': 'ansible.legacy.frr_facts', 'frr.frr.frr': 'frr.frr.frr_facts', 'ios': 'ansible.legacy.ios_facts', 'cisco.ios.ios': 'cisco.ios.ios_facts', 'iosxr': 'ansible.legacy.iosxr_facts', 'cisco.iosxr.iosxr': 'cisco.iosxr.iosxr_facts', 'junos': 'ansible.legacy.junos_facts', 'junipernetworks.junos.junos': 'junipernetworks.junos.junos_facts', 'nxos': 'ansible.legacy.nxos_facts', 'cisco.nxos.nxos': 'cisco.nxos.nxos_facts', 'vyos': 'ansible.legacy.vyos_facts', 'vyos.vyos.vyos': 'vyos.vyos.vyos_facts', 'exos': 'ansible.legacy.exos_facts', 'extreme.exos.exos': 'extreme.exos.exos_facts', 'slxos': 'ansible.legacy.slxos_facts', 'extreme.slxos.slxos': 'extreme.slxos.slxos_facts', 'voss': 'ansible.legacy.voss_facts', 'extreme.voss.voss': 'extreme.voss.voss_facts', 'ironware': 'ansible.legacy.ironware_facts', 'community.network.ironware': 'community.network.ironware_facts'}",
    },
    BaseOption {
        name: "CONNECTION_PASSWORD_FILE",
        kind: "path",
        env: &["ANSIBLE_CONNECTION_PASSWORD_FILE"],
        ini: &[("defaults", "connection_password_file")],
        default_display: "None",
    },
    BaseOption {
        name: "COVERAGE_REMOTE_OUTPUT",
        kind: "str",
        env: &["_ANSIBLE_COVERAGE_REMOTE_OUTPUT"],
        ini: &[],
        default_display: "None",
    },
    BaseOption {
        name: "COVERAGE_REMOTE_PATHS",
        kind: "str",
        env: &["_ANSIBLE_COVERAGE_REMOTE_PATH_FILTER"],
        ini: &[],
        default_display: "*",
    },
    BaseOption {
        name: "DEFAULT_ACTION_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_ACTION_PLUGINS"],
        ini: &[("defaults", "action_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/action', '/usr/share/ansible/plugins/action']",
    },
    BaseOption {
        name: "DEFAULT_ALLOW_UNSAFE_LOOKUPS",
        kind: "boolean",
        env: &[],
        ini: &[("defaults", "allow_unsafe_lookups")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_ASK_PASS",
        kind: "boolean",
        env: &["ANSIBLE_ASK_PASS"],
        ini: &[("defaults", "ask_pass")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_ASK_VAULT_PASS",
        kind: "boolean",
        env: &["ANSIBLE_ASK_VAULT_PASS"],
        ini: &[("defaults", "ask_vault_pass")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_BECOME",
        kind: "boolean",
        env: &["ANSIBLE_BECOME"],
        ini: &[("privilege_escalation", "become")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_BECOME_ASK_PASS",
        kind: "boolean",
        env: &["ANSIBLE_BECOME_ASK_PASS"],
        ini: &[("privilege_escalation", "become_ask_pass")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_BECOME_EXE",
        kind: "str",
        env: &["ANSIBLE_BECOME_EXE"],
        ini: &[("privilege_escalation", "become_exe")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_BECOME_FLAGS",
        kind: "str",
        env: &["ANSIBLE_BECOME_FLAGS"],
        ini: &[("privilege_escalation", "become_flags")],
        default_display: "",
    },
    BaseOption {
        name: "DEFAULT_BECOME_METHOD",
        kind: "str",
        env: &["ANSIBLE_BECOME_METHOD"],
        ini: &[("privilege_escalation", "become_method")],
        default_display: "sudo",
    },
    BaseOption {
        name: "DEFAULT_BECOME_USER",
        kind: "str",
        env: &["ANSIBLE_BECOME_USER"],
        ini: &[("privilege_escalation", "become_user")],
        default_display: "root",
    },
    BaseOption {
        name: "DEFAULT_CACHE_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_CACHE_PLUGINS"],
        ini: &[("defaults", "cache_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/cache', '/usr/share/ansible/plugins/cache']",
    },
    BaseOption {
        name: "DEFAULT_CALLBACK_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_CALLBACK_PLUGINS"],
        ini: &[("defaults", "callback_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/callback', '/usr/share/ansible/plugins/callback']",
    },
    BaseOption {
        name: "DEFAULT_CLICONF_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_CLICONF_PLUGINS"],
        ini: &[("defaults", "cliconf_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/cliconf', '/usr/share/ansible/plugins/cliconf']",
    },
    BaseOption {
        name: "DEFAULT_CONNECTION_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_CONNECTION_PLUGINS"],
        ini: &[("defaults", "connection_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/connection', '/usr/share/ansible/plugins/connection']",
    },
    BaseOption {
        name: "DEFAULT_DEBUG",
        kind: "boolean",
        env: &["ANSIBLE_DEBUG"],
        ini: &[("defaults", "debug")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_EXECUTABLE",
        kind: "str",
        env: &["ANSIBLE_EXECUTABLE"],
        ini: &[("defaults", "executable")],
        default_display: "/bin/sh",
    },
    BaseOption {
        name: "DEFAULT_FILTER_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_FILTER_PLUGINS"],
        ini: &[("defaults", "filter_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/filter', '/usr/share/ansible/plugins/filter']",
    },
    BaseOption {
        name: "DEFAULT_FORCE_HANDLERS",
        kind: "boolean",
        env: &["ANSIBLE_FORCE_HANDLERS"],
        ini: &[("defaults", "force_handlers")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_FORKS",
        kind: "integer",
        env: &["ANSIBLE_FORKS"],
        ini: &[("defaults", "forks")],
        default_display: "5",
    },
    BaseOption {
        name: "DEFAULT_GATHERING",
        kind: "str",
        env: &["ANSIBLE_GATHERING"],
        ini: &[("defaults", "gathering")],
        default_display: "implicit",
    },
    BaseOption {
        name: "DEFAULT_HASH_BEHAVIOUR",
        kind: "string",
        env: &["ANSIBLE_HASH_BEHAVIOUR"],
        ini: &[("defaults", "hash_behaviour")],
        default_display: "replace",
    },
    BaseOption {
        name: "DEFAULT_HOST_LIST",
        kind: "pathlist",
        env: &["ANSIBLE_INVENTORY"],
        ini: &[("defaults", "inventory")],
        default_display: "['/etc/ansible/hosts']",
    },
    BaseOption {
        name: "DEFAULT_HTTPAPI_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_HTTPAPI_PLUGINS"],
        ini: &[("defaults", "httpapi_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/httpapi', '/usr/share/ansible/plugins/httpapi']",
    },
    BaseOption {
        name: "DEFAULT_INTERNAL_POLL_INTERVAL",
        kind: "float",
        env: &[],
        ini: &[("defaults", "internal_poll_interval")],
        default_display: "0.001",
    },
    BaseOption {
        name: "DEFAULT_INVENTORY_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_INVENTORY_PLUGINS"],
        ini: &[("defaults", "inventory_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/inventory', '/usr/share/ansible/plugins/inventory']",
    },
    BaseOption {
        name: "DEFAULT_JINJA2_EXTENSIONS",
        kind: "list",
        env: &["ANSIBLE_JINJA2_EXTENSIONS"],
        ini: &[("defaults", "jinja2_extensions")],
        default_display: "[]",
    },
    BaseOption {
        name: "DEFAULT_JINJA2_NATIVE",
        kind: "boolean",
        env: &["ANSIBLE_JINJA2_NATIVE"],
        ini: &[("defaults", "jinja2_native")],
        default_display: "True",
    },
    BaseOption {
        name: "DEFAULT_KEEP_REMOTE_FILES",
        kind: "boolean",
        env: &["ANSIBLE_KEEP_REMOTE_FILES"],
        ini: &[("defaults", "keep_remote_files")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_LOAD_CALLBACK_PLUGINS",
        kind: "boolean",
        env: &["ANSIBLE_LOAD_CALLBACK_PLUGINS"],
        ini: &[("defaults", "bin_ansible_callbacks")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_LOCAL_TMP",
        kind: "tmppath",
        env: &["ANSIBLE_LOCAL_TEMP"],
        ini: &[("defaults", "local_tmp")],
        default_display: "{{ANSIBLE_HOME}}/tmp/ansible-local-{{PID}}{{RAND}}",
    },
    BaseOption {
        name: "DEFAULT_LOG_FILTER",
        kind: "list",
        env: &["ANSIBLE_LOG_FILTER"],
        ini: &[("defaults", "log_filter")],
        default_display: "[]",
    },
    BaseOption {
        name: "DEFAULT_LOG_PATH",
        kind: "path",
        env: &["ANSIBLE_LOG_PATH"],
        ini: &[("defaults", "log_path")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_LOOKUP_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_LOOKUP_PLUGINS"],
        ini: &[("defaults", "lookup_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/lookup', '/usr/share/ansible/plugins/lookup']",
    },
    BaseOption {
        name: "DEFAULT_MANAGED_STR",
        kind: "str",
        env: &[],
        ini: &[("defaults", "ansible_managed")],
        default_display: "Ansible managed",
    },
    BaseOption {
        name: "DEFAULT_MODULE_ARGS",
        kind: "str",
        env: &["ANSIBLE_MODULE_ARGS"],
        ini: &[("defaults", "module_args")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_MODULE_COMPRESSION",
        kind: "str",
        env: &[],
        ini: &[("defaults", "module_compression")],
        default_display: "ZIP_DEFLATED",
    },
    BaseOption {
        name: "DEFAULT_MODULE_NAME",
        kind: "str",
        env: &[],
        ini: &[("defaults", "module_name")],
        default_display: "command",
    },
    BaseOption {
        name: "DEFAULT_MODULE_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_LIBRARY"],
        ini: &[("defaults", "library")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/modules', '/usr/share/ansible/plugins/modules']",
    },
    BaseOption {
        name: "DEFAULT_MODULE_UTILS_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_MODULE_UTILS"],
        ini: &[("defaults", "module_utils")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/module_utils', '/usr/share/ansible/plugins/module_utils']",
    },
    BaseOption {
        name: "DEFAULT_NETCONF_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_NETCONF_PLUGINS"],
        ini: &[("defaults", "netconf_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/netconf', '/usr/share/ansible/plugins/netconf']",
    },
    BaseOption {
        name: "DEFAULT_NO_LOG",
        kind: "boolean",
        env: &["ANSIBLE_NO_LOG"],
        ini: &[("defaults", "no_log")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_NO_TARGET_SYSLOG",
        kind: "boolean",
        env: &["ANSIBLE_NO_TARGET_SYSLOG"],
        ini: &[("defaults", "no_target_syslog")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_NULL_REPRESENTATION",
        kind: "raw",
        env: &["ANSIBLE_NULL_REPRESENTATION"],
        ini: &[("defaults", "null_representation")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_POLL_INTERVAL",
        kind: "integer",
        env: &["ANSIBLE_POLL_INTERVAL"],
        ini: &[("defaults", "poll_interval")],
        default_display: "15",
    },
    BaseOption {
        name: "DEFAULT_PRIVATE_KEY_FILE",
        kind: "path",
        env: &["ANSIBLE_PRIVATE_KEY_FILE"],
        ini: &[("defaults", "private_key_file")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_PRIVATE_ROLE_VARS",
        kind: "boolean",
        env: &["ANSIBLE_PRIVATE_ROLE_VARS"],
        ini: &[("defaults", "private_role_vars")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_REMOTE_PORT",
        kind: "integer",
        env: &["ANSIBLE_REMOTE_PORT"],
        ini: &[("defaults", "remote_port")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_REMOTE_USER",
        kind: "str",
        env: &["ANSIBLE_REMOTE_USER"],
        ini: &[("defaults", "remote_user")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_ROLES_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_ROLES_PATH"],
        ini: &[("defaults", "roles_path")],
        default_display: "['{{ANSIBLE_HOME}}/roles', '/usr/share/ansible/roles', '/etc/ansible/roles']",
    },
    BaseOption {
        name: "DEFAULT_SELINUX_SPECIAL_FS",
        kind: "list",
        env: &["ANSIBLE_SELINUX_SPECIAL_FS"],
        ini: &[("selinux", "special_context_filesystems")],
        default_display: "['fuse', 'nfs', 'vboxsf', 'ramfs', '9p', 'vfat']",
    },
    BaseOption {
        name: "DEFAULT_STDOUT_CALLBACK",
        kind: "str",
        env: &["ANSIBLE_STDOUT_CALLBACK"],
        ini: &[("defaults", "stdout_callback")],
        default_display: "default",
    },
    BaseOption {
        name: "DEFAULT_STRATEGY",
        kind: "str",
        env: &["ANSIBLE_STRATEGY"],
        ini: &[("defaults", "strategy")],
        default_display: "linear",
    },
    BaseOption {
        name: "DEFAULT_STRATEGY_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_STRATEGY_PLUGINS"],
        ini: &[("defaults", "strategy_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/strategy', '/usr/share/ansible/plugins/strategy']",
    },
    BaseOption {
        name: "DEFAULT_SU",
        kind: "boolean",
        env: &["ANSIBLE_SU"],
        ini: &[("defaults", "su")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_SYSLOG_FACILITY",
        kind: "str",
        env: &["ANSIBLE_SYSLOG_FACILITY"],
        ini: &[("defaults", "syslog_facility")],
        default_display: "LOG_USER",
    },
    BaseOption {
        name: "DEFAULT_TERMINAL_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_TERMINAL_PLUGINS"],
        ini: &[("defaults", "terminal_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/terminal', '/usr/share/ansible/plugins/terminal']",
    },
    BaseOption {
        name: "DEFAULT_TEST_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_TEST_PLUGINS"],
        ini: &[("defaults", "test_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/test', '/usr/share/ansible/plugins/test']",
    },
    BaseOption {
        name: "DEFAULT_TIMEOUT",
        kind: "integer",
        env: &["ANSIBLE_TIMEOUT"],
        ini: &[("defaults", "timeout")],
        default_display: "10",
    },
    BaseOption {
        name: "DEFAULT_TRANSPORT",
        kind: "str",
        env: &["ANSIBLE_TRANSPORT"],
        ini: &[("defaults", "transport")],
        default_display: "ssh",
    },
    BaseOption {
        name: "DEFAULT_UNDEFINED_VAR_BEHAVIOR",
        kind: "boolean",
        env: &["ANSIBLE_ERROR_ON_UNDEFINED_VARS"],
        ini: &[("defaults", "error_on_undefined_vars")],
        default_display: "True",
    },
    BaseOption {
        name: "DEFAULT_VARS_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_VARS_PLUGINS"],
        ini: &[("defaults", "vars_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/vars', '/usr/share/ansible/plugins/vars']",
    },
    BaseOption {
        name: "DEFAULT_VAULT_ENCRYPT_IDENTITY",
        kind: "str",
        env: &["ANSIBLE_VAULT_ENCRYPT_IDENTITY"],
        ini: &[("defaults", "vault_encrypt_identity")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_VAULT_IDENTITY",
        kind: "str",
        env: &["ANSIBLE_VAULT_IDENTITY"],
        ini: &[("defaults", "vault_identity")],
        default_display: "default",
    },
    BaseOption {
        name: "DEFAULT_VAULT_IDENTITY_LIST",
        kind: "list",
        env: &["ANSIBLE_VAULT_IDENTITY_LIST"],
        ini: &[("defaults", "vault_identity_list")],
        default_display: "[]",
    },
    BaseOption {
        name: "DEFAULT_VAULT_ID_MATCH",
        kind: "str",
        env: &["ANSIBLE_VAULT_ID_MATCH"],
        ini: &[("defaults", "vault_id_match")],
        default_display: "False",
    },
    BaseOption {
        name: "DEFAULT_VAULT_PASSWORD_FILE",
        kind: "path",
        env: &["ANSIBLE_VAULT_PASSWORD_FILE"],
        ini: &[("defaults", "vault_password_file")],
        default_display: "None",
    },
    BaseOption {
        name: "DEFAULT_VERBOSITY",
        kind: "integer",
        env: &["ANSIBLE_VERBOSITY"],
        ini: &[("defaults", "verbosity")],
        default_display: "0",
    },
    BaseOption {
        name: "DEPRECATION_WARNINGS",
        kind: "boolean",
        env: &["ANSIBLE_DEPRECATION_WARNINGS"],
        ini: &[("defaults", "deprecation_warnings")],
        default_display: "True",
    },
    BaseOption {
        name: "DEVEL_WARNING",
        kind: "boolean",
        env: &["ANSIBLE_DEVEL_WARNING"],
        ini: &[("defaults", "devel_warning")],
        default_display: "True",
    },
    BaseOption {
        name: "DIFF_ALWAYS",
        kind: "bool",
        env: &["ANSIBLE_DIFF_ALWAYS"],
        ini: &[("diff", "always")],
        default_display: "False",
    },
    BaseOption {
        name: "DIFF_CONTEXT",
        kind: "integer",
        env: &["ANSIBLE_DIFF_CONTEXT"],
        ini: &[("diff", "context")],
        default_display: "3",
    },
    BaseOption {
        name: "DISPLAY_ARGS_TO_STDOUT",
        kind: "boolean",
        env: &["ANSIBLE_DISPLAY_ARGS_TO_STDOUT"],
        ini: &[("defaults", "display_args_to_stdout")],
        default_display: "False",
    },
    BaseOption {
        name: "DISPLAY_SKIPPED_HOSTS",
        kind: "boolean",
        env: &["ANSIBLE_DISPLAY_SKIPPED_HOSTS"],
        ini: &[("defaults", "display_skipped_hosts")],
        default_display: "True",
    },
    BaseOption {
        name: "DISPLAY_TRACEBACK",
        kind: "list",
        env: &["ANSIBLE_DISPLAY_TRACEBACK"],
        ini: &[("defaults", "display_traceback")],
        default_display: "['never']",
    },
    BaseOption {
        name: "DOCSITE_ROOT_URL",
        kind: "str",
        env: &[],
        ini: &[("defaults", "docsite_root_url")],
        default_display: "https://docs.ansible.com/ansible-core/",
    },
    BaseOption {
        name: "DOC_FRAGMENT_PLUGIN_PATH",
        kind: "pathspec",
        env: &["ANSIBLE_DOC_FRAGMENT_PLUGINS"],
        ini: &[("defaults", "doc_fragment_plugins")],
        default_display: "['{{ANSIBLE_HOME}}/plugins/doc_fragments', '/usr/share/ansible/plugins/doc_fragments']",
    },
    BaseOption {
        name: "DUPLICATE_YAML_DICT_KEY",
        kind: "string",
        env: &["ANSIBLE_DUPLICATE_YAML_DICT_KEY"],
        ini: &[("defaults", "duplicate_dict_key")],
        default_display: "warn",
    },
    BaseOption {
        name: "EDITOR",
        kind: "str",
        env: &["ANSIBLE_EDITOR", "EDITOR"],
        ini: &[("defaults", "editor")],
        default_display: "vi",
    },
    BaseOption {
        name: "ENABLE_TASK_DEBUGGER",
        kind: "boolean",
        env: &["ANSIBLE_ENABLE_TASK_DEBUGGER"],
        ini: &[("defaults", "enable_task_debugger")],
        default_display: "False",
    },
    BaseOption {
        name: "ERROR_ON_MISSING_HANDLER",
        kind: "boolean",
        env: &["ANSIBLE_ERROR_ON_MISSING_HANDLER"],
        ini: &[("defaults", "error_on_missing_handler")],
        default_display: "True",
    },
    BaseOption {
        name: "FACTS_MODULES",
        kind: "list",
        env: &["ANSIBLE_FACTS_MODULES"],
        ini: &[("defaults", "facts_modules")],
        default_display: "['smart']",
    },
    BaseOption {
        name: "GALAXY_CACHE_DIR",
        kind: "path",
        env: &["ANSIBLE_GALAXY_CACHE_DIR"],
        ini: &[("galaxy", "cache_dir")],
        default_display: "{{ANSIBLE_HOME}}/galaxy_cache",
    },
    BaseOption {
        name: "GALAXY_COLLECTIONS_PATH_WARNING",
        kind: "bool",
        env: &["ANSIBLE_GALAXY_COLLECTIONS_PATH_WARNING"],
        ini: &[("galaxy", "collections_path_warning")],
        default_display: "True",
    },
    BaseOption {
        name: "GALAXY_COLLECTION_IMPORT_POLL_FACTOR",
        kind: "float",
        env: &["ANSIBLE_GALAXY_COLLECTION_IMPORT_POLL_FACTOR"],
        ini: &[],
        default_display: "1.5",
    },
    BaseOption {
        name: "GALAXY_COLLECTION_IMPORT_POLL_INTERVAL",
        kind: "float",
        env: &["ANSIBLE_GALAXY_COLLECTION_IMPORT_POLL_INTERVAL"],
        ini: &[],
        default_display: "2.0",
    },
    BaseOption {
        name: "GALAXY_COLLECTION_SKELETON",
        kind: "path",
        env: &["ANSIBLE_GALAXY_COLLECTION_SKELETON"],
        ini: &[("galaxy", "collection_skeleton")],
        default_display: "None",
    },
    BaseOption {
        name: "GALAXY_COLLECTION_SKELETON_IGNORE",
        kind: "list",
        env: &["ANSIBLE_GALAXY_COLLECTION_SKELETON_IGNORE"],
        ini: &[("galaxy", "collection_skeleton_ignore")],
        default_display: "['^.git$', '^.*/.git_keep$']",
    },
    BaseOption {
        name: "GALAXY_DISABLE_GPG_VERIFY",
        kind: "bool",
        env: &["ANSIBLE_GALAXY_DISABLE_GPG_VERIFY"],
        ini: &[("galaxy", "disable_gpg_verify")],
        default_display: "False",
    },
    BaseOption {
        name: "GALAXY_DISPLAY_PROGRESS",
        kind: "bool",
        env: &["ANSIBLE_GALAXY_DISPLAY_PROGRESS"],
        ini: &[("galaxy", "display_progress")],
        default_display: "None",
    },
    BaseOption {
        name: "GALAXY_GPG_KEYRING",
        kind: "path",
        env: &["ANSIBLE_GALAXY_GPG_KEYRING"],
        ini: &[("galaxy", "gpg_keyring")],
        default_display: "None",
    },
    BaseOption {
        name: "GALAXY_IGNORE_CERTS",
        kind: "boolean",
        env: &["ANSIBLE_GALAXY_IGNORE"],
        ini: &[("galaxy", "ignore_certs")],
        default_display: "None",
    },
    BaseOption {
        name: "GALAXY_IGNORE_INVALID_SIGNATURE_STATUS_CODES",
        kind: "list",
        env: &["ANSIBLE_GALAXY_IGNORE_SIGNATURE_STATUS_CODES"],
        ini: &[("galaxy", "ignore_signature_status_codes")],
        default_display: "None",
    },
    BaseOption {
        name: "GALAXY_REQUIRED_VALID_SIGNATURE_COUNT",
        kind: "str",
        env: &["ANSIBLE_GALAXY_REQUIRED_VALID_SIGNATURE_COUNT"],
        ini: &[("galaxy", "required_valid_signature_count")],
        default_display: "1",
    },
    BaseOption {
        name: "GALAXY_ROLE_SKELETON",
        kind: "path",
        env: &["ANSIBLE_GALAXY_ROLE_SKELETON"],
        ini: &[("galaxy", "role_skeleton")],
        default_display: "None",
    },
    BaseOption {
        name: "GALAXY_ROLE_SKELETON_IGNORE",
        kind: "list",
        env: &["ANSIBLE_GALAXY_ROLE_SKELETON_IGNORE"],
        ini: &[("galaxy", "role_skeleton_ignore")],
        default_display: "['^.git$', '^.*/.git_keep$']",
    },
    BaseOption {
        name: "GALAXY_SERVER",
        kind: "str",
        env: &["ANSIBLE_GALAXY_SERVER"],
        ini: &[("galaxy", "server")],
        default_display: "https://galaxy.ansible.com",
    },
    BaseOption {
        name: "GALAXY_SERVER_LIST",
        kind: "list",
        env: &["ANSIBLE_GALAXY_SERVER_LIST"],
        ini: &[("galaxy", "server_list")],
        default_display: "None",
    },
    BaseOption {
        name: "GALAXY_SERVER_TIMEOUT",
        kind: "int",
        env: &["ANSIBLE_GALAXY_SERVER_TIMEOUT"],
        ini: &[("galaxy", "server_timeout")],
        default_display: "60",
    },
    BaseOption {
        name: "GALAXY_TOKEN_PATH",
        kind: "path",
        env: &["ANSIBLE_GALAXY_TOKEN_PATH"],
        ini: &[("galaxy", "token_path")],
        default_display: "{{ANSIBLE_HOME}}/galaxy_token",
    },
    BaseOption {
        name: "HOST_KEY_CHECKING",
        kind: "boolean",
        env: &["ANSIBLE_HOST_KEY_CHECKING"],
        ini: &[("defaults", "host_key_checking")],
        default_display: "True",
    },
    BaseOption {
        name: "HOST_PATTERN_MISMATCH",
        kind: "str",
        env: &["ANSIBLE_HOST_PATTERN_MISMATCH"],
        ini: &[("inventory", "host_pattern_mismatch")],
        default_display: "warning",
    },
    BaseOption {
        name: "INJECT_FACTS_AS_VARS",
        kind: "boolean",
        env: &["ANSIBLE_INJECT_FACT_VARS"],
        ini: &[("defaults", "inject_facts_as_vars")],
        default_display: "True",
    },
    BaseOption {
        name: "INJECT_INVOCATION",
        kind: "boolean",
        env: &["ANSIBLE_INJECT_INVOCATION"],
        ini: &[("defaults", "inject_invocation")],
        default_display: "False",
    },
    BaseOption {
        name: "INTERPRETER_PYTHON",
        kind: "str",
        env: &["ANSIBLE_PYTHON_INTERPRETER"],
        ini: &[("defaults", "interpreter_python")],
        default_display: "auto",
    },
    BaseOption {
        name: "INTERPRETER_PYTHON_FALLBACK",
        kind: "list",
        env: &[],
        ini: &[],
        default_display: "['python3.15', 'python3.14', 'python3.13', 'python3.12', 'python3.11', 'python3.10', 'python3.9', '/usr/bin/python3', 'python3']",
    },
    BaseOption {
        name: "INVALID_TASK_ATTRIBUTE_FAILED",
        kind: "boolean",
        env: &["ANSIBLE_INVALID_TASK_ATTRIBUTE_FAILED"],
        ini: &[("defaults", "invalid_task_attribute_failed")],
        default_display: "True",
    },
    BaseOption {
        name: "INVENTORY_ANY_UNPARSED_IS_FAILED",
        kind: "boolean",
        env: &["ANSIBLE_INVENTORY_ANY_UNPARSED_IS_FAILED"],
        ini: &[("inventory", "any_unparsed_is_failed")],
        default_display: "False",
    },
    BaseOption {
        name: "INVENTORY_ENABLED",
        kind: "list",
        env: &["ANSIBLE_INVENTORY_ENABLED"],
        ini: &[("inventory", "enable_plugins")],
        default_display: "['host_list', 'script', 'auto', 'yaml', 'ini', 'toml']",
    },
    BaseOption {
        name: "INVENTORY_EXPORT",
        kind: "bool",
        env: &["ANSIBLE_INVENTORY_EXPORT"],
        ini: &[("inventory", "export")],
        default_display: "False",
    },
    BaseOption {
        name: "INVENTORY_IGNORE_EXTS",
        kind: "list",
        env: &["ANSIBLE_INVENTORY_IGNORE"],
        ini: &[
            ("defaults", "inventory_ignore_extensions"),
            ("inventory", "ignore_extensions"),
        ],
        default_display: "['.pyc', '.pyo', '.swp', '.bak', '~', '.rpm', '.md', '.txt', '.rst', '.orig', '.cfg', '.retry']",
    },
    BaseOption {
        name: "INVENTORY_IGNORE_PATTERNS",
        kind: "list",
        env: &["ANSIBLE_INVENTORY_IGNORE_REGEX"],
        ini: &[
            ("defaults", "inventory_ignore_patterns"),
            ("inventory", "ignore_patterns"),
        ],
        default_display: "[]",
    },
    BaseOption {
        name: "INVENTORY_UNPARSED_IS_FAILED",
        kind: "bool",
        env: &["ANSIBLE_INVENTORY_UNPARSED_FAILED"],
        ini: &[("inventory", "unparsed_is_failed")],
        default_display: "False",
    },
    BaseOption {
        name: "INVENTORY_UNPARSED_WARNING",
        kind: "boolean",
        env: &["ANSIBLE_INVENTORY_UNPARSED_WARNING"],
        ini: &[("inventory", "inventory_unparsed_warning")],
        default_display: "True",
    },
    BaseOption {
        name: "LOCALHOST_WARNING",
        kind: "boolean",
        env: &["ANSIBLE_LOCALHOST_WARNING"],
        ini: &[("defaults", "localhost_warning")],
        default_display: "True",
    },
    BaseOption {
        name: "LOG_VERBOSITY",
        kind: "int",
        env: &["ANSIBLE_LOG_VERBOSITY"],
        ini: &[("defaults", "log_verbosity")],
        default_display: "None",
    },
    BaseOption {
        name: "MAX_FILE_SIZE_FOR_DIFF",
        kind: "int",
        env: &["ANSIBLE_MAX_DIFF_SIZE"],
        ini: &[("defaults", "max_diff_size")],
        default_display: "104448",
    },
    BaseOption {
        name: "MODULE_IGNORE_EXTS",
        kind: "list",
        env: &["ANSIBLE_MODULE_IGNORE_EXTS"],
        ini: &[("defaults", "module_ignore_exts")],
        default_display: "['.pyc', '.pyo', '.swp', '.bak', '~', '.rpm', '.md', '.txt', '.rst', '.yaml', '.yml', '.ini']",
    },
    BaseOption {
        name: "MODULE_STRICT_UTF8_RESPONSE",
        kind: "bool",
        env: &["ANSIBLE_MODULE_STRICT_UTF8_RESPONSE"],
        ini: &[("defaults", "module_strict_utf8_response")],
        default_display: "True",
    },
    BaseOption {
        name: "NETCONF_SSH_CONFIG",
        kind: "str",
        env: &["ANSIBLE_NETCONF_SSH_CONFIG"],
        ini: &[("netconf_connection", "ssh_config")],
        default_display: "None",
    },
    BaseOption {
        name: "NETWORK_GROUP_MODULES",
        kind: "list",
        env: &["ANSIBLE_NETWORK_GROUP_MODULES"],
        ini: &[("defaults", "network_group_modules")],
        default_display: "['eos', 'nxos', 'ios', 'iosxr', 'junos', 'enos', 'ce', 'vyos', 'sros', 'dellos9', 'dellos10', 'dellos6', 'asa', 'aruba', 'aireos', 'bigip', 'ironware', 'onyx', 'netconf', 'exos', 'voss', 'slxos']",
    },
    BaseOption {
        name: "OLD_PLUGIN_CACHE_CLEARING",
        kind: "boolean",
        env: &["ANSIBLE_OLD_PLUGIN_CACHE_CLEAR"],
        ini: &[("defaults", "old_plugin_cache_clear")],
        default_display: "False",
    },
    BaseOption {
        name: "PAGER",
        kind: "str",
        env: &["ANSIBLE_PAGER", "PAGER"],
        ini: &[("defaults", "pager")],
        default_display: "less",
    },
    BaseOption {
        name: "PERSISTENT_COMMAND_TIMEOUT",
        kind: "int",
        env: &["ANSIBLE_PERSISTENT_COMMAND_TIMEOUT"],
        ini: &[("persistent_connection", "command_timeout")],
        default_display: "30",
    },
    BaseOption {
        name: "PERSISTENT_CONNECT_RETRY_TIMEOUT",
        kind: "integer",
        env: &["ANSIBLE_PERSISTENT_CONNECT_RETRY_TIMEOUT"],
        ini: &[("persistent_connection", "connect_retry_timeout")],
        default_display: "15",
    },
    BaseOption {
        name: "PERSISTENT_CONNECT_TIMEOUT",
        kind: "integer",
        env: &["ANSIBLE_PERSISTENT_CONNECT_TIMEOUT"],
        ini: &[("persistent_connection", "connect_timeout")],
        default_display: "30",
    },
    BaseOption {
        name: "PERSISTENT_CONTROL_PATH_DIR",
        kind: "path",
        env: &["ANSIBLE_PERSISTENT_CONTROL_PATH_DIR"],
        ini: &[("persistent_connection", "control_path_dir")],
        default_display: "{{ANSIBLE_HOME}}/pc",
    },
    BaseOption {
        name: "PLAYBOOK_DIR",
        kind: "path",
        env: &["ANSIBLE_PLAYBOOK_DIR"],
        ini: &[("defaults", "playbook_dir")],
        default_display: "None",
    },
    BaseOption {
        name: "PLAYBOOK_VARS_ROOT",
        kind: "str",
        env: &["ANSIBLE_PLAYBOOK_VARS_ROOT"],
        ini: &[("defaults", "playbook_vars_root")],
        default_display: "top",
    },
    BaseOption {
        name: "PLUGIN_FILTERS_CFG",
        kind: "path",
        env: &[],
        ini: &[("defaults", "plugin_filters_cfg")],
        default_display: "None",
    },
    BaseOption {
        name: "PYTHON_MODULE_RLIMIT_NOFILE",
        kind: "str",
        env: &["ANSIBLE_PYTHON_MODULE_RLIMIT_NOFILE"],
        ini: &[("defaults", "python_module_rlimit_nofile")],
        default_display: "0",
    },
    BaseOption {
        name: "RETRY_FILES_ENABLED",
        kind: "bool",
        env: &["ANSIBLE_RETRY_FILES_ENABLED"],
        ini: &[("defaults", "retry_files_enabled")],
        default_display: "False",
    },
    BaseOption {
        name: "RETRY_FILES_SAVE_PATH",
        kind: "path",
        env: &["ANSIBLE_RETRY_FILES_SAVE_PATH"],
        ini: &[("defaults", "retry_files_save_path")],
        default_display: "None",
    },
    BaseOption {
        name: "RUN_VARS_PLUGINS",
        kind: "str",
        env: &["ANSIBLE_RUN_VARS_PLUGINS"],
        ini: &[("defaults", "run_vars_plugins")],
        default_display: "demand",
    },
    BaseOption {
        name: "SHOW_CUSTOM_STATS",
        kind: "bool",
        env: &["ANSIBLE_SHOW_CUSTOM_STATS"],
        ini: &[("defaults", "show_custom_stats")],
        default_display: "False",
    },
    BaseOption {
        name: "SSH_AGENT",
        kind: "string",
        env: &["ANSIBLE_SSH_AGENT"],
        ini: &[("connection", "ssh_agent")],
        default_display: "none",
    },
    BaseOption {
        name: "SSH_AGENT_EXECUTABLE",
        kind: "str",
        env: &["ANSIBLE_SSH_AGENT_EXECUTABLE"],
        ini: &[("connection", "ssh_agent_executable")],
        default_display: "ssh-agent",
    },
    BaseOption {
        name: "SSH_AGENT_KEY_LIFETIME",
        kind: "int",
        env: &["ANSIBLE_SSH_AGENT_KEY_LIFETIME"],
        ini: &[("connection", "ssh_agent_key_lifetime")],
        default_display: "None",
    },
    BaseOption {
        name: "STRING_TYPE_FILTERS",
        kind: "list",
        env: &["ANSIBLE_STRING_TYPE_FILTERS"],
        ini: &[("jinja2", "dont_type_filters")],
        default_display: "['string', 'to_json', 'to_nice_json', 'to_yaml', 'to_nice_yaml', 'ppretty', 'json']",
    },
    BaseOption {
        name: "SYSTEM_WARNINGS",
        kind: "boolean",
        env: &["ANSIBLE_SYSTEM_WARNINGS"],
        ini: &[("defaults", "system_warnings")],
        default_display: "True",
    },
    BaseOption {
        name: "TAGS_RUN",
        kind: "list",
        env: &["ANSIBLE_RUN_TAGS"],
        ini: &[("tags", "run")],
        default_display: "[]",
    },
    BaseOption {
        name: "TAGS_SKIP",
        kind: "list",
        env: &["ANSIBLE_SKIP_TAGS"],
        ini: &[("tags", "skip")],
        default_display: "[]",
    },
    BaseOption {
        name: "TARGET_LOG_INFO",
        kind: "str",
        env: &["ANSIBLE_TARGET_LOG_INFO"],
        ini: &[("defaults", "target_log_info")],
        default_display: "None",
    },
    BaseOption {
        name: "TASK_DEBUGGER_IGNORE_ERRORS",
        kind: "boolean",
        env: &["ANSIBLE_TASK_DEBUGGER_IGNORE_ERRORS"],
        ini: &[("defaults", "task_debugger_ignore_errors")],
        default_display: "True",
    },
    BaseOption {
        name: "TASK_TIMEOUT",
        kind: "integer",
        env: &["ANSIBLE_TASK_TIMEOUT"],
        ini: &[("defaults", "task_timeout")],
        default_display: "0",
    },
    BaseOption {
        name: "TRANSFORM_INVALID_GROUP_CHARS",
        kind: "string",
        env: &["ANSIBLE_TRANSFORM_INVALID_GROUP_CHARS"],
        ini: &[("defaults", "force_valid_group_names")],
        default_display: "never",
    },
    BaseOption {
        name: "USE_PERSISTENT_CONNECTIONS",
        kind: "boolean",
        env: &["ANSIBLE_USE_PERSISTENT_CONNECTIONS"],
        ini: &[("defaults", "use_persistent_connections")],
        default_display: "False",
    },
    BaseOption {
        name: "VALIDATE_ACTION_GROUP_METADATA",
        kind: "bool",
        env: &["ANSIBLE_VALIDATE_ACTION_GROUP_METADATA"],
        ini: &[("defaults", "validate_action_group_metadata")],
        default_display: "True",
    },
    BaseOption {
        name: "VARIABLE_PLUGINS_ENABLED",
        kind: "list",
        env: &["ANSIBLE_VARS_ENABLED"],
        ini: &[("defaults", "vars_plugins_enabled")],
        default_display: "['host_group_vars']",
    },
    BaseOption {
        name: "VARIABLE_PRECEDENCE",
        kind: "list",
        env: &["ANSIBLE_PRECEDENCE"],
        ini: &[("defaults", "precedence")],
        default_display: "['all_inventory', 'groups_inventory', 'all_plugins_inventory', 'all_plugins_play', 'groups_plugins_inventory', 'groups_plugins_play']",
    },
    BaseOption {
        name: "VAULT_ENCRYPT_SALT",
        kind: "str",
        env: &["ANSIBLE_VAULT_ENCRYPT_SALT"],
        ini: &[("defaults", "vault_encrypt_salt")],
        default_display: "None",
    },
    BaseOption {
        name: "VERBOSE_TO_STDERR",
        kind: "bool",
        env: &["ANSIBLE_VERBOSE_TO_STDERR"],
        ini: &[("defaults", "verbose_to_stderr")],
        default_display: "False",
    },
    BaseOption {
        name: "WIN_ASYNC_STARTUP_TIMEOUT",
        kind: "integer",
        env: &["ANSIBLE_WIN_ASYNC_STARTUP_TIMEOUT"],
        ini: &[("defaults", "win_async_startup_timeout")],
        default_display: "5",
    },
    BaseOption {
        name: "WORKER_SESSION_ISOLATION",
        kind: "boolean",
        env: &["ANSIBLE_WORKER_SESSION_ISOLATION"],
        ini: &[("defaults", "worker_session_isolation")],
        default_display: "True",
    },
    BaseOption {
        name: "WORKER_SHUTDOWN_POLL_COUNT",
        kind: "integer",
        env: &["ANSIBLE_WORKER_SHUTDOWN_POLL_COUNT"],
        ini: &[],
        default_display: "0",
    },
    BaseOption {
        name: "WORKER_SHUTDOWN_POLL_DELAY",
        kind: "float",
        env: &["ANSIBLE_WORKER_SHUTDOWN_POLL_DELAY"],
        ini: &[],
        default_display: "0.1",
    },
    BaseOption {
        name: "YAML_FILENAME_EXTENSIONS",
        kind: "list",
        env: &["ANSIBLE_YAML_FILENAME_EXT"],
        ini: &[("defaults", "yaml_valid_extensions")],
        default_display: "['.yml', '.yaml', '.json']",
    },
    BaseOption {
        name: "_ANSIBALLZ_COVERAGE_CONFIG",
        kind: "str",
        env: &["_ANSIBLE_ANSIBALLZ_COVERAGE_CONFIG"],
        ini: &[],
        default_display: "None",
    },
    BaseOption {
        name: "_ANSIBALLZ_DEBUGPY_CONFIG",
        kind: "str",
        env: &["_ANSIBLE_ANSIBALLZ_DEBUGPY_CONFIG"],
        ini: &[],
        default_display: "None",
    },
    BaseOption {
        name: "_ANSIBALLZ_PWSH_COMPRESSION",
        kind: "boolean",
        env: &["_ANSIBLE_ANSIBALLZ_PWSH_COMPRESSION"],
        ini: &[],
        default_display: "True",
    },
    BaseOption {
        name: "_ANSIBALLZ_PYDEVD_CONFIG",
        kind: "str",
        env: &["_ANSIBLE_ANSIBALLZ_PYDEVD_CONFIG"],
        ini: &[],
        default_display: "None",
    },
    BaseOption {
        name: "_ANSIBLE_CONNECTION_PATH",
        kind: "path",
        env: &["_ANSIBLE_CONNECTION_PATH"],
        ini: &[],
        default_display: "None",
    },
    BaseOption {
        name: "_CALLBACK_DISPATCH_ERROR_BEHAVIOR",
        kind: "choices",
        env: &["_ANSIBLE_CALLBACK_DISPATCH_ERROR_BEHAVIOR"],
        ini: &[],
        default_display: "warning",
    },
    BaseOption {
        name: "_MODULE_METADATA",
        kind: "boolean",
        env: &["_ANSIBLE_MODULE_METADATA"],
        ini: &[],
        default_display: "False",
    },
    BaseOption {
        name: "_SECRETS_INPUT_FILES",
        kind: "pathlist",
        env: &["_ANSIBLE_SECRETS_INPUT_FILES"],
        ini: &[],
        default_display: "[]",
    },
    BaseOption {
        name: "_TEMPLAR_SANDBOX_MODE",
        kind: "choices",
        env: &["_ANSIBLE_TEMPLAR_SANDBOX_MODE"],
        ini: &[],
        default_display: "default",
    },
    BaseOption {
        name: "_TEMPLAR_UNKNOWN_TYPE_CONVERSION",
        kind: "choices",
        env: &["_ANSIBLE_TEMPLAR_UNKNOWN_TYPE_CONVERSION"],
        ini: &[],
        default_display: "warning",
    },
    BaseOption {
        name: "_TEMPLAR_UNKNOWN_TYPE_ENCOUNTERED",
        kind: "choices",
        env: &["_ANSIBLE_TEMPLAR_UNKNOWN_TYPE_ENCOUNTERED"],
        ini: &[],
        default_display: "ignore",
    },
    BaseOption {
        name: "_TEMPLAR_UNTRUSTED_TEMPLATE_BEHAVIOR",
        kind: "choices",
        env: &["_ANSIBLE_TEMPLAR_UNTRUSTED_TEMPLATE_BEHAVIOR"],
        ini: &[],
        default_display: "ignore",
    },
];

use std::collections::HashMap;
use std::path::Path;

fn pybool(b: bool) -> String {
    if b { "True".into() } else { "False".into() }
}

fn pyrepr(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn pylist(parts: &[String]) -> String {
    format!(
        "[{}]",
        parts
            .iter()
            .map(|p| pyrepr(p))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn expand_path(raw: &str) -> String {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix("~/") {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
        return format!("{home}/{rest}");
    }
    if s == "~" {
        return std::env::var("HOME").unwrap_or_else(|_| "/root".into());
    }
    s.to_string()
}

fn format_list(raw: &str) -> String {
    let parts: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    pylist(&parts)
}

pub fn format_override(name: &str, kind: &str, raw: &str) -> String {
    match kind {
        "boolean" | "bool" => pybool(crate::config::truthy(raw)),
        "integer" | "int" => raw
            .trim()
            .parse::<i64>()
            .map(|v| v.to_string())
            .unwrap_or_else(|_| raw.trim().to_string()),
        "float" => raw
            .trim()
            .parse::<f64>()
            .map(|v| {
                if v.fract() == 0.0 {
                    format!("{v:.1}")
                } else {
                    v.to_string()
                }
            })
            .unwrap_or_else(|_| raw.trim().to_string()),
        "list" => format_list(raw),
        "pathspec" => {
            let parts: Vec<String> = raw
                .split(':')
                .map(expand_path)
                .filter(|s| !s.is_empty())
                .collect();
            pylist(&parts)
        }
        "pathlist" => {
            if name == "_SECRETS_INPUT_FILES" {
                let parts: Vec<String> = raw
                    .split(',')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(crate::secrets::resolve_path)
                    .collect();
                pylist(&parts)
            } else {
                pylist(&[expand_path(raw)])
            }
        }
        "path" => expand_path(raw),
        "tmppath" => {
            let base = expand_path(raw);
            let base = base.trim_end_matches('/');
            format!(
                "{base}/ansible-local-{}{}",
                std::process::id(),
                random_suffix()
            )
        }
        _ => raw.to_string(),
    }
}

pub fn effective_ansible_home(ini: &HashMap<(String, String), String>) -> String {
    if let Ok(v) = std::env::var("ANSIBLE_HOME")
        && !v.is_empty()
    {
        return expand_path(&v);
    }
    if let Some(v) = ini.get(&("defaults".into(), "home".into())) {
        return expand_path(v);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
    format!("{home}/.ansible")
}

pub fn random_suffix() -> String {
    // Similar to ansible's tempfile._RandomNameSequence: 8 chars from
    // [a-z0-9_], seeded independently per process.
    let mut x = std::process::id() as u64
        ^ std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
    let chars = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    let mut s = String::with_capacity(8);
    for _ in 0..8 {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        s.push(chars[((x >> 33) % chars.len() as u64) as usize] as char);
    }
    s
}

pub fn render_default(template: &str, ini: &HashMap<(String, String), String>) -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".into());
    let ah = effective_ansible_home(ini);
    let mut v = template
        .replace("{{ANSIBLE_HOME}}", &ah)
        .replace("{{HOME}}", &home);
    if v.contains("{{PID}}{{RAND}}") {
        v = v.replace(
            "{{PID}}{{RAND}}",
            &format!("{}{}", std::process::id(), random_suffix()),
        );
    }
    v
}

pub struct OptionSpec<'a> {
    pub name: &'a str,
    pub kind: &'a str,
    pub origin: &'a str,
    pub default_display: &'a str,
    pub env: &'a [&'a str],
    pub ini: &'a [(&'a str, &'a str)],
}

pub fn resolve_option(
    spec: &OptionSpec<'_>,
    ini: &HashMap<(String, String), String>,
    cfg_path: Option<&Path>,
) -> (String, String) {
    let mut source = spec.origin.to_string();
    let mut raw: Option<String> = None;
    for var in spec.env {
        if let Ok(v) = std::env::var(var)
            && !v.is_empty()
        {
            source = format!("env: {var}");
            raw = Some(v);
        }
    }
    if raw.is_none() {
        for (sec, key) in spec.ini {
            if let Some(v) = ini.get(&(sec.to_string(), key.to_string())) {
                source = cfg_path
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "default".into());
                raw = Some(v.clone());
            }
        }
    }
    let value = if let Some(r) = raw {
        format_override(spec.name, spec.kind, &r)
    } else {
        render_default(spec.default_display, ini)
    };
    (source, value)
}

pub fn base_entries(
    ini: &HashMap<(String, String), String>,
    cfg_path: Option<&Path>,
) -> Vec<(String, String, String)> {
    let mut out = Vec::with_capacity(BASE_OPTIONS.len());
    for opt in BASE_OPTIONS {
        if opt.name == "CONFIG_FILE" {
            out.push((
                "CONFIG_FILE()".to_string(),
                String::new(),
                cfg_path
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "None".into()),
            ));
            continue;
        }
        let (source, value) = resolve_option(
            &OptionSpec {
                name: opt.name,
                kind: opt.kind,
                origin: "default",
                default_display: opt.default_display,
                env: opt.env,
                ini: opt.ini,
            },
            ini,
            cfg_path,
        );
        out.push((opt.name.to_string(), source, value));
    }
    out
}
