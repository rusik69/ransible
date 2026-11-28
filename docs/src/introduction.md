# ransible

ransible runs existing Ansible inventories, playbooks and roles from a single static Rust binary,
and ships an AWX-style web UI and REST API in the same binary.

Compatibility is measured, not assumed: the test-suite replays playbooks through real
`ansible-playbook` and compares output, return values and remote state.
