# Install

Download a Linux x86_64 release binary from the GitHub releases page (glibc or static musl; built on the self-hosted Proxmox runner), or build:

```sh
cargo build --release          # full binary incl. web UI
cargo build --release --no-default-features   # lean runner, no server
```

Drop-in names: symlink the binary as `ansible-playbook`, `ansible`, `ansible-vault`,
`ansible-inventory`, `ansible-galaxy`, `ansible-doc`, `ansible-config` or `ansible-pull`.
