# Contributing to linux-perch

Contributions, bug reports, and compositor test reports are welcome!

## Prerequisites

- Rust toolchain (`rustup` stable, Edition 2024)
- `libxkbcommon-dev` (for Wayland XKB keymap handling)
- `xvfb` (optional, for running headless X11 E2E smoke tests)

```bash
# Ubuntu / Debian
sudo apt-get install -y libxkbcommon-dev xvfb
```

## Verification Checklist

Before opening a pull request, please verify:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
./target/release/linux-perch --screenshots /tmp/perch-shots
xvfb-run -a -s "-screen 0 1920x1080x24" ./target/release/linux-perch --backend x11 --dock --smoke-exit-ms 1500
```

## Guidelines

- Keep PRs focused (one fix or one feature per PR).
- Avoid adding GTK, Qt, Electron, or WebView dependencies — `linux-perch` aims to stay fast, tiny, and pure Rust.
- Keep UI text localized in both `src/i18n/en.rs` and `src/i18n/tr.rs`.
- Use conventional commit prefixes (`feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `chore:`).
