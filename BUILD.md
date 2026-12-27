# Building SigProbe

Complete instructions for building, testing, installing, and packaging **SigProbe** (`sigprobe` GTK4/Libadwaita desktop app + `sigprobe-cli` headless CLI) on Linux.

## 1. Prerequisites

### Rust Toolchain
Install Rust (`1.85+`, edition `2024`) via [rustup](https://rustup.rs):

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup component add rustfmt clippy
```

### System Libraries & Tools

#### Ubuntu / Debian (24.04 / 26.04+)
```bash
sudo apt update
sudo apt install -y \
  build-essential \
  pkg-config \
  libgtk-4-dev \
  libadwaita-1-dev \
  openocd
```

#### Fedora
```bash
sudo dnf install -y \
  gcc \
  pkgconf-pkg-config \
  gtk4-devel \
  libadwaita-devel \
  openocd
```

#### Arch Linux
```bash
sudo pacman -S --needed base-devel pkgconf gtk4 libadwaita openocd
```

Verify `pkg-config` can resolve GTK4 and Libadwaita:
```bash
pkg-config --modversion gtk4 libadwaita-1
openocd --version
```

---

## 2. Build From Source

Clone the repository and build the entire workspace (`sigprobe-core`, `sigprobe-cli`, `sigprobe-gui`):

```bash
cd /opt/workspace/github/charanquartz/tools/sigprobe

# Fast debug build (for development)
cargo build --workspace

# Optimized release build (LTO thin, stripped symbols)
cargo build --release --workspace
```

> **Low-RAM Tip (8 GB machines):** Limit parallel rustc jobs to keep memory usage comfortable during release LTO builds:
> ```bash
> CARGO_BUILD_JOBS=2 cargo build --release --workspace
> ```

Generated binaries:
- `target/release/sigprobe` — Native GTK4 + Libadwaita desktop workbench
- `target/release/sigprobe-cli` — Headless CLI for scripting & CI gates

---

## 3. Run Locally

```bash
# Launch desktop GUI
./target/release/sigprobe

# Run CLI against live hardware
./target/release/sigprobe-cli scan
./target/release/sigprobe-cli check

# Run CLI in 6-Board Simulator mode (no hardware required)
./target/release/sigprobe-cli --mode sim-fleet check
./target/release/sigprobe-cli --mode sim-fleet soak --cycles 5 --interval-ms 50

# Test Renesas JTAG Flasher workflow in Simulator mode
./target/release/sigprobe-cli --mode sim-fleet flash generate-sample /tmp/renesas.mot --len 4K
./target/release/sigprobe-cli --mode sim-fleet flash inspect /tmp/renesas.mot
./target/release/sigprobe-cli --mode sim-fleet flash write /tmp/renesas.mot --slot 0
./target/release/sigprobe-cli --mode sim-fleet flash erase --addr 0x00000000 --len 4K --slot 0
```

---

## 4. Verification, Formatting & Tests

Run the exact same validation checks enforced by `Jenkinsfile` and `.github/workflows/ci-release.yml`:

```bash
# 1. Code formatting
cargo fmt --all -- --check

# 2. Strict Clippy lints (zero warnings allowed)
CARGO_BUILD_JOBS=2 cargo clippy --workspace --all-targets -- -D warnings

# 3. Full unit & integration test suite
CARGO_BUILD_JOBS=2 cargo test --workspace

# 4. Strict GTK4 / Pango / Libadwaita runtime warning check
dbus-run-session -- env G_DEBUG=fatal-warnings timeout 3s ./target/debug/sigprobe
# Exit code 124 (timeout reached cleanly) confirms zero GTK/Pango warnings.
```

---

## 5. Desktop Integration & Non-Root Hardware Access

### Install Binaries, Desktop Entry & Icon (User-Local)
```bash
mkdir -p ~/.local/bin \
         ~/.local/share/applications \
         ~/.local/share/icons/hicolor/scalable/apps

install -m 0755 target/release/sigprobe ~/.local/bin/sigprobe
install -m 0755 target/release/sigprobe-cli ~/.local/bin/sigprobe-cli
install -m 0644 assets/in.cqrtz.SigProbe.svg ~/.local/share/icons/hicolor/scalable/apps/
install -m 0644 assets/in.cqrtz.SigProbe.desktop ~/.local/share/applications/
update-desktop-database ~/.local/share/applications 2>/dev/null || true
gtk4-update-icon-cache -f -t ~/.local/share/icons/hicolor 2>/dev/null || true
```

### Install Linux `udev` Rules & Group Permissions
Grants non-root access to SEGGER J-Link, ST-LINK, CMSIS-DAP, FTDI MPSSE, Total Phase Cheetah (`1679:2001`), Renesas E1/E2/E2 Lite/E20 (`045b:*`), and SCIF USB-UART bridges (`/dev/ttyUSB*`, `/dev/ttyACM*`):

```bash
sudo cp assets/99-sigprobe.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules
sudo udevadm trigger
sudo usermod -aG plugdev,dialout "$USER"
```

Log out and log back in (or run `newgrp dialout`) for group changes to take effect.

### Optional Total Phase Cheetah SDK (`cheetah.so`)
USB bus monitoring (`480 Mbps` High-Speed, power, permissions, flaps) works out of the box via Linux `sysfs`. For active 1–40 MHz SPI bitrate sweeps, Flash JEDEC/SR1/SR2 reads, loopback tests, and raw SPI hex transfers, install Total Phase's Linux shared library:

```bash
sudo install -m 0644 /path/to/cheetah.so /usr/local/lib/cheetah.so
# Or point to a custom location:
export CHEETAH_LIB_PATH=/path/to/cheetah.so
```

---

## 6. Packaging Release Artifacts (`.tar.gz` & `.deb`)

Build reproducible Linux release artifacts matching CI:

```bash
VERSION="$(awk -F'"' '/^version *=/{print $2; exit}' Cargo.toml)"
ARCH="$(dpkg --print-architecture)"
BUNDLE="sigprobe-${VERSION}-linux-x86_64"

CARGO_BUILD_JOBS=2 cargo build --release --workspace
rm -rf dist && mkdir -p "dist/${BUNDLE}/assets"

# 1. Portable tarball
install -m 0755 target/release/sigprobe "dist/${BUNDLE}/sigprobe"
install -m 0755 target/release/sigprobe-cli "dist/${BUNDLE}/sigprobe-cli"
install -m 0644 README.md BUILD.md "dist/${BUNDLE}/"
install -m 0644 assets/99-sigprobe.rules assets/in.cqrtz.SigProbe.desktop assets/in.cqrtz.SigProbe.svg "dist/${BUNDLE}/assets/"
tar -C dist -czf "dist/${BUNDLE}.tar.gz" "${BUNDLE}"
rm -rf "dist/${BUNDLE}"

# 2. Debian / Ubuntu .deb package
DEB_ROOT="dist/deb-pkg"
mkdir -p "${DEB_ROOT}/DEBIAN" "${DEB_ROOT}/usr/bin" \
         "${DEB_ROOT}/usr/share/applications" \
         "${DEB_ROOT}/usr/share/icons/hicolor/scalable/apps" \
         "${DEB_ROOT}/usr/lib/udev/rules.d"

install -m 0755 target/release/sigprobe "${DEB_ROOT}/usr/bin/sigprobe"
install -m 0755 target/release/sigprobe-cli "${DEB_ROOT}/usr/bin/sigprobe-cli"
install -m 0644 assets/in.cqrtz.SigProbe.desktop "${DEB_ROOT}/usr/share/applications/"
install -m 0644 assets/in.cqrtz.SigProbe.svg "${DEB_ROOT}/usr/share/icons/hicolor/scalable/apps/"
install -m 0644 assets/99-sigprobe.rules "${DEB_ROOT}/usr/lib/udev/rules.d/"

cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: sigprobe
Version: ${VERSION}
Section: devel
Priority: optional
Architecture: ${ARCH}
Depends: libgtk-4-1, libadwaita-1-0
Recommends: openocd
Maintainer: Charan Velusamy <charan.velusamy@cqrtz.in>
Description: Multi-board Linux hardware debugger for JTAG, Cheetah SPI, and Renesas boards
 Native Rust + GTK4 + Libadwaita desktop workbench and CLI for signal quality,
 TAP chain scanning, SPI bitrate sweeps, UART diagnostics, soak testing, and Renesas JTAG flashing.
EOF

printf '%s\n' \
  '#!/bin/sh' \
  'udevadm control --reload-rules 2>/dev/null || true' \
  'udevadm trigger 2>/dev/null || true' \
  'exit 0' > "${DEB_ROOT}/DEBIAN/postinst"
chmod 0755 "${DEB_ROOT}/DEBIAN/postinst"

dpkg-deb --build --root-owner-group "${DEB_ROOT}" "dist/sigprobe_${VERSION}_${ARCH}.deb"
rm -rf "${DEB_ROOT}"

# 3. Checksums
(cd dist && sha256sum sigprobe-* sigprobe_* > SHA256SUMS.txt)
ls -lh dist
```

---

## 7. Troubleshooting

| Issue | Resolution |
| :--- | :--- |
| `Package libadwaita-1 was not found` | Install `libadwaita-1-dev` and `libgtk-4-dev` via `apt` / `dnf`. |
| `Permission Denied` on USB probe or `/dev/ttyUSB*` | Install `assets/99-sigprobe.rules`, reload `udevadm`, and add user to `plugdev` & `dialout`. |
| Generic icon in Ubuntu Dock | Ensure `~/.local/share/applications/in.cqrtz.SigProbe.desktop` and `~/.local/share/icons/hicolor/scalable/apps/in.cqrtz.SigProbe.svg` exist (SigProbe auto-registers both on startup) and restart the app. |
| `openocd: command not found` | Install `openocd` (`sudo apt install openocd`) for live JTAG scan chains and Renesas flash operations. |
| Config file location | Saved automatically to `~/.config/sigprobe/config.json` (respects `XDG_CONFIG_HOME`). |
