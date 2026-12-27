# SigProbe Screenshots (`v0.3.0`)

Visual tour of the **SigProbe** native Linux hardware diagnostics workbench (**Rust + GTK4 + Libadwaita**) rendered in the Precision Instrument Graphite theme.

> Every screenshot below was captured directly from `sigprobe` at `1440×900` using the built-in **6-Board Lab Fleet** simulator and **Live Hardware** mode.

## Contents

- [Fleet Overview (6-Board Lab Fleet)](#fleet-overview-6-board-lab-fleet)
- [Fleet Overview (Live Hardware & USB Bus Inspector)](#fleet-overview-live-hardware--usb-bus-inspector)
- [JTAG / SWD Telemetry, Rail Meter & TAP Scan Chain](#jtag--swd-telemetry-rail-meter--tap-scan-chain)
- [JTAG / SWD 4-Channel Logic Timing Analyzer](#jtag--swd-4-channel-logic-timing-analyzer)
- [Physical IDC-20 PCB Pinout Schematic](#physical-idc-20-pcb-pinout-schematic)
- [Total Phase Cheetah SPI Timing & Packet Decoder](#total-phase-cheetah-spi-timing--packet-decoder)
- [Renesas Board SCIF UART Counters & Modem LEDs](#renesas-board-scif-uart-counters--modem-leds)
- [Renesas JTAG Flash Programmer & Sector Map](#renesas-jtag-flash-programmer--sector-map)
- [AI Agent Hub — Setup (stdio & Streamable HTTP)](#ai-agent-hub--setup-stdio--streamable-http)
- [AI Agent Hub — Tools & Schema Sandbox](#ai-agent-hub--tools--schema-sandbox)
- [AI Agent Hub — Resources, Templates & Prompts](#ai-agent-hub--resources-templates--prompts)
- [AI Agent Hub — Tasks & MCP 2026-07-28 Protocol Tester](#ai-agent-hub--tasks--mcp-2026-07-28-protocol-tester)
- [AI Agent Hub — Activity Log](#ai-agent-hub--activity-log)
- [Settings & Log Retention (`Ctrl+9`)](#settings--log-retention-ctrl9)
- [Bench Lab Soak Runner & Golden Baseline Diff](#bench-lab-soak-runner--golden-baseline-diff)
- [Quick Command Palette (`Ctrl+K`)](#quick-command-palette-ctrlk)

---

## Fleet Overview (6-Board Lab Fleet)

Radial fleet health gauge, stacked diagnostic check distribution bar, poll latency & USB flap telemetry, per-channel signal comparison matrix, and live multi-board phosphor scopes across 6 simultaneous probes and boards.

![Fleet Overview — 6-Board Lab Fleet](docs/screenshots/01-fleet-overview.png)

---

## Fleet Overview (Live Hardware & USB Bus Inspector)

Live hardware standby mode with host environment checks (`OpenOCD`, `plugdev`/`dialout` permissions), total USB bus power draw (`mA BUS`), and live `/sys/bus/usb` enumeration with one-click custom `VID:PID` mapping.

![Fleet Overview — Live Hardware](docs/screenshots/10-live-hardware-overview.png)

---

## JTAG / SWD Telemetry, Rail Meter & TAP Scan Chain

Target `VTref` horizontal rail tolerance meter (`±5%` safe zone), dual-trace signal & voltage oscilloscope, `100 kHz–12 MHz` TCK frequency sweep bar chart, and live IEEE 1149.1 `TDI → TAP#0 → TAP#1 → TDO` scan chain topology with JEDEC IDCODE decoding.

![JTAG / SWD Telemetry & TAP Chain](docs/screenshots/02-jtag-telemetry.png)

---

## JTAG / SWD 4-Channel Logic Timing Analyzer

Saleae-inspired 4-channel protocol timing diagram (`TCK/SWCLK`, `TMS/SWDIO`, `TDI`, `TDO/SWO`) with `1×/2×/4×` zoom, rising/falling/any edge trigger cursor (`T↑`), waveform freeze, and live decoded TAP state & IDCODE overlay pills.

![JTAG / SWD Logic Timing Analyzer](docs/screenshots/03-jtag-logic-analyzer.png)

---

## Physical IDC-20 PCB Pinout Schematic

Live Cairo top-view `IDC-20` (and `IDC-10` Cortex) PCB shroud schematic featuring a chamfered gold Pin-1 pad, polarization keyway notch, real-time logic-state pad coloring, and paired odd/even voltage and pin-state telemetry rows.

![Physical IDC-20 PCB Pinout Schematic](docs/screenshots/04-jtag-pinout-pcb.png)

---

## Total Phase Cheetah SPI Timing & Packet Decoder

4-channel SPI bus analyzer (`SS0#`, `SCLK`, `MOSI`, `MISO`) with live NOR Flash JEDEC (`0x9F`) and status register (`RDSR1`/`RDSR2`) packet decoding alongside Cheetah SPI mode, clock, chip-select, and `+5V` target power controls.

![Cheetah SPI Timing & Packet Decoder](docs/screenshots/05-cheetah-spi-logic.png)

---

## Renesas Board SCIF UART Counters & Modem LEDs

Renesas family preset selector (`RA`, `RX`, `R-Car`, `RZ/G2`, `RH850`, `RL78`), `TIOCGICOUNT` framing/parity/overrun/break error counters, and a live 6-LED `TIOCMGET` modem signal bank (`CTS`, `DSR`, `DCD`, `RI`, `RTS`, `DTR`).

![Renesas Board SCIF UART Counters & Modem LEDs](docs/screenshots/06-renesas-uart-health.png)

---

## Renesas JTAG Flash Programmer & Sector Map

Motorola S-Record / Intel HEX / BIN / ELF image parser with CRC-32 & SHA-256 digests, 32-sector visual Flash Bank Sector Map, 5-stage pipeline stepper (`PARSE → ERASE → PROGRAM → VERIFY CRC → RESET`), live throughput metrics, and colorized verification logs.

![Renesas JTAG Flash Programmer & Sector Map](docs/screenshots/07-flash-programmer.png)

---

## AI Agent Hub — Setup (stdio & Streamable HTTP)

Dedicated **Agent Hub (`Ctrl+6`)** workspace for configuring AI coding agents (**Antigravity / Gemini**, **Claude Code / Desktop**, **Codex CLI TOML**, **Cursor**, **Generic MCP**) over **stdio** or **Streamable HTTP (`POST /mcp`)**, with an embedded localhost HTTP server toggle, read-only / armed write policy controls, environment readiness checks, and copy-ready CLI commands.

![AI Agent Hub — Setup](docs/screenshots/11-agent-hub-setup.png)

---

## AI Agent Hub — Tools & Schema Sandbox

Interactive explorer for all **34 MCP tools** with category filtering, `RO` / `CFG` / `WRITE` / `TASK` badges, JSON arguments editor, `Schema` (`inputSchema` + `outputSchema`) inspection, one-click `Diagnose`, live structured JSON-RPC output, and shared JSONL audit stream logging.

![AI Agent Hub — Tools & Sandbox](docs/screenshots/12-agent-hub-sandbox.png)

---

## AI Agent Hub — Resources, Templates & Prompts

Browse and execute all **5 static resources**, **4 dynamic RFC-6570 resource templates** (`sigprobe://device/{kind}/{slot}`, `.../checks`, `flash/preset/{family}`, `audit/recent/{limit}`), **5 guided prompts**, and `completion/complete` argument lookup.

![AI Agent Hub — Resources & Prompts](docs/screenshots/13-agent-hub-resources.png)

---

## AI Agent Hub — Tasks & MCP 2026-07-28 Protocol Tester

Live JSON-RPC tester for `server/discover`, `resources/templates/list`, async `sigprobe_soak` tasks, and `-32022` version-mismatch checks alongside the `io.modelcontextprotocol/tasks` panel (`Approve` / `Cancel` / `Refresh`).

![AI Agent Hub — Tasks & Protocol](docs/screenshots/14-agent-hub-protocol.png)

---

## AI Agent Hub — Activity Log

Live searchable and filterable tail of the shared JSONL audit stream (`~/.local/state/sigprobe/agent-events.jsonl`) across external MCP stdio clients, Streamable HTTP agents, and the in-app sandbox, with `SANDBOX` / `MCP` / `HTTP` source pills and `PASS` / `DENIED` / `ERR` status badges.

![AI Agent Hub — Activity Log](docs/screenshots/15-agent-hub-activity.png)

---

## Settings & Log Retention (`Ctrl+9`)

Unified 6-category Settings view (`General`, `Logs & Retention`, `Hardware Probes`, `Flasher Safety`, `MCP & Agents`, `Backup & Reset`) with a live `Auto-saved` status pill, symbolic category icons, session/audit log count & age limits, one-click pruning, OpenOCD timeout bounds, MCP Streamable HTTP security settings, and a dedicated Danger Zone card for **Reset Defaults**.

![Settings & Log Retention](docs/screenshots/16-settings.png)

![Settings — Backup & Reset](docs/screenshots/17-settings-backup.png)

---

## Bench Lab Soak Runner & Golden Baseline Diff

Multi-device soak stress runner with Min/Avg/Max signal range whisker & p95 latency visualization alongside real-time Golden Baseline regression diffing (`ALL MATCH` / drift detection).

![Bench Lab Soak Runner & Golden Baseline Diff](docs/screenshots/08-bench-lab-soak.png)

---

## Quick Command Palette (`Ctrl+K`)

Keyboard-first command palette to jump instantly between views, simulator fault profiles, active hardware probes, exports, and themes.

![Quick Command Palette](docs/screenshots/09-command-palette.png)
