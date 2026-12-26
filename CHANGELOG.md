# Changelog

All notable changes to **SigProbe** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Open-source community and governance suite (`LICENSE`, `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`, `CODEOWNERS`, Dependabot config, and GitHub Issue/PR templates).
- GitHub CodeQL static analysis workflow for Rust and GitHub Actions.

## [0.1.0] - 2026-12-27

### Added
- Native Rust + GTK4 + Libadwaita desktop workbench (`sigprobe`) and headless CLI (`sigprobe-cli`).
- Unlimited multi-board fleet monitoring for JTAG/SWD probes, Total Phase Cheetah SPI adapters (`1679:2001`), and Renesas boards with SCIF UART console.
- Renesas JTAG/SWD firmware image flasher supporting `.mot`/`.srec`, `.hex`, `.bin`, and `.elf` with CRC-32 & SHA-256 verification.
- Bench Lab soak stress testing, Golden Baseline capture/diff regression gates, and Markdown/JSON/CSV report exporters.
- Built-in 6-board lab fleet simulator (`--mode sim-fleet`, `--mode sim-nominal`) for hardware-free testing and CI verification.
- Linux release packaging (`.tar.gz`, `.deb`, and `SHA256SUMS.txt`), GNOME desktop integration, and non-root `99-sigprobe.rules` udev rules.

[Unreleased]: https://github.com/charanquartz/sigprobe/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/charanquartz/sigprobe/releases/tag/v0.1.0
