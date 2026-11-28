# Install

Download a release binary from the GitHub releases page (Linux gnu/musl, macOS, Windows), or build:

```sh
cargo build --release          # full binary incl. web UI
cargo build --release --no-default-features   # lean runner, no server
```

Drop-in names: symlink the binary as `ansible-playbook`, `ansible`, `ansible-vault`,
`ansible-inventory`, `ansible-galaxy`, `ansible-doc`, `ansible-config` or `ansible-pull`.
