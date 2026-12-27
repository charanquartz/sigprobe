# SigProbe

[![CI & Release Artifacts](https://github.com/charanquartz/sigprobe/actions/workflows/ci-release.yml/badge.svg)](https://github.com/charanquartz/sigprobe/actions/workflows/ci-release.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-emerald.svg)](LICENSE)

Native Linux hardware diagnostics workbench (**Rust + GTK4 + Libadwaita**) and CLI for monitoring connection state, signal integrity, pin headers, and protocol health across unlimited simultaneous **JTAG/SWD probes**, **Total Phase Cheetah SPI adapters**, and **Renesas boards**.

> See **[SCREENSHOTS.md](SCREENSHOTS.md)** for a full visual tour of the `v0.0.2` desktop workbench (Fleet Overview, Logic Timing Analyzer, IDC-20 PCB Pinout, Renesas Flash Sector Map, Bench Lab Soak Charts, and Command Palette).

## Capabilities

- **Unlimited Multi-Board Fleet Monitoring** — Enumerate and inspect 2, 3, 6, or more simultaneously attached JTAG probes, Total Phase Cheetah SPI adapters, and Renesas boards with independent signal/voltage history, disconnect flap counters, persistent bay aliases (`~/.config/sigprobe/config.json`), and custom USB `VID:PID` device rules.
- **JTAG / SWD Diagnostics & OpenOCD Console** — `JTAG` and `SWD` transport switching, serial-pinned `openocd` execution, IEEE 1149.1 TAP scan chain & JEDEC IDCODE decoding, `VTref` voltage checks, 100 kHz–12 MHz TCK clock sweep, 10-Pin Cortex & 20-Pin ARM IDC pin-header layouts, and an interactive OpenOCD TCL command console.
- **Total Phase Cheetah SPI (`1679:2001`)** — USB 2.0 High-Speed (`480 Mbps`) verification, dynamic runtime loading of `cheetah.so`, SPI Mode 0–3, MSB/LSB bit order, `SS0#–SS2#`, +5V target power toggle, 1–40 MHz bitrate sweep, NOR Flash JEDEC (`0x9F`) + Status Register (`SR1`/`SR2`) decoding, 64-byte PRBS MOSI↔MISO loopback check, and raw SPI hex transceiver.
- **Renesas Boards & SCIF Console** — Family presets (`R-Car Gen3/4`, `RZ/G2 & V2`, `RA`, `RX`, `RH850`, `RL78`), E1/E2/E2 Lite/E20 & USB-UART bridge detection, Linux `termios` baud verification, `TIOCMGET` modem lines & RTS/DTR control, SCIF `BREAK` pulse, `TIOCGICOUNT` framing/parity/overrun counters, auto-baud scanner, TX↔RX loopback test, and interactive SCIF mini-console.
- **Renesas JTAG / SWD Image Flasher** — Parse & validate `.mot`/`.srec` (Motorola S-Record), `.hex` (Intel HEX), `.bin`, and `.elf` firmware images with CRC-32 (IEEE) & SHA-256 digests; execute sector/full-bank erase, blank check (`0xFF`), flash write, hardware CRC + byte-level verification, and flash readback/dump with hex preview on any connected JTAG probe slot.
- **Bench Lab (Soak Stress & Golden Baseline Diff)** — Multi-device soak/stress runner tracking pass/degraded/fail cycles, min/avg/max signal, and p95 latency; plus Golden Baseline snapshot capture and live regression diffing (with JSON save/load and CI exit code `2` on regression).
- **Exports & Built-in Fleet Simulator** — Export diagnostic telemetry to Markdown, JSON, and CSV; test full workflows without physical boards using the 6-Board Lab Fleet and fault injection profiles.

## Workspace Layout

- `crates/sigprobe-core` — Multi-device hardware probing engine, Linux `sysfs`/ioctl/OpenOCD/Cheetah backends, soak runner, golden baseline diff, persistent config, simulator, and exporters.
- `crates/sigprobe-cli` — Headless CLI (`scan`, `check`, `watch`, `soak`, `baseline`, `flash`, `openocd-cmd`, `spi-xfer`, `spi-loopback`, `uart-cmd`, `uart-autobaud`, `uart-loopback`, `report`, `udev-rules`).
- `crates/sigprobe-gui` — Native GTK4 + Libadwaita desktop workbench (`sigprobe`).
- `assets/` — Desktop entry, GNOME HIG SVG icon, and `99-sigprobe.rules`.
- `Jenkinsfile` & `.github/workflows/ci-release.yml` — CI checks, tests, and Linux `.tar.gz` / `.deb` / `SHA256SUMS.txt` artifact publishing.

## Dependencies (Ubuntu / Debian)

```bash
sudo apt update
sudo apt install -y libgtk-4-dev libadwaita-1-dev openocd
```

Optional non-root USB/serial access:

```bash
sudo cp assets/99-sigprobe.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
sudo usermod -aG plugdev,dialout "$USER"
```

Optional active Total Phase Cheetah SPI transactions: place Total Phase's Linux `cheetah.so` at `/usr/local/lib/cheetah.so` or set `CHEETAH_LIB_PATH`.

## Build, Test & Run

See [BUILD.md](BUILD.md) for full Linux build, installation, udev, `cheetah.so`, and `.deb`/`.tar.gz` packaging instructions.

```bash
# Run full unit & integration test suite
cargo test --workspace

# Launch native GTK4 + Libadwaita desktop app
cargo run --release -p sigprobe-gui

# Headless CLI examples
cargo run -p sigprobe-cli -- scan
cargo run -p sigprobe-cli -- --mode sim-fleet check
cargo run -p sigprobe-cli -- --mode sim-fleet soak --cycles 10
cargo run -p sigprobe-cli -- --mode sim-nominal spi-xfer "9F 00 00 00"
cargo run -p sigprobe-cli -- --mode sim-nominal uart-cmd "bdinfo"
cargo run -p sigprobe-cli -- --mode sim-fleet flash generate-sample /tmp/renesas.mot --len 4K
cargo run -p sigprobe-cli -- --mode sim-fleet flash write /tmp/renesas.mot --slot 0
cargo run -p sigprobe-cli -- --mode sim-fleet report --format csv -o fleet.csv
```

## GUI Shortcuts

- `Ctrl+K` — Open Quick Command Palette (views, simulator modes, probes, exports, theme)
- `Ctrl+R` — Run active probe across all connected devices
- `Ctrl+P` — Pause / resume live polling
- `Ctrl+E` / `Ctrl+Shift+E` / `Ctrl+Alt+E` — Export Markdown / JSON / CSV report
- `Ctrl+1`..`Ctrl+7` — Switch views (Fleet Overview, JTAG, Cheetah, Renesas, Renesas Flasher, Bench Lab, Logs & Setup)
- `Ctrl+Q` — Quit

## Contributing, Security & License

- **Contributing:** See [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- **Security:** Report vulnerabilities privately per [SECURITY.md](SECURITY.md).
- **Changelog:** See [CHANGELOG.md](CHANGELOG.md).
- **License:** [MIT](LICENSE) © 2026 Charan Velusamy.
