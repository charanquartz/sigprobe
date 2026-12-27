# Changelog

All notable changes to **SigProbe** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.0] - 2026-12-27

### Fixed
- Flasher no longer stalls when OpenOCD emits large output (pipes are drained concurrently).
- Verify only passes when OpenOCD's transcript confirms it; target CRC/SHA are no longer claimed without a verify.
- OpenOCD timeout now scales with image size; readback dumps use a unique per-run file name.
- Synced all GUI views (`Settings`, `Logs`, `Flash`, `Agent Hub`, `Target Detail`) after **Reset Defaults**, **Import Settings**, **Reload from Disk**, header/palette theme switches, and worker alias/USB rule changes, with re-entrancy and entry-focus guards.
- Applied window `sigprobe-light`/`sigprobe-dark` CSS classes synchronously in `apply_theme`, expanded `Logs` poll interval choices to include `250 ms`–`10 s`, lowered worker poll clamp to `250 ms`, and added `19200` baud to Renesas detail controls.
- Fixed Light-mode CSS specificity overrides on `suggested-action`, `destructive-action`, `spinbutton > button`, `entry button`, and `toast button.flat`, plus native `24×24` circular `windowcontrols > button > image` rendering (eliminating oval pills and double rings).

### Changed
- Redesigned buttons across the workbench around a unified 4-tier system (`32 px` standard, `30 px` headerbar, `26 px` `.btn-compact`, `24 px` `.cmd-chip` strictly for presets/`Ctrl+K`), seamless border-collapsed `.linked` button groups, and properly scoped `menubutton > button` styling.
- Redesigned **Settings** with a `● Auto-saved` status pill (pulsing to `Saved just now` on changes) aligned beside `[Copy Path]`, symbolic icons on all 6 categories, linked log-clear buttons, and a dedicated red-tinted **Danger Zone** card for **Reset Defaults**.

### Added
- **AI Agent Hub & MCP `2026-07-28` Server** (`sigprobe-core::mcp`, `sigprobe-core::mcp_http`, `sigprobe-cli mcp`, `sigprobe-cli mcp-http`, GUI `Agent Hub` tab `Ctrl+6`): pure-Rust stateless MCP `2026-07-28` server (with legacy `2024-11-05`–`2025-11-25` `initialize` back-compat) over both **stdio** and **Streamable HTTP** (`POST /mcp`, Origin `403` guard, `-32022` unsupported-version error, optional Bearer auth, SSE progress). Includes `server/discover`, `outputSchema`, inline SVG `icons`, pagination, caching hints (`ttlMs`/`cacheScope`), **34 tools** (diagnostics, sweeps, `mem_dump`, `target_reset`, `usb_permission_check`, `audit_query`, `config_get/set_alias/set_rule`, `report_export`, `flash_presets`, `capabilities`, double-locked flash writers), **5 static resources**, **4 RFC-6570 resource templates**, **5 prompts**, `completion/complete`, `io.modelcontextprotocol/tasks` (`tasks/get`, `tasks/update`, `tasks/cancel`), MRTR `input_required` elicitation, and a 5-tab GUI (`Setup`, `Tools`, `Resources`, `Tasks & RPC`, `Activity`) with an embedded localhost HTTP server toggle.
- New CLI commands: `mcp`, `mcp-http`, `diagnose [--json]`, `agent-config [--client] [--transport stdio|http] [--url]`, and `capabilities [--compact]`.
- **Dedicated Settings View (`Ctrl+9`)** covering General (theme, startup mode, polling, start paused, toast toggle, USB hotplug rescan), Logs & Retention (session log max entries/max age, agent audit JSONL enable/path/max events/max age days, live `Prune Logs Now`), Hardware Probes (JTAG/SWD, Cheetah SPI, Renesas SCIF defaults & custom `.cfg`/`cheetah.so` paths), Flasher Safety (live confirm dialog toggle, pipeline defaults, min/max OpenOCD timeouts, history limit), MCP & Agents (default armed state, HTTP bind, allowed extra origins, Bearer auth token, task TTL, max retained tasks), and Backup & Reset (export/import/reload JSON & reset defaults). All fields persist in `~/.config/sigprobe/config.json` with backward-compatible `#[serde(default)]`.
- Fixed 2-column split jumping and metric separator jitter across **Agent Hub**, **Flash Programmer**, **Target Detail**, and shared metric strips using locked `gtk4::Paned`, `homogeneous(true)`, `SizeGroup`, and `width_chars`; unwrapped Resource viewer output into clean JSON/Markdown/plain text.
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

[0.3.0]: https://github.com/charanquartz/sigprobe/releases/tag/v0.3.0
[0.2.0]: https://github.com/charanquartz/sigprobe/releases/tag/v0.2.0
[0.1.0]: https://github.com/charanquartz/sigprobe/releases/tag/v0.1.0
