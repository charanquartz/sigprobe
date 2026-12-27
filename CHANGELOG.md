# Changelog

All notable changes to **SigProbe** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed
- Flasher no longer stalls when OpenOCD emits large output (pipes are drained concurrently).
- Verify only passes when OpenOCD's transcript confirms it; target CRC/SHA are no longer claimed without a verify.
- OpenOCD timeout now scales with image size; readback dumps use a unique per-run file name.

### Added
- Confirmation dialog before erase/write on live hardware; CLI `flash erase|write` require `--yes` on live hardware.
- USB hotplug changes trigger an immediate re-scan.
- `.deb` reloads udev rules on install.

## [0.2.0] - 2026-12-27

### Added
- **Fleet Overview Visual Telemetry Deck** — Radial Fleet Health arc gauge (`0–100%`), stacked diagnostic check distribution bar, poll latency & USB flap metrics, channel signal comparison bar matrix, and live USB bus power draw (`mA BUS`) badge.
- **4-Channel Protocol Logic Timing Analyzer (`Logic` tab)** — Saleae-inspired digital timing diagram for JTAG/SWD, Cheetah SPI, and Renesas SCIF with `1×/2×/4×` zoom, trigger edge selector (`↑/↓/↕`), freeze toggle, and live decoded protocol packet pills.
- **Voltage Rail Tolerance Meter (`0–5.5 V`)** — Live `±5%` nominal tolerance band with status indicator (`IN SPEC`, `DRIFT`, `BROWNOUT`, `NO RAIL`).
- **Live JTAG Scan Chain Topology Diagram** — Visual `TDI → [TAP#0] → [TAP#1] → TDO` chain with IR length and JEDEC IDCODE pills.
- **Renesas SCIF UART Health & 6-LED Modem Bank** — Framing/parity/overrun/break counters and live `TIOCMGET` `CTS/DSR/DCD/RI/RTS/DTR` LED bank.
- **Flash Bank 32-Sector Memory Map & 5-Stage Pipeline Stepper** — Real-time address/length sector highlighting (`PARSE → ERASE → PROGRAM → VERIFY CRC → RESET`) plus live hex/ASCII search filter.
- **Bench Lab Soak Whisker & p95 Latency Chart** — Per-device Min/Avg/Max signal range visualization with calibrated `75%` pass gate.
- **Quick Command Palette (`Ctrl+K`)** — Keyboard-first command launcher for views, simulator profiles, active probes, exports, and themes.
- **Visual Gallery ([SCREENSHOTS.md](SCREENSHOTS.md))** — 10 full-resolution desktop screenshots covering Live Hardware and the 6-Board Lab Fleet simulator.
- Live Cairo physical IDC-10 / IDC-20 PCB connector schematic (polarization keyway notch, chamfered gold Pin-1 pad, live logic-state pad coloring, and silkscreen pin labels) in the Pinout tab.
- Open-source community and governance suite (`LICENSE`, `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`, `CODEOWNERS`, Dependabot config, and GitHub Issue/PR templates).
- GitHub CodeQL static analysis workflow for Rust and GitHub Actions.

### Changed
- Redesigned `sigprobe-gui` with a Precision Instrument Graphite dark theme (`#090b0f` recessed instrument wells, `#0e1116` canvas, monochrome grouped sidebar, phosphor oscilloscopes, spectrum-style frequency sweep bars, recessed terminal frames, and clickable fleet cards).
- Replaced truncated `AdwComboRow` dropdowns in the Flash Programmer with full-width stacked inspector fields and compact toggle rows so the configuration panel fits cleanly above the fold.

### Fixed
- Fixed stray Cairo diagonal stroke into the `FLEET HEALTH` radial arc gauge by resetting paths (`cr.new_path()`) before every standalone `cr.arc(...)` call across all Cairo widgets.
- Fixed stacked check distribution segment gap math, minimum `POLL LATENCY` bar visibility, and right-edge `IDLE` label alignment when disconnected.
- Fixed disconnected `Logic` tab falsely flagging `CH3 TDO / SWO` red and shifted first decoded packet pills clear of the `T↑` trigger cursor.
- Added standby visuals for disconnected `UartHealthChart` and idle `SoakStatsChart`, fixed orphan `"0"` wrapping on soak stability rows, wired live address/length updates to `FlashMemoryMap`, and prevented bottom-line clipping in `udev` rules preview.
- Fixed dark-mode initialization order by applying `ForceDark` after `AdwApplication::startup` completes.
- Fixed empty-state fingerprint initialization so `TAP Chain (IDCODE)` and `Saved Custom Device Rules` always render cleanly on first paint.
- Fixed literal `&amp;` rendering in `Hardware Poll Interval` and prevented disconnected `0.00 V` GND pins from highlighting as energized rails.

## [0.1.0] - 2026-12-27

### Added
- Native Rust + GTK4 + Libadwaita desktop workbench (`sigprobe`) and headless CLI (`sigprobe-cli`).
- Unlimited multi-board fleet monitoring for JTAG/SWD probes, Total Phase Cheetah SPI adapters (`1679:2001`), and Renesas boards with SCIF UART console.
- Renesas JTAG/SWD firmware image flasher supporting `.mot`/`.srec`, `.hex`, `.bin`, and `.elf` with CRC-32 & SHA-256 verification.
- Bench Lab soak stress testing, Golden Baseline capture/diff regression gates, and Markdown/JSON/CSV report exporters.
- Built-in 6-board lab fleet simulator (`--mode sim-fleet`, `--mode sim-nominal`) for hardware-free testing and CI verification.
- Linux release packaging (`.tar.gz`, `.deb`, and `SHA256SUMS.txt`), GNOME desktop integration, and non-root `99-sigprobe.rules` udev rules.

[0.2.0]: https://github.com/charanquartz/sigprobe/releases/tag/v0.2.0
[0.1.0]: https://github.com/charanquartz/sigprobe/releases/tag/v0.1.0
