# Contributing to GnomeASR

Thank you for helping improve **GnomeASR**!

## Development Prerequisites (Fedora 44)

```bash
sudo dnf install -y git cargo rust rustfmt clippy gtk4-devel libadwaita-devel libsoup3-devel cairo-devel desktop-file-utils ShellCheck
```

## Local Checks Before Opening a Pull Request

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
bash -n install.sh uninstall.sh scripts/*.sh
desktop-file-validate data/io.github.OleksiyM.GnomeASR.desktop.in
./scripts/check-version.sh
```

## Guidelines

- Keep the idle footprint at **0% CPU** (do not leave background timers or redraw loops running while `Idle`).
- Keep audio capture strictly in RAM unless the user explicitly invokes **Save .wav** on failure.
- Ensure any UI strings added in `src/i18n.rs` cover `En`, `Ru`, and `Uk`.
