# SigProbe

> **Status: Development in progress.** Core diagnostics, Linux `sysfs`/serial/OpenOCD backends, CLI, and GTK4/Libadwaita UI are implemented and verified with unit tests and built-in hardware simulation. End-to-end validation against physical JTAG, Total Phase Cheetah, and Renesas boards is pending bench hardware availability.

Native Linux diagnostic tool (**Rust + GTK4 + Libadwaita**) for checking link status, signal quality, pin states, and disconnects across:

- **JTAG / SWD probes** — USB enumeration (`sysfs`), permissions, `openocd` TAP scan chain & IEEE 1149.1 IDCODE decode, `VTref` readout, TCK speed configuration, and disconnect flap tracking.
- **Total Phase Cheetah SPI (`1679:2001`)** — USB 2.0 High-Speed (`480 Mbps`) verification, dynamic runtime loading of `cheetah.so` (optional), 1–40 MHz SPI bitrate sweep, MISO fault checks, and Flash JEDEC (`0x9F`) probe.
- **Renesas boards** — E1/E2/E2 Lite (`045b:*`) & SCIF USB-UART bridge detection, native Linux `termios` baud check, `TIOCMGET` modem lines, and `TIOCGICOUNT` framing/parity/overrun error counters.

## Structure

- `crates/sigprobe-core` — Hardware probing engine, Linux `sysfs`/ioctl/OpenOCD backends, simulator profiles, JSON/Markdown export.
- `crates/sigprobe-cli` — Headless CLI (`scan`, `check`, `watch`, `report`, `udev-rules`).
- `crates/sigprobe-gui` — GTK4 + Libadwaita desktop GUI (`sigprobe`).
- `assets/` — Desktop entry, SVG icon, and `99-sigprobe.rules`.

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

## Build & Run

```bash
# Test core engine
cargo test --workspace

# Run desktop GUI
cargo run --release -p sigprobe-gui

# Run CLI (live or simulated without hardware)
cargo run -p sigprobe-cli -- scan
cargo run -p sigprobe-cli -- --mode sim-nominal check
cargo run -p sigprobe-cli -- --mode sim-weak-jtag --jtag-khz 500 check
```

## Shortcuts (GUI)

- `Ctrl+R` — Run active probe
- `Ctrl+P` — Pause / resume polling
- `Ctrl+E` / `Ctrl+Shift+E` — Export Markdown / JSON report
- `Ctrl+1`..`Ctrl+5` — Switch views
- `Ctrl+Q` — Quit
