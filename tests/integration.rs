use std::process::Command;

fn run(args: &[&str], out: &str) -> (String, i32) {
    use std::io::Read;
    use std::process::Stdio;
    let _ = std::fs::remove_dir_all(out);
    let mut child = Command::new(env!("CARGO_BIN_EXE_ransible"))
        .args(args)
        .env("RANSIBLE_OUT", out)
        .env("NO_COLOR", "1")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // drain pipes on threads so a chatty child cannot block; a watchdog kills hangs instead of waiting for hours
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut b = String::new();
        let _ = so.read_to_string(&mut b);
        b
    });
    let t_err = std::thread::spawn(move || {
        let mut b = String::new();
        let _ = se.read_to_string(&mut b);
        b
    });
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break Some(st);
        }
        if start.elapsed() > std::time::Duration::from_secs(30) {
            // diagnostics for CI hangs: process tree + per-thread kernel wait channel
            let pid = child.id();
            let diag = Command::new("sh")
                .arg("-c")
                .arg(format!(
                    "ps -ef | tail -n 25; for t in /proc/{pid}/task/*; do echo $t $(cat $t/comm) $(cat $t/wchan 2>/dev/null) $(cat $t/stat | cut -d' ' -f3); done 2>&1; ls -l /proc/{pid}/fd 2>&1"
                ))
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            eprintln!("HANG DIAG:\n{diag}");
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();
    match status {
        Some(st) => (stdout, st.code().unwrap_or(-1)),
        None => panic!("ransible {args:?} hung >30s\nstdout:\n{stdout}\nstderr:\n{stderr}"),
    }
}

#[test]
fn playbook_roles_blocks_handlers() {
    let out = "/tmp/ransible-it-1";
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/playbook.yml",
            "-i",
            "tests/fixtures/inventory.ini",
        ],
        out,
    );
    assert_eq!(code, 0, "{stdout}");
    assert!(stdout.contains("RUNNING HANDLER [web : reload web]"));
    assert!(stdout.contains("hi from web2 6"));
    let conf = std::fs::read_to_string(format!("{out}/web1/site.conf")).unwrap();
    assert!(
        conf.contains("listen 8081;")
            && conf.contains("name SHOP;")
            && conf.contains("env production;"),
        "{conf}"
    );
}

#[test]
fn yaml_inventory_and_limit() {
    let out = "/tmp/ransible-it-2";
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/playbook.yml",
            "-i",
            "tests/fixtures/inventory.yml",
            "-l",
            "web1",
        ],
        out,
    );
    assert_eq!(code, 0, "{stdout}");
    assert!(stdout.contains("web1") && !stdout.contains("web2 "));
}

#[test]
fn tags_and_check_mode() {
    let out = "/tmp/ransible-it-3";
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/playbook.yml",
            "-i",
            "tests/fixtures/inventory.ini",
            "-t",
            "base",
            "--check",
        ],
        out,
    );
    assert_eq!(code, 0, "{stdout}");
    assert!(!std::path::Path::new(&format!("{out}/web1")).exists());
    assert!(stdout.contains("changed: [web1]"));
}

#[test]
fn failure_sets_exit_code() {
    let out = "/tmp/ransible-it-4";
    let (_s, code) = run(
        &[
            "adhoc",
            "web1",
            "-i",
            "tests/fixtures/inventory.ini",
            "-m",
            "command",
            "-a",
            "false",
        ],
        out,
    );
    assert_eq!(code, 2);
}

#[test]
fn variable_precedence_matches_ansible() {
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/prec/pb.yml",
            "-i",
            "tests/fixtures/prec/inv.ini",
            "-e",
            "extra_v=extra",
        ],
        "/tmp/ransible-it-5",
    );
    assert_eq!(code, 0, "{stdout}");
    let got: Vec<String> = stdout
        .lines()
        .filter(|l| l.contains("\"msg\""))
        .map(|l| l.trim().to_string())
        .collect();
    let want: Vec<String> = std::fs::read_to_string("tests/fixtures/prec/expected.txt")
        .unwrap()
        .lines()
        .map(String::from)
        .collect();
    assert_eq!(got, want);
}

fn msgs(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter(|l| l.contains("\"msg\""))
        .map(|l| l.trim().to_string())
        .collect()
}

fn expected(name: &str) -> Vec<String> {
    std::fs::read_to_string(format!("tests/fixtures/{name}.expected"))
        .unwrap()
        .lines()
        .map(String::from)
        .collect()
}

#[test]
fn add_host_and_group_by_match_ansible() {
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/dyn.yml",
            "-i",
            "tests/fixtures/inventory.ini",
        ],
        "/tmp/ransible-it-6",
    );
    assert_eq!(code, 0, "{stdout}");
    assert_eq!(msgs(&stdout), expected("dyn"));
}

#[test]
fn async_and_rescue_vars_match_ansible() {
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/flow.yml",
            "-i",
            "tests/fixtures/inventory.ini",
        ],
        "/tmp/ransible-it-7",
    );
    assert_eq!(code, 0, "{stdout}");
    let got: Vec<String> = msgs(&stdout)
        .into_iter()
        .filter(|l| !l.starts_with("fatal"))
        .collect();
    let want: Vec<String> = expected("flow")
        .into_iter()
        .filter(|l| !l.starts_with("fatal"))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn filters_match_ansible() {
    let (stdout, code) = run(
        &["playbook", "tests/fixtures/filters.yml"],
        "/tmp/ransible-it-8",
    );
    assert_eq!(code, 0, "{stdout}");
    let squash = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let got = squash(&stdout[stdout.find("\"msg\"").unwrap()..stdout.rfind(']').unwrap() + 1]);
    let want = squash(&std::fs::read_to_string("tests/fixtures/filters.expected").unwrap());
    assert_eq!(got, want);
}

#[test]
fn free_strategy_does_not_wait_for_slow_hosts() {
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/free.yml",
            "-i",
            "tests/fixtures/inventory.ini",
        ],
        "/tmp/ransible-it-9",
    );
    assert_eq!(code, 0, "{stdout}");
    let p1 = stdout.find("after web1").expect("web1 output");
    let p2 = stdout.find("after web2").expect("web2 output");
    assert!(
        p2 < p1,
        "web2 should finish before the slow web1 under strategy: free\n{stdout}"
    );
    assert!(stdout.contains("web1") && stdout.contains("ok=2") && stdout.contains("web2"));
}

#[test]
fn linear_strategy_keeps_hosts_in_lockstep() {
    let src = std::fs::read_to_string("tests/fixtures/free.yml")
        .unwrap()
        .replace("  strategy: free\n", "");
    let dir = std::env::temp_dir().join(format!("ransible-linear-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tmp = dir.join("linear.yml");
    std::fs::write(&tmp, src).unwrap();
    let (stdout, code) = run(
        &[
            "playbook",
            tmp.to_str().unwrap(),
            "-i",
            "tests/fixtures/inventory.ini",
        ],
        "/tmp/ransible-it-10",
    );
    assert_eq!(code, 0, "{stdout}");
    assert!(stdout.find("after web1").unwrap() < stdout.find("after web2").unwrap());
}

#[test]
fn roles_from_collections_resolve_by_fqcn() {
    let dir = std::env::temp_dir().join(format!("ransible-coll-{}", std::process::id()));
    let role = dir.join("collections/ansible_collections/my/coll/roles/web/tasks");
    std::fs::create_dir_all(&role).unwrap();
    std::fs::write(
        role.join("main.yml"),
        "- debug: msg=\"from collection role\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("site.yml"), "- hosts: localhost\n  connection: local\n  gather_facts: no\n  roles:\n    - my.coll.web\n").unwrap();
    let (stdout, code) = run(
        &["playbook", dir.join("site.yml").to_str().unwrap()],
        "/tmp/ransible-it-11",
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 0, "{stdout}");
    assert!(stdout.contains("from collection role"), "{stdout}");
}

#[test]
fn vault_ids_select_password_by_label_and_missing_secret_is_an_error() {
    let dir = std::env::temp_dir().join(format!("ransible-vid-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = env!("CARGO_BIN_EXE_ransible");
    let sh = |args: &[&str]| {
        Command::new(bin)
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    std::fs::write(dir.join("dev.pw"), "devpw\n").unwrap();
    std::fs::write(dir.join("prod.pw"), "prodpw\n").unwrap();
    std::fs::write(dir.join("dev.yml"), "who_dev: d\n").unwrap();
    std::fs::write(dir.join("prod.yml"), "who_prod: p\n").unwrap();
    assert!(
        sh(&[
            "vault",
            "encrypt",
            "dev.yml",
            "--vault-id",
            "dev@dev.pw",
            "--encrypt-vault-id",
            "dev"
        ])
        .status
        .success()
    );
    assert!(
        sh(&[
            "vault",
            "encrypt",
            "prod.yml",
            "--vault-id",
            "dev@dev.pw",
            "--vault-id",
            "prod@prod.pw",
            "--encrypt-vault-id",
            "prod"
        ])
        .status
        .success()
    );
    assert!(
        std::fs::read_to_string(dir.join("prod.yml"))
            .unwrap()
            .starts_with("$ANSIBLE_VAULT;1.2;AES256;prod")
    );
    std::fs::write(dir.join("p.yml"), "- hosts: localhost\n  connection: local\n  gather_facts: no\n  vars_files: [dev.yml, prod.yml]\n  tasks:\n    - debug: msg=\"{{ who_dev }}{{ who_prod }}\"\n").unwrap();
    let ok = sh(&[
        "playbook",
        "p.yml",
        "--vault-id",
        "dev@dev.pw",
        "--vault-id",
        "prod@prod.pw",
    ]);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(String::from_utf8_lossy(&ok.stdout).contains("\"dp\""));
    let missing = sh(&["playbook", "p.yml", "--vault-id", "dev@dev.pw"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("Decryption failed"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Run a compat fixture and compare msg + recap lines (order-insensitive) with real Ansible's output.
fn compat(name: &str) {
    let (stdout, code) = run(
        &[
            "playbook",
            &format!("tests/fixtures/compat/{name}.yml"),
            "-i",
            "tests/fixtures/compat/inv.ini",
        ],
        &format!("/tmp/ransible-it-compat-{name}"),
    );
    assert_eq!(code, 0, "{stdout}");
    let norm = |s: &str| -> String {
        let mut v: Vec<String> = s
            .lines()
            .filter(|l| {
                !l.starts_with("fatal:")
                    && (l.contains("\"msg\"")
                        || l.starts_with("w1 ")
                        || l.starts_with("w2 ")
                        || l.starts_with("d1 "))
            })
            .map(|l| {
                l.replace(" : ok=", " ok=")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        v.sort();
        v.join("\n")
    };
    let want = std::fs::read_to_string(format!("tests/fixtures/compat/{name}.expected")).unwrap();
    assert_eq!(
        norm(&stdout),
        norm(&want),
        "output differs from real Ansible for {name}"
    );
}

#[test]
fn compat_loops_lookups_filters_match_ansible() {
    compat("p1");
}

#[test]
fn compat_blocks_handlers_meta_match_ansible() {
    compat("p2");
}

#[test]
fn compat_templates_and_yaml_json_filters_are_byte_identical_to_ansible() {
    for f in ["out", "y", "j", "k"] {
        let _ = std::fs::remove_file(format!("/tmp/ransible-compat-p3-{f}.txt"));
    }
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/compat/p3.yml",
            "-i",
            "tests/fixtures/compat/inv.ini",
        ],
        "/tmp/ransible-it-compat-p3",
    );
    assert_eq!(code, 0, "{stdout}");
    for f in ["out", "y", "j", "k"] {
        let got = std::fs::read_to_string(format!("/tmp/ransible-compat-p3-{f}.txt")).unwrap();
        let want = std::fs::read_to_string(format!("tests/fixtures/compat/p3.expected.d/{f}.txt"))
            .unwrap();
        assert_eq!(got, want, "rendered file '{f}' differs from real Ansible's");
    }
}

#[test]
fn compat_file_module_results_match_ansible() {
    let _ = std::fs::remove_dir_all("/tmp/ransible-compat-p5");
    std::fs::create_dir_all("/tmp/ransible-compat-p5").unwrap();
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/compat/p5.yml",
            "-i",
            "tests/fixtures/compat/inv.ini",
        ],
        "/tmp/ransible-it-compat-p5",
    );
    assert_eq!(code, 0, "{stdout}");
    let got: Vec<&str> = stdout
        .lines()
        .filter(|l| l.trim_start().starts_with('"') && !l.contains("fatal"))
        .map(|l| l.trim())
        .collect();
    let want_s = std::fs::read_to_string("tests/fixtures/compat/p5.expected").unwrap();
    let want: Vec<&str> = want_s
        .lines()
        .filter(|l| l.trim_start().starts_with('"') && !l.contains("fatal"))
        .map(|l| l.trim())
        .collect();
    assert_eq!(got, want);
    let _ = std::fs::remove_dir_all("/tmp/ransible-compat-p5");
}

#[test]
fn compat_text_edit_modules_match_ansible() {
    for n in ["p11", "p12", "p13", "p14"] {
        let dir = format!("/tmp/ransible-compat-{n}");
        let _ = std::fs::remove_dir_all(&dir);
        let (stdout, code) = run(
            &[
                "playbook",
                &format!("tests/fixtures/compat/{n}.yml"),
                "-i",
                "tests/fixtures/compat/inv.ini",
            ],
            &format!("/tmp/ransible-it-compat-{n}"),
        );
        assert_eq!(code, 0, "{stdout}");
        let pick = |t: &str| -> Vec<String> {
            t.lines()
                .filter(|l| l.trim_start().starts_with('"') && !l.contains("fatal"))
                .map(|l| l.trim().to_string())
                .collect()
        };
        let want = std::fs::read_to_string(format!("tests/fixtures/compat/{n}.expected")).unwrap();
        assert_eq!(pick(&stdout), pick(&want), "{n} differs from real Ansible");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn compat_loop_item_and_delegate_output_matches_ansible() {
    for case in ["p15", "p16"] {
        let (stdout, code) = run(
            &[
                "playbook",
                &format!("tests/fixtures/compat/{case}.yml"),
                "-i",
                "tests/fixtures/compat/inv.ini",
            ],
            &format!("/tmp/ransible-it-compat-{case}"),
        );
        assert_eq!(code, 0, "{case}: {stdout}");
        let pick = |t: &str| -> Vec<String> {
            t.lines()
                .filter(|l| {
                    ["ok:", "changed:", "failed:", "skipping:", "fatal:", "..."]
                        .iter()
                        .any(|p| l.starts_with(p))
                })
                .map(|l| l.chars().take(60).collect())
                .collect()
        };
        let want =
            std::fs::read_to_string(format!("tests/fixtures/compat/{case}.expected")).unwrap();
        assert_eq!(pick(&stdout), pick(&want), "{case}");
    }
}

#[test]
fn compat_roles_dependencies_includes_and_tags_match_ansible() {
    let cases: [(&str, &[&str]); 4] = [
        ("all", &[]),
        ("app_tag", &["--tags", "app_tag"]),
        ("special", &["--tags", "special"]),
        ("plain_base", &["--tags", "plain,base_tag"]),
    ];
    for (name, extra) in cases {
        let mut args = vec![
            "playbook",
            "tests/fixtures/compat/roles1/p.yml",
            "-i",
            "tests/fixtures/compat/roles1/inv.ini",
        ];
        args.extend(extra);
        let (stdout, code) = run(&args, "/tmp/ransible-it-roles1");
        assert_eq!(code, 0, "{name}: {stdout}");
        let norm = |s: &str| -> Vec<String> {
            s.lines()
                .filter(|l| {
                    l.starts_with("TASK ")
                        || l.starts_with("RUNNING HANDLER ")
                        || l.contains("\"msg\"")
                        || l.starts_with("w1 ")
                })
                .map(|l| {
                    l.trim_end_matches('*')
                        .trim_end()
                        .replace(" : ok=", " ok=")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        };
        let want =
            std::fs::read_to_string(format!("tests/fixtures/compat/roles1/expected/{name}.txt"))
                .unwrap();
        assert_eq!(
            norm(&stdout),
            norm(&want),
            "roles fixture '{name}' differs from real Ansible"
        );
    }
}

#[test]
fn compat_check_and_diff_mode_output_matches_ansible() {
    for (name, flag) in [("check", "-C"), ("diff", "-D")] {
        let _ = std::fs::remove_dir_all("/tmp/ransible-compat-p7");
        std::fs::create_dir_all("/tmp/ransible-compat-p7").unwrap();
        std::fs::write("/tmp/ransible-compat-p7/f.conf", "a=1\nb=2\n").unwrap();
        let (stdout, code) = run(
            &[
                "playbook",
                "tests/fixtures/compat/p7.yml",
                "-i",
                "tests/fixtures/compat/inv.ini",
                flag,
            ],
            "/tmp/ransible-it-compat-p7",
        );
        assert_eq!(code, 0, "{stdout}");
        let norm = |s: &str| -> Vec<String> {
            s.lines()
                .filter(|l| {
                    !l.trim().is_empty() && !l.starts_with("PLAY") && !l.contains("WARNING")
                })
                .map(|l| {
                    l.trim_end_matches('*')
                        .trim_end()
                        .replace(" : ok=", " ok=")
                        .split(' ')
                        .filter(|p| !p.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        };
        let want =
            std::fs::read_to_string(format!("tests/fixtures/compat/p7.{name}.expected")).unwrap();
        // the diff context lines start with a single space; compare them trimmed
        assert_eq!(
            norm(&stdout),
            norm(&want),
            "{flag} output differs from real Ansible"
        );
        let _ = std::fs::remove_dir_all("/tmp/ransible-compat-p7");
    }
}

#[test]
fn compat_list_modes_match_ansible() {
    for f in ["list-tasks", "list-hosts", "list-tags"] {
        let flag = format!("--{f}");
        let (stdout, code) = run(
            &[
                "playbook",
                "tests/fixtures/compat/roles1/p.yml",
                "-i",
                "tests/fixtures/compat/roles1/inv.ini",
                &flag,
            ],
            "/tmp/ransible-it-list",
        );
        assert_eq!(code, 0, "{stdout}");
        let want =
            std::fs::read_to_string(format!("tests/fixtures/compat/roles1/expected/{f}.txt"))
                .unwrap();
        assert_eq!(
            stdout.replace("tests/fixtures/compat/roles1/p.yml", "p.yml"),
            want,
            "{flag} output differs from real Ansible"
        );
    }
}

#[test]
fn compat_inventory_list_and_graph_match_ansible() {
    for f in ["list", "graph"] {
        let flag = format!("--{f}");
        let o = Command::new(env!("CARGO_BIN_EXE_ransible"))
            .args(["inventory", "-i", "tests/fixtures/inventory.ini", &flag])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        let want =
            std::fs::read_to_string(format!("tests/fixtures/inventory.{f}.expected")).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            want,
            "inventory {flag} differs from ansible-inventory"
        );
    }
}

#[test]
fn compat_serial_failure_semantics_match_ansible() {
    // serial batches, max_fail_percentage, all-hosts-failed aborting later plays, partial failures
    for p in ["p8", "p9", "p10"] {
        let (stdout, _code) = run(
            &[
                "playbook",
                &format!("tests/fixtures/compat/{p}.yml"),
                "-i",
                "tests/fixtures/compat/inv.ini",
            ],
            "/tmp/ransible-it-flow",
        );
        let norm = |s: &str| -> Vec<String> {
            s.lines()
                .filter(|l| {
                    (l.starts_with("PLAY [")
                        || l.starts_with("TASK")
                        || l.starts_with("RUNNING")
                        || l.starts_with("NO MORE")
                        || l.contains("\"msg\": \"")
                        || l.starts_with("w1 ")
                        || l.starts_with("w2 ")
                        || l.starts_with("d1 "))
                        && !l.contains("RECAP")
                        && !l.contains("fatal")
                        && !(l.contains("\"msg\": \"")
                            && !l.contains("\"msg\": \"serial")
                            && !l.contains("\"msg\": \"after")
                            && !l.contains("\"msg\": \"db")
                            && !l.contains("\"msg\": \"play"))
                })
                .map(|l| {
                    l.trim_end_matches('*')
                        .trim_end()
                        .replace(" : ok=", " ok=")
                        .split(' ')
                        .filter(|x| !x.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect()
        };
        let want = std::fs::read_to_string(format!("tests/fixtures/compat/{p}.expected")).unwrap();
        assert_eq!(norm(&stdout), norm(&want), "{p} differs from real Ansible");
    }
}

#[test]
fn compat_import_playbook_order_serial_and_skip_output_match_ansible() {
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/compat/p17.yml",
            "-i",
            "tests/fixtures/compat/inv.ini",
            "-e",
            "pct=50%",
            "-e",
            "ev=cli",
            "-v",
        ],
        "/tmp/ransible-it-compat-p17",
    );
    assert_eq!(code, 0, "{stdout}");
    let want = std::fs::read_to_string("tests/fixtures/compat/p17.expected").unwrap();
    assert_eq!(stdout.trim_end(), want.trim_end());
}

#[test]
fn compat_extra_filters_match_ansible() {
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/compat/p18.yml",
            "-i",
            "tests/fixtures/compat/inv_local.ini",
        ],
        "/tmp/ransible-it-compat-p18",
    );
    assert_eq!(code, 0, "{stdout}");
    let want = std::fs::read_to_string("tests/fixtures/compat/p18.expected").unwrap();
    assert_eq!(stdout.trim_end(), want.trim_end());
}

#[test]
fn compat_inventory_formats_and_patterns_match_ansible() {
    let d = "tests/fixtures/compat/inv2";
    for f in ["a.ini", "b.yml", "c.toml"] {
        for (args, ext) in [
            (vec!["--list"], "list"),
            (vec!["--list", "--yaml"], "yaml"),
            (vec!["--list", "--export"], "export"),
        ] {
            let path = format!("{d}/{f}");
            let mut a = vec!["inventory", "-i", path.as_str()];
            a.extend(args);
            let (out, code) = run(&a, "/tmp/ransible-it-inv2");
            assert_eq!(code, 0, "{f} {ext}: {out}");
            let want = std::fs::read_to_string(format!("{d}/{f}.{ext}")).unwrap();
            if ext == "list" {
                // JSON: compare structurally
                let o: serde_json::Value = serde_json::from_str(&out).unwrap();
                let w: serde_json::Value = serde_json::from_str(&want).unwrap();
                assert_eq!(o, w, "{f} {ext}");
            } else {
                assert_eq!(out.trim_end(), want.trim_end(), "{f} {ext}");
            }
        }
    }
    let expected = std::fs::read_to_string(format!("{d}/patterns.expected")).unwrap();
    for line in expected.lines() {
        let (pat, want) = line.split_once(" => ").unwrap();
        let p = format!("{d}/p.ini");
        let (out, _) = run(&["inventory", "-i", &p, pat], "/tmp/ransible-it-inv2");
        let got: String = out.lines().map(|l| format!("{},", l.trim())).collect();
        assert_eq!(got, want, "pattern {pat}");
    }
}

#[test]
fn galaxy_scaffold_list_remove_and_collection_build() {
    let dir = std::env::temp_dir().join(format!("ransible-galaxy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bin = env!("CARGO_BIN_EXE_ransible");
    let go = |args: &[&str]| {
        let o = Command::new(bin)
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        (
            String::from_utf8_lossy(&o.stdout).into_owned(),
            o.status.code().unwrap_or(-1),
        )
    };
    let (out, rc) = go(&["galaxy", "role", "init", "myrole"]);
    assert_eq!(rc, 0, "{out}");
    assert!(dir.join("myrole/tasks/main.yml").is_file());
    assert!(dir.join("myrole/meta/main.yml").is_file());
    let (out, _) = go(&["galaxy", "role", "list", "-p", "."]);
    assert!(out.contains("- myrole, (unknown version)"), "{out}");
    let (out, rc) = go(&["galaxy", "role", "remove", "myrole", "-p", "."]);
    assert_eq!(rc, 0);
    assert!(out.contains("successfully removed myrole"), "{out}");
    assert!(!dir.join("myrole").exists());
    let (out, rc) = go(&["galaxy", "collection", "init", "acme.tools"]);
    assert_eq!(rc, 0, "{out}");
    assert!(dir.join("acme/tools/galaxy.yml").is_file());
    let (out, rc) = go(&["galaxy", "collection", "build", "acme/tools"]);
    assert_eq!(rc, 0, "{out}");
    assert!(dir.join("acme-tools-1.0.0.tar.gz").is_file(), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn playbook_exit_codes_and_parse_errors() {
    let dir = std::env::temp_dir().join(format!("ransible-exit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let inv = dir.join("inv.ini");
    std::fs::write(&inv, "[all]\nlocalhost ansible_connection=local\n").unwrap();
    let inv = inv.to_str().unwrap().to_string();
    let write = |name: &str, body: &str| -> String {
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        p.to_str().unwrap().to_string()
    };
    let run2 = |args: &[&str]| -> (String, i32) {
        let o = Command::new(env!("CARGO_BIN_EXE_ransible"))
            .args(args)
            .env("NO_COLOR", "1")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .unwrap();
        let mut s = String::from_utf8_lossy(&o.stdout).into_owned();
        s.push_str(&String::from_utf8_lossy(&o.stderr));
        (s, o.status.code().unwrap_or(-1))
    };

    // missing playbook -> 1 (generic error, not a parser error)
    let (_, rc) = run2(&["playbook", dir.join("missing.yml").to_str().unwrap()]);
    assert_eq!(rc, 1);

    // YAML syntax error and non-list playbook -> 4 (AnsibleParserError)
    let bad = write("bad.yml", "not: [valid");
    let (o, rc) = run2(&["playbook", "-i", &inv, &bad]);
    assert_eq!(rc, 4, "{o}");
    let notplays = write("notplays.yml", "foo: bar\n");
    let (_, rc) = run2(&["playbook", "-i", &inv, &notplays]);
    assert_eq!(rc, 4);

    // unknown module aborts before any host runs -> 4
    let bogus = write(
        "bogus.yml",
        "- hosts: localhost\n  gather_facts: false\n  tasks:\n    - nosuchmod:\n",
    );
    let (o, rc) = run2(&["playbook", "-i", &inv, &bogus]);
    assert_eq!(rc, 4, "{o}");
    assert!(
        o.contains("couldn't resolve module/action 'nosuchmod'"),
        "{o}"
    );

    // invalid strategy is an AnsibleError at play start -> 1
    let strat = write(
        "strat.yml",
        "- hosts: localhost\n  gather_facts: false\n  strategy: bogus\n  tasks:\n    - debug: msg=x\n",
    );
    let (o, rc) = run2(&["playbook", "-i", &inv, &strat]);
    assert_eq!(rc, 1, "{o}");
    assert!(o.contains("Invalid play strategy specified: bogus"), "{o}");

    // missing inventory warns and falls back to implicit localhost -> 0
    let ok = write(
        "ok.yml",
        "- hosts: localhost\n  gather_facts: false\n  tasks:\n    - debug: msg=hi\n",
    );
    let (o, rc) = run2(&[
        "playbook",
        "-i",
        dir.join("noinv.ini").to_str().unwrap(),
        &ok,
    ]);
    assert_eq!(rc, 0, "{o}");
    assert!(
        o.contains("Unable to parse") && o.contains("implicit localhost"),
        "{o}"
    );
}

#[test]
fn doc_config_syntax_check_and_pull() {
    let (out, rc) = run(&["doc", "-l"], "/tmp/ransible-it-doc");
    assert_eq!(rc, 0);
    assert!(
        out.contains("copy") && out.contains("Copy files to remote locations"),
        "{out}"
    );
    let (out, _) = run(&["doc", "ansible.builtin.copy"], "/tmp/ransible-it-doc");
    assert!(out.contains("ANSIBLE.BUILTIN.COPY"), "{out}");
    let (out, _) = run(&["config", "dump"], "/tmp/ransible-it-doc");
    assert!(out.contains("DEFAULT_FORKS(default) = 5"), "{out}");

    // deep --syntax-check: unknown module -> rc 4
    let dir = std::env::temp_dir().join(format!("ransible-syn-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pb = dir.join("bad.yml");
    std::fs::write(&pb, "- hosts: localhost\n  tasks:\n    - frobnicate: a=b\n").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_ransible"))
        .args(["playbook", pb.to_str().unwrap(), "--syntax-check"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(4));
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("couldn't resolve module/action 'frobnicate'")
    );

    // ansible-pull equivalent against a local git repo
    let git = |args: &[&str], cwd: &std::path::Path| {
        let st = Command::new("git")
            .args(["-c", "user.email=a@b", "-c", "user.name=n"])
            .args(args)
            .current_dir(cwd)
            .output()
            .unwrap();
        assert!(
            st.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&st.stderr)
        );
    };
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&["init", "-q"], &repo);
    std::fs::write(
        repo.join("local.yml"),
        "- hosts: localhost\n  gather_facts: no\n  tasks:\n    - debug: msg=pulled-ok\n",
    )
    .unwrap();
    git(&["add", "."], &repo);
    git(&["commit", "-qm", "x"], &repo);
    let work = dir.join("work");
    let (out, rc) = run(
        &[
            "pull",
            "-U",
            repo.to_str().unwrap(),
            "-d",
            work.to_str().unwrap(),
        ],
        "/tmp/ransible-it-pull",
    );
    assert_eq!(rc, 0, "{out}");
    assert!(out.contains("pulled-ok"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// CVE-2026-84503 (argument injection via a `-`-leading git repo URL): ransible
/// inserts `--` before the repo positional in every git invocation, so a repo
/// like `--upload-pack=<cmd>` can never execute commands on the module host.
#[test]
fn git_dash_lead_repo_cannot_inject_options() {
    let dir = std::path::Path::new("/tmp/ransible-it-cve-git");
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    let pwned = dir.join("pwned");
    let pb = dir.join("pb.yml");
    std::fs::write(
        &pb,
        format!(
            "- hosts: localhost\n  gather_facts: false\n  tasks:\n    - git: {{repo: '--upload-pack=touch {}', dest: '{}/c1', clone: false}}\n      ignore_errors: true\n    - git: {{repo: '--upload-pack=touch {}', dest: '{}/c2'}}\n      ignore_errors: true\n    - debug: msg=\"pwned={{{{ lookup('pipe', 'test -e {} && echo yes || echo no') }}}}\"\n",
            pwned.display(),
            dir.display(),
            pwned.display(),
            dir.display(),
            pwned.display(),
        ),
    )
    .unwrap();
    let (out, _rc) = run(
        &[
            "playbook",
            pb.to_str().unwrap(),
            "-i",
            "tests/fixtures/compat/inv_local.ini",
        ],
        "/tmp/ransible-it-cve-out",
    );
    assert!(
        out.contains("pwned=no"),
        "dash-leading repo URL must not inject options: {out}"
    );
    assert!(!pwned.exists(), "--upload-pack command must not have run");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn compat_meta_banners_and_recap_match_ansible() {
    let (stdout, code) = run(
        &[
            "playbook",
            "tests/fixtures/compat/p19.yml",
            "-i",
            "tests/fixtures/compat/inv.ini",
        ],
        "/tmp/ransible-it-compat-p19",
    );
    assert_eq!(code, 0, "{stdout}");
    let want = std::fs::read_to_string("tests/fixtures/compat/p19.expected").unwrap();
    assert_eq!(stdout.trim_end(), want.trim_end());
}

/// Probe playbooks in tests/fixtures/probe are run through real Ansible (tests/tools/freeze.sh);
/// ransible must print the same debug values.
#[test]
fn probe_fixtures_match_ansible() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/probe");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter_map(|n| n.strip_suffix(".yml").map(String::from))
        .collect();
    names.sort();
    for n in names {
        // optional `NAME.args` holds extra command-line flags (e.g. --check)
        let extra = std::fs::read_to_string(dir.join(format!("{n}.args"))).unwrap_or_default();
        let mut args: Vec<String> = vec![
            "playbook".into(),
            format!("tests/fixtures/probe/{n}.yml"),
            "-i".into(),
            "tests/fixtures/compat/inv_local.ini".into(),
        ];
        args.extend(extra.split_whitespace().map(String::from));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let (stdout, _) = run(&refs, &format!("/tmp/ransible-it-probe-{n}"));
        let pick = |t: &str| -> Vec<String> {
            t.lines()
                .filter(|l| l.trim_start().starts_with('"') && !l.contains("fatal"))
                .map(|l| l.trim().to_string())
                .collect()
        };
        let want = std::fs::read_to_string(dir.join(format!("{n}.expected"))).unwrap();
        assert_eq!(
            pick(&stdout),
            pick(&want),
            "probe {n} differs from real Ansible"
        );
    }
}

/// `ansible-config dump` parity for all base and plugin options. Runs the real
/// `ansible-config` under a clean env (HOME/PATH only) and asserts every ransible
/// dump line (including section layout) matches after normalising the random
/// per-process `DEFAULT_LOCAL_TMP` suffix. Skips when real ansible is absent.
#[test]
fn config_dump_matches_ansible() {
    use std::process::Stdio;
    let status = std::process::Command::new("sh")
        .arg("-c")
        .arg("command -v ansible-config")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let Ok(st) = status else { return };
    if !st.success() {
        eprintln!("skipping config_dump_matches_ansible: ansible-config not found");
        return;
    }
    let dump = |cmd: &mut std::process::Command| -> Vec<String> {
        let o = cmd
            .env_clear()
            .env("HOME", std::env::var("HOME").unwrap_or_default())
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    };
    let normalize = |lines: Vec<String>| -> Vec<String> {
        lines
            .into_iter()
            .map(|l| {
                if let Some(i) = l.find("ansible-local-") {
                    format!("{}ansible-local-X", &l[..i])
                } else {
                    l
                }
            })
            .collect()
    };
    let real = normalize({
        let mut cmd = std::process::Command::new("ansible-config");
        cmd.arg("dump");
        dump(&mut cmd)
    });
    let mine = normalize({
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_ransible"));
        cmd.args(["config", "dump"]);
        dump(&mut cmd)
    });
    assert!(!mine.is_empty(), "ransible config dump printed nothing");
    assert_eq!(
        mine, real,
        "ransible config dump differs from ansible-config"
    );

    // Environment and config-file overrides for base and plugin options.
    let dir = std::env::temp_dir().join(format!("ransible-config-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cfg = dir.join("ansible.cfg");
    std::fs::write(
        &cfg,
        "[defaults]\nforks = 7\nnocows = yes\n[callback]\ndisplay_ok_hosts = no\n",
    )
    .unwrap();
    let run_override = |real: bool| -> Vec<String> {
        let mut cmd = if real {
            let mut c = std::process::Command::new("ansible-config");
            c.arg("dump");
            c
        } else {
            let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_ransible"));
            c.args(["config", "dump"]);
            c
        };
        let out = cmd
            .env_clear()
            .env("HOME", std::env::var("HOME").unwrap_or_default())
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("ANSIBLE_CONFIG", &cfg)
            .env("ANSIBLE_FORKS", "9")
            .env("ANSIBLE_CALLBACK_RESULT_FORMAT", "yaml")
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.trim().to_string())
            .collect()
    };
    let real_over = normalize(run_override(true));
    let mine_over = normalize(run_override(false));
    assert_eq!(mine_over, real_over, "config dump override mismatch");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `setup` facts key-set parity on macOS: ransible's `ansible_facts` keys must be
/// identical to real ansible's, modulo `discovered_interpreter_python` (an
/// artifact of ansible's interpreter-discovery pipeline, which ransible does not
/// implement — see COMPATIBILITY.md). Skips off macOS and when real ansible is
/// absent. The Linux key sets are covered by the `facts-keys` e2e case.
#[test]
fn setup_facts_keyset_matches_ansible_on_macos() {
    if !cfg!(target_os = "macos") {
        return;
    }
    use std::process::Stdio;
    let status = std::process::Command::new("sh")
        .arg("-c")
        .arg("command -v ansible-playbook")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let Ok(st) = status else { return };
    if !st.success() {
        eprintln!(
            "skipping setup_facts_keyset_matches_ansible_on_macos: ansible-playbook not found"
        );
        return;
    }
    let dir = format!("/tmp/ransible-it-factskeys-{}", std::process::id());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        format!("{dir}/inv.ini"),
        "[probe]\nlocalhost ansible_connection=local\n",
    )
    .unwrap();
    std::fs::write(
        format!("{dir}/keys.yml"),
        "- name: fact keys\n  hosts: all\n  gather_facts: true\n  tasks:\n    - copy:\n        dest: \"{{ out }}\"\n        content: \"{{ ansible_facts.keys() | sort | join('\\n') }}\\n\"\n",
    )
    .unwrap();
    let real_out = format!("{dir}/real.txt");
    let st = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!(
            "PYTHONWARNINGS=ignore ansible-playbook {dir}/keys.yml -i {dir}/inv.ini -e out={real_out} >/dev/null 2>&1"
        ))
        .status()
        .unwrap();
    assert!(
        st.success(),
        "real ansible-playbook failed on {dir}/keys.yml"
    );
    let rb_out = format!("{dir}/rb.txt");
    let (stdout, rc) = run(
        &[
            "playbook",
            &format!("{dir}/keys.yml"),
            "-i",
            &format!("{dir}/inv.ini"),
            "-e",
            &format!("out={rb_out}"),
        ],
        &format!("{dir}/work"),
    );
    assert_eq!(rc, 0, "ransible failed: {stdout}");
    let keys = |p: &str| -> std::collections::BTreeSet<String> {
        std::fs::read_to_string(p)
            .unwrap()
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && l != "discovered_interpreter_python")
            .collect()
    };
    let real_keys = keys(&real_out);
    let rb_keys = keys(&rb_out);
    assert_eq!(
        rb_keys, real_keys,
        "setup facts key set differs from real ansible on macOS"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Full-output fixtures: `tests/fixtures/flow/NAME.yml` frozen from real Ansible by
/// `tests/tools/freeze_flow.py`; stdout is normalised the same way on both sides.
#[test]
fn flow_fixtures_match_ansible() {
    fn norm(t: &str) -> String {
        let mut out: Vec<String> = vec![];
        let mut skip = false;
        let ts = regex::Regex::new(r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+").unwrap();
        let tm = regex::Regex::new(r#""(start|end|delta)": "[^"]*""#).unwrap();
        let excerpt = regex::Regex::new(r"^\s*\d+\s{2,}\S").unwrap();
        let caret = regex::Regex::new(r"^\s+\^ column").unwrap();
        for l in t.split('\n') {
            if l.starts_with("[ERROR]")
                || l.starts_with("[WARNING]")
                || l.starts_with("[DEPRECATION")
            {
                skip = true;
                continue;
            }
            if skip {
                if l.trim().is_empty() {
                    skip = false;
                }
                continue;
            }
            if l.trim().is_empty() || excerpt.is_match(l) || caret.is_match(l) {
                continue;
            }
            let l = tm.replace_all(l, "\"$1\": \"X\"");
            let l = ts.replace_all(&l, "TS");
            out.push(l.into_owned());
        }
        out.join("\n") + "\n"
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/flow");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter_map(|n| n.strip_suffix(".yml").map(String::from))
        .collect();
    names.sort();
    for n in names {
        let ini = if dir.join(format!("{n}.ini")).exists() {
            format!("tests/fixtures/flow/{n}.ini")
        } else {
            "tests/fixtures/compat/inv_local.ini".to_string()
        };
        let extra = std::fs::read_to_string(dir.join(format!("{n}.args"))).unwrap_or_default();
        let mut args: Vec<String> = vec![
            "playbook".into(),
            format!("tests/fixtures/flow/{n}.yml"),
            "-i".into(),
            ini,
        ];
        args.extend(extra.split_whitespace().map(String::from));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let (stdout, _) = run(&refs, &format!("/tmp/ransible-it-flow-{n}"));
        let want = std::fs::read_to_string(dir.join(format!("{n}.expected"))).unwrap();
        assert_eq!(norm(&stdout), want, "flow {n} differs from real Ansible");
    }
}

/// Cross-distro fact + interpreter discovery parity against real ansible on the
/// local host (explicit inventory host, so discovery runs just like a remote
/// target). Skips when ansible-playbook is unavailable.
#[test]
fn setup_facts_and_discovery_match_ansible() {
    use std::process::Stdio;
    let status = std::process::Command::new("sh")
        .arg("-c")
        .arg("command -v ansible-playbook")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let Ok(st) = status else { return };
    if !st.success() {
        eprintln!("skipping setup_facts_and_discovery_match_ansible: ansible-playbook not found");
        return;
    }
    let dir = format!("/tmp/ransible-it-factsparity-{}", std::process::id());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        format!("{dir}/inv.ini"),
        "[probe]\nlocalhost ansible_connection=local\n",
    )
    .unwrap();
    std::fs::write(
        format!("{dir}/facts.yml"),
        r##"- name: selected facts
  hosts: all
  gather_facts: true
  tasks:
    - copy:
        dest: "{{ out }}"
        content: "{{ {
          'discovered': ansible_facts.discovered_interpreter_python | default('__NA__'),
          'python_executable': ansible_facts.python.executable | default('__NA__'),
          'distribution': ansible_facts.distribution | default('__NA__'),
          'distribution_version': ansible_facts.distribution_version | default('__NA__'),
          'distribution_major_version': ansible_facts.distribution_major_version | default('__NA__'),
          'distribution_release': ansible_facts.distribution_release | default('__NA__'),
          'distribution_file_path': ansible_facts.distribution_file_path | default('__NA__'),
          'distribution_file_variety': ansible_facts.distribution_file_variety | default('__NA__'),
          'os_family': ansible_facts.os_family | default('__NA__'),
          'pkg_mgr': ansible_facts.pkg_mgr | default('__NA__'),
          'service_mgr': ansible_facts.service_mgr | default('__NA__'),
          'lsb': ansible_facts.lsb | default('__NA__'),
          'virtualization_type': ansible_facts.virtualization_type | default('__NA__'),
          'processor_vcpus': ansible_facts.processor_vcpus | default('__NA__'),
          'processor_nproc': ansible_facts.processor_nproc | default('__NA__'),
          'system_capabilities_enforced': ansible_facts.system_capabilities_enforced | default('__NA__'),
          'interfaces': ansible_facts.interfaces | default([]) | sort,
          'all_ipv4_addresses': ansible_facts.all_ipv4_addresses | default([]) | sort
        } | to_json }}"
"##,
    )
    .unwrap();
    let real_out = format!("{dir}/real.json");
    let st = std::process::Command::new("ansible-playbook")
        .args([
            &format!("{dir}/facts.yml"),
            "-i",
            &format!("{dir}/inv.ini"),
            "-e",
            &format!("out={real_out}"),
        ])
        .env("ANSIBLE_NOCOLOR", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "real ansible-playbook failed on facts.yml");
    let rb_out = format!("{dir}/rb.json");
    let (stdout, rc) = run(
        &[
            "playbook",
            &format!("{dir}/facts.yml"),
            "-i",
            &format!("{dir}/inv.ini"),
            "-e",
            &format!("out={rb_out}"),
        ],
        &format!("{dir}/work"),
    );
    assert_eq!(rc, 0, "ransible failed: {stdout}");
    let real: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&real_out).unwrap()).unwrap();
    let mine: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&rb_out).unwrap()).unwrap();
    assert_eq!(
        mine, real,
        "selected facts/discovery differ from real ansible"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Interpreter discovery: explicit path var/env disable discovery, and a
/// python2-named fallback candidate is discovered with the same warning text.
/// Skips when real ansible-playbook is unavailable.
#[test]
fn interpreter_discovery_explicit_and_python2_fallback_match_ansible() {
    use std::process::Stdio;
    let py = Command::new("sh")
        .args(["-c", "command -v python3"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    if py.is_empty()
        || !Command::new("sh")
            .args(["-c", "command -v ansible-playbook"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    {
        eprintln!("skipping interpreter_discovery_explicit_and_python2_fallback_match_ansible");
        return;
    }
    let dir = format!("/tmp/ransible-it-interp-{}", std::process::id());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        format!("{dir}/inv.ini"),
        "localhost ansible_connection=local\n",
    )
    .unwrap();
    std::fs::write(
        format!("{dir}/python2"),
        format!("#!/bin/sh\nexec {py} \"$@\"\n"),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut pm = std::fs::metadata(format!("{dir}/python2"))
            .unwrap()
            .permissions();
        pm.set_mode(0o755);
        std::fs::set_permissions(format!("{dir}/python2"), pm).unwrap();
    }
    std::fs::write(
        format!("{dir}/p.yml"),
        r##"- hosts: localhost
  gather_facts: false
  tasks:
    - command: /bin/true
    - copy:
        dest: "{{ out }}"
        content: "{{ {'disc': ansible_facts.discovered_interpreter_python | default('__NA__')} | to_json }}"
"##,
    )
    .unwrap();
    let warning = |s: &str| -> Vec<String> {
        s.lines()
            .filter(|l| {
                l.contains("[WARNING]: Host 'localhost' is using the discovered Python interpreter")
            })
            .map(|l| l.trim().to_string())
            .collect()
    };
    let run_engine = |bin: &str,
                      extra: &[&str],
                      out: &str,
                      env: &[(&str, String)]|
     -> (String, String, std::process::ExitStatus) {
        let mut c = Command::new(bin);
        if bin == env!("CARGO_BIN_EXE_ransible") {
            c.arg("playbook");
        }
        c.args([
            &format!("{dir}/p.yml"),
            "-i",
            &format!("{dir}/inv.ini"),
            "-e",
            &format!("out={out}"),
        ])
        .args(extra)
        .env("ANSIBLE_NOCOLOR", "1")
        .env("NO_COLOR", "1")
        .env(
            "PATH",
            format!("{dir}:{}", std::env::var("PATH").unwrap_or_default()),
        )
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let o = c.output().unwrap();
        (
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
            o.status,
        )
    };
    type Scenario<'a> = (&'a str, Vec<&'a str>, Vec<(&'a str, String)>);
    let explicit_arg = format!("ansible_python_interpreter={py}");
    let scenarios: Vec<Scenario> = vec![
        ("explicit_var", vec!["-e", explicit_arg.as_str()], vec![]),
        (
            "explicit_env",
            vec![],
            vec![("ANSIBLE_PYTHON_INTERPRETER", py.clone())],
        ),
        (
            "python2_fallback",
            vec![
                "-e",
                "{\"ansible_interpreter_python_fallback\":[\"python2\"]}",
            ],
            vec![],
        ),
    ];
    for (name, extra, env) in scenarios {
        let real_out = format!("{dir}/{name}.real.json");
        let rb_out = format!("{dir}/{name}.rb.json");
        let (ro, re, rs) = run_engine("ansible-playbook", &extra, &real_out, &env);
        let (bo, be, bs) = run_engine(env!("CARGO_BIN_EXE_ransible"), &extra, &rb_out, &env);
        assert!(rs.success(), "real {name} failed: {ro}\n{re}");
        assert!(bs.success(), "ransible {name} failed: {bo}\n{be}");
        let rj: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&real_out).unwrap()).unwrap();
        let bj: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&rb_out).unwrap()).unwrap();
        assert_eq!(bj, rj, "{name}: discovered interpreter differs");
        let rw = warning(&format!("{ro}\n{re}"));
        assert_eq!(
            warning(&format!("{bo}\n{be}")),
            rw,
            "{name}: discovery warning differs"
        );
        if name == "python2_fallback" {
            assert_eq!(
                rj["disc"],
                format!("{dir}/python2"),
                "real did not discover python2 wrapper"
            );
            assert_eq!(rw.len(), 1, "{name}: expected one warning, got {rw:?}");
        } else {
            assert_eq!(rj["disc"], "__NA__");
            assert!(
                rw.is_empty(),
                "{name}: explicit path emitted warning {rw:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn k8s_modules_use_kubectl_cli() {
    if cfg!(windows) {
        return;
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let fake_bin = root.join("tests/fixtures/k8s");
    let state =
        std::env::temp_dir().join(format!("ransible-k8s-state-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&state);
    let path = format!(
        "{}:{}",
        fake_bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new(env!("CARGO_BIN_EXE_ransible"))
        .args([
            "playbook",
            "tests/fixtures/k8s/playbook.yml",
            "-i",
            "tests/fixtures/compat/inv_local.ini",
        ])
        .env("PATH", path)
        .env("K8S_FAKE_STATE", &state)
        .env("NO_COLOR", "1")
        .current_dir(root)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "k8s fake playbook failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("\"msg\": \"True|create|1|2|cm1\""),
        "{stdout}"
    );
    assert!(stdout.contains("\"msg\": \"False|update|1|2\""), "{stdout}");
    assert!(stdout.contains("\"msg\": \"True|update|2|3\""), "{stdout}");
    assert!(stdout.contains("\"msg\": \"False|True|1|2\""), "{stdout}");
    assert!(
        stdout.contains("\"msg\": \"False|False|0|Failed to find API"),
        "{stdout}"
    );
    assert!(
        stdout.contains("\"msg\": \"True|delete|Success\""),
        "{stdout}"
    );
    assert!(stdout.contains("\"msg\": \"False|delete|0\""), "{stdout}");
    assert!(stdout.contains("\"msg\": \"True|3|3\""), "{stdout}");
    assert!(stdout.contains("\"msg\": \"False|3\""), "{stdout}");
    assert!(
        stdout.contains("\"msg\": \"False|current replicas 1 does not match"),
        "{stdout}"
    );
    let _ = std::fs::remove_file(&state);
}
