//! Plugin configuration sections for `config dump`, generated from ansible-core 2.22
//! `ansible-config dump --type all --format json`.

pub struct PluginOption {
    pub name: &'static str,
    pub origin: &'static str,
    pub display: &'static str,
}
pub struct Plugin {
    pub name: &'static str,
    pub options: &'static [PluginOption],
}
pub struct Section {
    pub title: &'static str,
    pub cli: &'static str,
    pub plugins: &'static [Plugin],
}

static PLUGINS_GALAXY_SERVERS: &[Plugin] = &[];

static PLUGINS_BECOME: &[Plugin] = &[
    Plugin {
        name: "runas",
        options: &[
            PluginOption {
                name: "become_flags",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "become_pass",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "become_user",
                origin: "REQUIRED",
                display: "None",
            },
        ],
    },
    Plugin {
        name: "su",
        options: &[
            PluginOption {
                name: "become_exe",
                origin: "default",
                display: "su",
            },
            PluginOption {
                name: "become_flags",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "become_pass",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "become_user",
                origin: "default",
                display: "root",
            },
            PluginOption {
                name: "prompt_l10n",
                origin: "default",
                display: "[]",
            },
        ],
    },
    Plugin {
        name: "sudo",
        options: &[
            PluginOption {
                name: "become_exe",
                origin: "default",
                display: "sudo",
            },
            PluginOption {
                name: "become_flags",
                origin: "default",
                display: "-H -S -n",
            },
            PluginOption {
                name: "become_pass",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "become_user",
                origin: "default",
                display: "root",
            },
            PluginOption {
                name: "sudo_chdir",
                origin: "default",
                display: "None",
            },
        ],
    },
];

static PLUGINS_CACHE: &[Plugin] = &[Plugin {
    name: "jsonfile",
    options: &[
        PluginOption {
            name: "_prefix",
            origin: "default",
            display: "None",
        },
        PluginOption {
            name: "_timeout",
            origin: "default",
            display: "86400",
        },
        PluginOption {
            name: "_uri",
            origin: "REQUIRED",
            display: "None",
        },
        PluginOption {
            name: "persist_metadata",
            origin: "default",
            display: "True",
        },
    ],
}];

static PLUGINS_CALLBACK: &[Plugin] = &[
    Plugin {
        name: "default",
        options: &[
            PluginOption {
                name: "check_mode_markers",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "display_failed_stderr",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "display_included_hosts",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "display_ok_hosts",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "display_skipped_hosts",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "pretty_results",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "result_format",
                origin: "default",
                display: "json",
            },
            PluginOption {
                name: "result_indentation",
                origin: "default",
                display: "4",
            },
            PluginOption {
                name: "result_yaml_line_width",
                origin: "default",
                display: "default",
            },
            PluginOption {
                name: "show_custom_stats",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "show_per_host_start",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "show_task_path_on_failure",
                origin: "default",
                display: "False",
            },
        ],
    },
    Plugin {
        name: "junit",
        options: &[
            PluginOption {
                name: "fail_on_change",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "fail_on_ignore",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "hide_task_arguments",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "include_setup_tasks_in_report",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "output_dir",
                origin: "default",
                display: "~/.ansible.log",
            },
            PluginOption {
                name: "replace_out_of_tree_path",
                origin: "default",
                display: "none",
            },
            PluginOption {
                name: "task_class",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "task_relative_path",
                origin: "default",
                display: "none",
            },
            PluginOption {
                name: "test_case_prefix",
                origin: "default",
                display: "<empty>",
            },
        ],
    },
    Plugin {
        name: "minimal",
        options: &[
            PluginOption {
                name: "pretty_results",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "result_format",
                origin: "default",
                display: "json",
            },
            PluginOption {
                name: "result_indentation",
                origin: "default",
                display: "4",
            },
            PluginOption {
                name: "result_yaml_line_width",
                origin: "default",
                display: "default",
            },
        ],
    },
    Plugin {
        name: "tree",
        options: &[PluginOption {
            name: "directory",
            origin: "default",
            display: "/root/.ansible/tree",
        }],
    },
];

static PLUGINS_CLICONF: &[Plugin] = &[];

static PLUGINS_CONNECTION: &[Plugin] = &[
    Plugin {
        name: "local",
        options: &[
            PluginOption {
                name: "become_strip_preamble",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "become_success_timeout",
                origin: "default",
                display: "10",
            },
            PluginOption {
                name: "pipelining",
                origin: "default",
                display: "False",
            },
        ],
    },
    Plugin {
        name: "psrp",
        options: &[
            PluginOption {
                name: "auth",
                origin: "default",
                display: "negotiate",
            },
            PluginOption {
                name: "ca_cert",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "cert_validation",
                origin: "default",
                display: "validate",
            },
            PluginOption {
                name: "certificate_key_password",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "certificate_key_pem",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "certificate_pem",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "configuration_name",
                origin: "default",
                display: "Microsoft.PowerShell",
            },
            PluginOption {
                name: "connection_timeout",
                origin: "default",
                display: "30",
            },
            PluginOption {
                name: "credssp_auth_mechanism",
                origin: "default",
                display: "auto",
            },
            PluginOption {
                name: "credssp_disable_tlsv1_2",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "credssp_minimum_version",
                origin: "default",
                display: "2",
            },
            PluginOption {
                name: "ignore_proxy",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "max_envelope_size",
                origin: "default",
                display: "153600",
            },
            PluginOption {
                name: "message_encryption",
                origin: "default",
                display: "auto",
            },
            PluginOption {
                name: "negotiate_delegate",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "negotiate_hostname_override",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "negotiate_send_cbt",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "negotiate_service",
                origin: "default",
                display: "host",
            },
            PluginOption {
                name: "no_profile",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "operation_timeout",
                origin: "default",
                display: "20",
            },
            PluginOption {
                name: "path",
                origin: "default",
                display: "wsman",
            },
            PluginOption {
                name: "pipelining",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "port",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "protocol",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "proxy",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "read_timeout",
                origin: "default",
                display: "30",
            },
            PluginOption {
                name: "reconnection_backoff",
                origin: "default",
                display: "2",
            },
            PluginOption {
                name: "reconnection_retries",
                origin: "default",
                display: "0",
            },
            PluginOption {
                name: "remote_addr",
                origin: "default",
                display: "inventory_hostname",
            },
            PluginOption {
                name: "remote_password",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "remote_user",
                origin: "default",
                display: "None",
            },
        ],
    },
    Plugin {
        name: "ssh",
        options: &[
            PluginOption {
                name: "control_path",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "control_path_dir",
                origin: "default",
                display: "~/.ansible/cp",
            },
            PluginOption {
                name: "host",
                origin: "default",
                display: "inventory_hostname",
            },
            PluginOption {
                name: "host_key_checking",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "password",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "password_mechanism",
                origin: "default",
                display: "ssh_askpass",
            },
            PluginOption {
                name: "pipelining",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "pkcs11_provider",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "port",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "private_key",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "private_key_file",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "private_key_passphrase",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "reconnection_retries",
                origin: "default",
                display: "0",
            },
            PluginOption {
                name: "remote_user",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "scp_executable",
                origin: "default",
                display: "scp",
            },
            PluginOption {
                name: "scp_extra_args",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "sftp_batch_mode",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "sftp_executable",
                origin: "default",
                display: "sftp",
            },
            PluginOption {
                name: "sftp_extra_args",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "ssh_args",
                origin: "default",
                display: "-C -o ControlMaster=auto -o ControlPersist=60s",
            },
            PluginOption {
                name: "ssh_common_args",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "ssh_executable",
                origin: "default",
                display: "ssh",
            },
            PluginOption {
                name: "ssh_extra_args",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "ssh_transfer_method",
                origin: "default",
                display: "smart",
            },
            PluginOption {
                name: "sshpass_prompt",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "timeout",
                origin: "default",
                display: "10",
            },
            PluginOption {
                name: "use_tty",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "verbosity",
                origin: "default",
                display: "0",
            },
        ],
    },
    Plugin {
        name: "winrm",
        options: &[
            PluginOption {
                name: "connection_timeout",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "kerberos_command",
                origin: "default",
                display: "kinit",
            },
            PluginOption {
                name: "kerberos_mode",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "kinit_args",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "kinit_env_vars",
                origin: "default",
                display: "[]",
            },
            PluginOption {
                name: "path",
                origin: "default",
                display: "/wsman",
            },
            PluginOption {
                name: "pipelining",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "port",
                origin: "default",
                display: "5986",
            },
            PluginOption {
                name: "remote_addr",
                origin: "default",
                display: "inventory_hostname",
            },
            PluginOption {
                name: "remote_password",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "remote_user",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "scheme",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "transport",
                origin: "default",
                display: "None",
            },
        ],
    },
];

static PLUGINS_HTTPAPI: &[Plugin] = &[];

static PLUGINS_INVENTORY: &[Plugin] = &[
    Plugin {
        name: "constructed",
        options: &[
            PluginOption {
                name: "compose",
                origin: "default",
                display: "{}",
            },
            PluginOption {
                name: "groups",
                origin: "default",
                display: "{}",
            },
            PluginOption {
                name: "keyed_groups",
                origin: "default",
                display: "[]",
            },
            PluginOption {
                name: "leading_separator",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "plugin",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "strict",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "use_extra_vars",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "use_vars_plugins",
                origin: "default",
                display: "False",
            },
        ],
    },
    Plugin {
        name: "generator",
        options: &[
            PluginOption {
                name: "hosts",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "layers",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "plugin",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "use_extra_vars",
                origin: "default",
                display: "False",
            },
        ],
    },
    Plugin {
        name: "script",
        options: &[PluginOption {
            name: "always_show_stderr",
            origin: "default",
            display: "True",
        }],
    },
    Plugin {
        name: "yaml",
        options: &[PluginOption {
            name: "yaml_extensions",
            origin: "default",
            display: "['.yaml', '.yml', '.json']",
        }],
    },
];

static PLUGINS_LOOKUP: &[Plugin] = &[
    Plugin {
        name: "config",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "on_missing",
                origin: "default",
                display: "error",
            },
            PluginOption {
                name: "plugin_name",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "plugin_type",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "show_origin",
                origin: "default",
                display: "None",
            },
        ],
    },
    Plugin {
        name: "csvfile",
        options: &[
            PluginOption {
                name: "col",
                origin: "default",
                display: "1",
            },
            PluginOption {
                name: "default",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "delimiter",
                origin: "default",
                display: "TAB",
            },
            PluginOption {
                name: "encoding",
                origin: "default",
                display: "utf-8",
            },
            PluginOption {
                name: "file",
                origin: "default",
                display: "ansible.csv",
            },
            PluginOption {
                name: "keycol",
                origin: "default",
                display: "0",
            },
        ],
    },
    Plugin {
        name: "dict",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "env",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "default",
                origin: "default",
                display: "",
            },
        ],
    },
    Plugin {
        name: "file",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "lstrip",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "rstrip",
                origin: "default",
                display: "True",
            },
        ],
    },
    Plugin {
        name: "fileglob",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "first_found",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "files",
                origin: "default",
                display: "[]",
            },
            PluginOption {
                name: "paths",
                origin: "default",
                display: "[]",
            },
            PluginOption {
                name: "skip",
                origin: "default",
                display: "False",
            },
        ],
    },
    Plugin {
        name: "indexed_items",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "ini",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "allow_no_value",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "case_sensitive",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "default",
                origin: "default",
                display: "",
            },
            PluginOption {
                name: "encoding",
                origin: "default",
                display: "utf-8",
            },
            PluginOption {
                name: "file",
                origin: "default",
                display: "ansible.ini",
            },
            PluginOption {
                name: "interpolation",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "re",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "section",
                origin: "default",
                display: "global",
            },
            PluginOption {
                name: "type",
                origin: "default",
                display: "ini",
            },
        ],
    },
    Plugin {
        name: "items",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "lines",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "nested",
        options: &[PluginOption {
            name: "_raw",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "password",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "chars",
                origin: "default",
                display: "['ascii_letters', 'digits', '.,:-_']",
            },
            PluginOption {
                name: "encrypt",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "ident",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "length",
                origin: "default",
                display: "20",
            },
            PluginOption {
                name: "seed",
                origin: "default",
                display: "None",
            },
        ],
    },
    Plugin {
        name: "pipe",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "sequence",
        options: &[
            PluginOption {
                name: "count",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "end",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "format",
                origin: "default",
                display: "%d",
            },
            PluginOption {
                name: "start",
                origin: "default",
                display: "1",
            },
            PluginOption {
                name: "stride",
                origin: "default",
                display: "1",
            },
        ],
    },
    Plugin {
        name: "subelements",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "skip_missing",
                origin: "default",
                display: "False",
            },
        ],
    },
    Plugin {
        name: "template",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "comment_end_string",
                origin: "default",
                display: "#}",
            },
            PluginOption {
                name: "comment_start_string",
                origin: "default",
                display: "{#",
            },
            PluginOption {
                name: "convert_data",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "jinja2_native",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "template_vars",
                origin: "default",
                display: "{}",
            },
            PluginOption {
                name: "trim_blocks",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "variable_end_string",
                origin: "default",
                display: "}}",
            },
            PluginOption {
                name: "variable_start_string",
                origin: "default",
                display: "{{",
            },
        ],
    },
    Plugin {
        name: "together",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "unvault",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "url",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "ca_path",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "ciphers",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "follow_redirects",
                origin: "default",
                display: "urllib2",
            },
            PluginOption {
                name: "force",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "force_basic_auth",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "headers",
                origin: "default",
                display: "{}",
            },
            PluginOption {
                name: "http_agent",
                origin: "default",
                display: "ansible-httpget",
            },
            PluginOption {
                name: "password",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "split_lines",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "timeout",
                origin: "default",
                display: "10.0",
            },
            PluginOption {
                name: "unix_socket",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "unredirected_headers",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "use_gssapi",
                origin: "default",
                display: "False",
            },
            PluginOption {
                name: "use_netrc",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "use_proxy",
                origin: "default",
                display: "True",
            },
            PluginOption {
                name: "username",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "validate_certs",
                origin: "default",
                display: "True",
            },
        ],
    },
    Plugin {
        name: "varnames",
        options: &[PluginOption {
            name: "_terms",
            origin: "REQUIRED",
            display: "None",
        }],
    },
    Plugin {
        name: "vars",
        options: &[
            PluginOption {
                name: "_terms",
                origin: "REQUIRED",
                display: "None",
            },
            PluginOption {
                name: "default",
                origin: "default",
                display: "None",
            },
        ],
    },
];

static PLUGINS_NETCONF: &[Plugin] = &[];

static PLUGINS_SHELL: &[Plugin] = &[
    Plugin {
        name: "cmd",
        options: &[
            PluginOption {
                name: "async_dir",
                origin: "default",
                display: "%USERPROFILE%\\.ansible_async",
            },
            PluginOption {
                name: "remote_tmp",
                origin: "default",
                display: "%TEMP%",
            },
            PluginOption {
                name: "set_module_language",
                origin: "default",
                display: "False",
            },
        ],
    },
    Plugin {
        name: "powershell",
        options: &[
            PluginOption {
                name: "async_dir",
                origin: "default",
                display: "%USERPROFILE%\\.ansible_async",
            },
            PluginOption {
                name: "remote_tmp",
                origin: "default",
                display: "%TEMP%",
            },
            PluginOption {
                name: "set_module_language",
                origin: "default",
                display: "False",
            },
        ],
    },
    Plugin {
        name: "sh",
        options: &[
            PluginOption {
                name: "admin_users",
                origin: "default",
                display: "['root', 'toor']",
            },
            PluginOption {
                name: "async_dir",
                origin: "default",
                display: "~/.ansible_async",
            },
            PluginOption {
                name: "common_remote_group",
                origin: "default",
                display: "None",
            },
            PluginOption {
                name: "remote_tmp",
                origin: "default",
                display: "~/.ansible/tmp",
            },
            PluginOption {
                name: "system_tmpdirs",
                origin: "default",
                display: "['/var/tmp', '/tmp']",
            },
            PluginOption {
                name: "world_readable_temp",
                origin: "default",
                display: "False",
            },
        ],
    },
];

static PLUGINS_VARS: &[Plugin] = &[Plugin {
    name: "host_group_vars",
    options: &[
        PluginOption {
            name: "_valid_extensions",
            origin: "default",
            display: "['.yml', '.yaml', '.json']",
        },
        PluginOption {
            name: "stage",
            origin: "default",
            display: "None",
        },
    ],
}];

pub static SECTIONS: &[Section] = &[
    Section {
        title: "GALAXY_SERVERS",
        cli: "galaxy_servers",
        plugins: PLUGINS_GALAXY_SERVERS,
    },
    Section {
        title: "BECOME",
        cli: "become",
        plugins: PLUGINS_BECOME,
    },
    Section {
        title: "CACHE",
        cli: "cache",
        plugins: PLUGINS_CACHE,
    },
    Section {
        title: "CALLBACK",
        cli: "callback",
        plugins: PLUGINS_CALLBACK,
    },
    Section {
        title: "CLICONF",
        cli: "cliconf",
        plugins: PLUGINS_CLICONF,
    },
    Section {
        title: "CONNECTION",
        cli: "connection",
        plugins: PLUGINS_CONNECTION,
    },
    Section {
        title: "HTTPAPI",
        cli: "httpapi",
        plugins: PLUGINS_HTTPAPI,
    },
    Section {
        title: "INVENTORY",
        cli: "inventory",
        plugins: PLUGINS_INVENTORY,
    },
    Section {
        title: "LOOKUP",
        cli: "lookup",
        plugins: PLUGINS_LOOKUP,
    },
    Section {
        title: "NETCONF",
        cli: "netconf",
        plugins: PLUGINS_NETCONF,
    },
    Section {
        title: "SHELL",
        cli: "shell",
        plugins: PLUGINS_SHELL,
    },
    Section {
        title: "VARS",
        cli: "vars",
        plugins: PLUGINS_VARS,
    },
];
