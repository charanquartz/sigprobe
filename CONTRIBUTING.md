# Contributing to SigProbe

Thank you for your interest in contributing to **SigProbe**!

## Development Setup

See [BUILD.md](BUILD.md) for full Rust, GTK4, Libadwaita, and OpenOCD installation instructions.

```bash
# 1. Fork and clone the repository
git clone https://github.com/<your-username>/sigprobe.git
cd sigprobe

# 2. Create a feature or fix branch off main
git checkout -b feat/my-improvement
```

No physical JTAG/SPI/Renesas hardware is required to contribute — use the built-in 6-board fleet simulator (`--mode sim-fleet` / `--mode sim-nominal`) to verify CLI and GUI changes end-to-end.

## Required Checks Before Opening a Pull Request

All pull requests targeting `main` must pass the automated CI checks:

```bash
# Formatting (must be clean)
cargo fmt --all -- --check

# Strict Clippy lints (zero warnings)
cargo clippy --workspace --all-targets -- -D warnings

# Unit & integration tests
cargo test --workspace

# Release build & simulator smoke test
cargo build --release --workspace
./target/release/sigprobe-cli --mode sim-fleet check
```

## Pull Request & Commit Standards

- **Pull requests required:** Direct pushes to `main` are blocked. Open a PR against `main` from your fork or feature branch.
- **Signed commits:** Commits merged into `main` must be cryptographically signed (GPG or SSH commit signing).
- **Conventional Commits:** Prefix commit messages and PR titles with a standard type (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`, `ci:`).
- **Focused changes:** Keep each PR scoped to a single feature, fix, or refactor, and include tests in `crates/sigprobe-core/tests/` for core diagnostic or protocol logic.
- **Linear history:** PRs are merged via **Squash** or **Rebase**.

## Reporting Issues

- Use the [Bug Report](https://github.com/charanquartz/sigprobe/issues/new?template=bug_report.yml) or [Feature Request](https://github.com/charanquartz/sigprobe/issues/new?template=feature_request.yml) templates.
- For security vulnerabilities, please follow [SECURITY.md](SECURITY.md) instead of opening a public issue.
