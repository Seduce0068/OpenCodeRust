# Cross-platform support (Track 1)

This document describes the current cross-platform status of OpenCodeRust.
It is intentionally factual: Linux is the primary/native path, while macOS and
Windows support is tracked as compatibility boundaries with CI cross-checks.

## Status matrix

| Target | Status | Notes |
| --- | --- | --- |
| Linux (x86_64/aarch64) | Supported (primary) | Full CI gates (`fmt`, `clippy`, `check`, `test`, `build --release`, `cargo audit`) run on Linux via the reusable workflow. |
| macOS | Compatibility (CI cross-check) | GitHub Actions `cross-platform` job runs `cargo check --workspace --all-targets --locked` and `cargo test --workspace --all-targets --locked --no-run` on `macos-latest`. Unix code paths are shared with Linux where possible. |
| Windows | Compatibility (CI cross-check) | GitHub Actions `cross-platform` job runs `cargo check --workspace --all-targets --locked` and `cargo test --workspace --all-targets --locked --no-run` on `windows-latest`. Windows-specific shell/permission behavior is isolated behind `cfg(windows)` / non-Unix fallbacks. |
| Android (Termux) | Best-effort / manual | No dedicated CI runner in this repository. Build is possible in a Rust-capable Termux environment for selected crates/binaries, but terminal/PTY/tooling behavior depends on the Termux environment. |

## OS boundary notes

- **Shell execution**: `opencode-tool` bash tool uses `cmd /C` on Windows and `bash -c` on Unix. Session shell execution resolves a default shell per OS (`COMSPEC` on Windows, `$SHELL`/`/bin/bash` on Unix) and keeps explicit shell selection.
- **Process termination**: Unix process-tree termination uses process groups/signals; non-Unix paths fall back to child kill semantics.
- **File permissions**: credential/config/log files use restrictive Unix modes (`0600`/`0700`) where supported. Windows keeps direct-write/fallback behavior (no Unix mode bits).
- **PTY**: `portable-pty` is used for server PTY support and is declared as a workspace dependency; platform-specific behavior follows the upstream crate.
- **Paths**: prefer `std::path::PathBuf` / `join` for filesystem paths; avoid introducing new hard-coded `/` separators in runtime logic.

## Build / verification

### Linux (primary)
```bash
cargo fmt --all -- --check
CARGO_TARGET_DIR=/tmp/cargo-target cargo check --workspace --all-targets --locked
CARGO_TARGET_DIR=/tmp/cargo-target cargo test --workspace --all-targets --locked
```

### macOS
```bash
cargo check --workspace --all-targets --locked
cargo test --workspace --all-targets --locked --no-run
# optionally run tests when the local environment is prepared
```

### Windows (PowerShell)
```powershell
cargo check --workspace --all-targets --locked
cargo test --workspace --all-targets --locked --no-run
# optionally run tests when the local environment is prepared
```

### Android (Termux, manual / best-effort)
```bash
pkg install rust git
cargo check --workspace --locked
# or build a specific binary/crate as needed
```

## Known constraints

- Linux remains the reference platform; macOS/Windows CI is a compatibility gate, not a full release-packaging pipeline.
- Some Unix-only tests are gated with `#[cfg(unix)]` and are intentionally skipped on Windows.
- Android/Termux is not covered by GitHub-hosted CI in this repository.
- Runtime behavior for local shell/tooling depends on host-installed tools (`git`, shells, language servers, ripgrep, etc.).

## CI

- `.github/workflows/ci.yml` keeps the existing Linux reusable gates job (authoritative full test lane).
- `.github/workflows/ci.yml` adds a `cross-platform` matrix job for `macos-latest` and `windows-latest` that runs `cargo check` and `cargo test --no-run` to catch cross-platform compile/test-target regressions early while avoiding OS-fragile runtime test flakes.
