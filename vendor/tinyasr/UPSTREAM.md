# Vendored `tinyasr`

This directory contains the zero-dependency Rust source crate of [`tinyasr`](https://github.com/dkaraush/tinyasr) vendored directly to avoid downloading the ~2 GB upstream Git repository (which stores all quantized model files in Git history) during builds and CI.

- **Upstream repository:** `https://github.com/dkaraush/tinyasr`
- **Commit:** `39021c5372df3d311c9968583c60331e03ab097b`
- **API version:** `10` (`tinyasr::version()`)
- **License:** `GPL-3.0-or-later` (see `LICENSE`)

## Local adjustments

- `Cargo.toml`: removed `[profile.release]` (ignored for non-root packages) and changed `crate-type` from `["rlib", "staticlib"]` to `["rlib"]` to skip emitting an unused `libtinyasr.a`.
