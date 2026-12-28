import { Fragment } from "react";
import CodeBlock from "@/components/ui/CodeBlock";
import {
  Callout,
  DocSection,
  InteractiveScreenshotGallery,
  SpecList,
  SpecTable,
} from "@/components/docs/DocPrimitives";
import McpToolsExplorer from "@/components/docs/McpToolsExplorer";
import { KEYBOARD_SHORTCUTS, SCREENSHOTS, SITE } from "@/lib/sigprobe-data";

export function InstallationDoc() {
  return (
    <>
      <DocSection id="prebuilt-packages" title="Prebuilt packages">
        <p>
          Prebuilt Linux x86_64 releases are published on GitHub with checksum verification. The
          Debian package installs both the desktop app and CLI, registers the desktop entry, copies
          udev rules, and reloads udevadm automatically.
        </p>
        <CodeBlock
          filename="Ubuntu / Debian (.deb)"
          code={`curl -LO ${SITE.debUrl}
curl -LO ${SITE.checksumsUrl}
sha256sum -c SHA256SUMS.txt --ignore-missing
sudo apt install ./sigprobe_${SITE.version}_amd64.deb`}
        />
        <CodeBlock
          filename="Portable tarball (.tar.gz)"
          code={`curl -LO ${SITE.tarUrl}
tar -xzf sigprobe-${SITE.version}-linux-x86_64.tar.gz
cd sigprobe-${SITE.version}-linux-x86_64
./sigprobe`}
        />
      </DocSection>

      <DocSection id="system-dependencies" title="System libraries">
        <p>
          Install GTK4, Libadwaita, and OpenOCD before building from source or running the portable
          bundle on a minimal distro:
        </p>
        <CodeBlock
          filename="Ubuntu / Debian"
          code={`sudo apt update
sudo apt install -y build-essential pkg-config libgtk-4-dev libadwaita-1-dev openocd`}
        />
        <CodeBlock
          filename="Fedora & Arch Linux"
          code={`# Fedora
sudo dnf install -y gcc pkgconf-pkg-config gtk4-devel libadwaita-devel openocd

# Arch Linux
sudo pacman -S --needed base-devel pkgconf gtk4 libadwaita openocd`}
        />
      </DocSection>

      <DocSection id="build-from-source" title="Build from source">
        <p>
          Building from source requires Rust 1.85+ (edition 2024). On 8 GB RAM laptops, limit
          parallel compiler jobs with <code>CARGO_BUILD_JOBS=2</code>.
        </p>
        <CodeBlock
          filename="Clone, test & build"
          code={`git clone ${SITE.repo}.git
cd sigprobe
CARGO_BUILD_JOBS=2 cargo test --workspace
CARGO_BUILD_JOBS=2 cargo build --release --workspace`}
        />
      </DocSection>

      <DocSection id="udev-permissions" title="Non-root udev rules">
        <p>
          Grant non-root read/write access to supported JTAG probes, Total Phase Cheetah adapters,
          Renesas emulators, and USB-UART serial bridges (<code>/dev/ttyUSB*</code>,{" "}
          <code>/dev/ttyACM*</code>):
        </p>
        <CodeBlock
          filename="Install udev rules & groups"
          code={`sudo cp assets/99-sigprobe.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
sudo usermod -aG plugdev,dialout "$USER"`}
        />
        <Callout tone="info" title="Apply group membership">
          Log out and back in—or run <code>newgrp dialout</code>—so Linux applies the updated{" "}
          <code>plugdev</code> and <code>dialout</code> memberships.
        </Callout>
      </DocSection>

      <DocSection id="cheetah-sdk" title="Total Phase cheetah.so">
        <p>
          USB link speed, bus current, permissions, and disconnect flaps are read directly from
          Linux sysfs. To enable active 1–40 MHz SPI sweeps, JEDEC queries, loopback tests, and raw
          transfers, install Total Phase&apos;s shared library:
        </p>
        <CodeBlock
          filename="Install cheetah.so (optional)"
          code={`sudo install -m 0644 /path/to/cheetah.so /usr/local/lib/cheetah.so
# Or point to a custom path:
export CHEETAH_LIB_PATH=/path/to/cheetah.so`}
        />
      </DocSection>
    </>
  );
}

export function ProbesDoc() {
  return (
    <>
      <DocSection id="jtag-swd" title="JTAG / SWD & OpenOCD">
        <p>
          SigProbe discovers every attached JTAG/SWD probe via Linux USB sysfs and pins each OpenOCD
          command to the probe&apos;s serial number so multiple probes on one bench never collide.
        </p>
        <CodeBlock
          filename="Quick OpenOCD scan check"
          code={`sigprobe-cli --mode sim-nominal openocd-cmd "scan_chain" --slot 0`}
        />
        <SpecList
          items={[
            {
              term: "Transport & clock",
              detail:
                "Switch between JTAG and SWD and sweep TCK from 100 kHz to 12 MHz with pass-rate and jitter bars.",
            },
            {
              term: "VTref rail meter",
              detail:
                "0–5.5 V tolerance bar highlighting the ±5% safe band (in spec, drift, brownout, or no rail).",
            },
            {
              term: "TAP scan chain",
              detail:
                "Displays IEEE 1149.1 devices in chain order with IR length and JEDEC IDCODE decoding.",
            },
            {
              term: "IDC PCB pinout",
              detail:
                "Physical 10-pin Cortex and 20-pin ARM header diagram with Pin-1 pad and live logic-state colors.",
            },
            {
              term: "TCL console",
              detail: (
                <>
                  Interactive prompt with presets for <code>scan_chain</code>, <code>targets</code>,{" "}
                  <code>reset halt</code>, and <code>mdw</code>.
                </>
              ),
            },
          ]}
        />
      </DocSection>

      <DocSection id="cheetah-spi" title="Cheetah SPI">
        <p>
          Verifies USB 2.0 High-Speed (480 Mbps) negotiation, power draw, and optional{" "}
          <code>cheetah.so</code> loading for Total Phase Cheetah SPI adapters.
        </p>
        <CodeBlock
          filename="Read JEDEC flash ID & run loopback"
          code={`sigprobe-cli --mode sim-nominal spi-xfer "9F 00 00 00" --slot 0
sigprobe-cli --mode sim-nominal spi-loopback --slot 0`}
        />
        <SpecList
          items={[
            {
              term: "Bitrate sweep",
              detail: "Validates clean clocking and jitter across 1, 5, 10, 20, and 40 MHz.",
            },
            {
              term: "SPI configuration",
              detail: "Modes 0–3, MSB/LSB bit order, chip select SS0#–SS2#, and +5V target power.",
            },
            {
              term: "NOR flash telemetry",
              detail: "Decodes JEDEC ID (0x9F) manufacturer/capacity plus status registers SR1 and SR2.",
            },
            {
              term: "Hex transceiver",
              detail: "Runs 64-byte PRBS MOSI↔MISO loopback tests and interactive raw byte transfers.",
            },
          ]}
        />
      </DocSection>

      <DocSection id="renesas-scif" title="Renesas SCIF UART">
        <p>
          Detects Renesas E1, E2, E2 Lite, E20, and EZ-CUBE emulators alongside paired USB-UART
          serial devices for SCIF console diagnostics.
        </p>
        <CodeBlock
          filename="Auto-baud & serial loopback"
          code={`sigprobe-cli --mode sim-nominal uart-autobaud --slot 0
sigprobe-cli --mode sim-nominal uart-loopback --slot 0`}
        />
        <SpecList
          items={[
            {
              term: "Family presets",
              detail: "R-Car Gen3/4, RZ/G2 and V2, RA, RX, RH850, and RL78.",
            },
            {
              term: "Baud & termios",
              detail: "9600 to 921600 bps with live termios validation and auto-baud scanning.",
            },
            {
              term: "Modem control",
              detail: "Six-LED status bank (CTS, DSR, DCD, RI, RTS, DTR), RTS/DTR toggle, and BREAK pulse.",
            },
            {
              term: "Error counters",
              detail: "Kernel framing, parity, overrun, and break fault counters next to TX↔RX loopback.",
            },
          ]}
        />
      </DocSection>

      <DocSection id="custom-usb-rules" title="Custom USB VID:PID rules">
        <p>
          Map in-house fixtures or custom FTDI product IDs under Fleet Overview → USB Bus Inspector
          or Logs &amp; Setup. Rules accept exact IDs or wildcards like <code>1209:*</code>, save to{" "}
          <code>~/.config/sigprobe/config.json</code>, and trigger immediate hotplug rescans.
        </p>
      </DocSection>
    </>
  );
}

export function FlasherDoc() {
  return (
    <>
      <DocSection id="flash-cli-examples" title="Quick example">
        <p>
          SigProbe parses and checksums firmware images locally before invoking OpenOCD on any
          attached JTAG/SWD slot. Try the full inspect, hash-gate, flash, readback, and diff flow
          using virtual flash:
        </p>
        <CodeBlock
          filename="Inspect, flash with hash gate, dump & diff"
          code={`sigprobe-cli --mode sim-fleet flash generate-sample /tmp/renesas.mot --len 4K
sigprobe-cli --mode sim-fleet flash inspect /tmp/renesas.mot

# Flash with golden CRC-32 gate (add --yes on --mode live)
sigprobe-cli --mode sim-fleet flash write /tmp/renesas.mot \\
  --slot 0 --addr 0x00000000 --expect-crc32 E0719F18

# Readback dump and compare against the source image
sigprobe-cli --mode sim-fleet flash read /tmp/readback.bin --addr 0x00000000 --len 4K
sigprobe-cli --mode sim-fleet flash diff /tmp/renesas.mot /tmp/readback.bin`}
        />
      </DocSection>

      <DocSection id="supported-formats" title="Supported formats">
        <SpecTable
          headers={["Format", "Extensions", "Notes"]}
          rows={[
            [
              "Motorola S-Record",
              <Fragment key="srec">
                <code>.mot</code>, <code>.srec</code>
              </Fragment>,
              "Full S1/S2/S3 record decoding with load-address range extraction.",
            ],
            [
              "Intel HEX",
              <code key="hex">.hex</code>,
              "Extended linear and segment addressing with contiguous span checks.",
            ],
            [
              "Raw Binary",
              <code key="bin">.bin</code>,
              <Fragment key="bin-note">
                Programmed at a user-supplied base address (default <code>0x00000000</code>).
              </Fragment>,
            ],
            [
              "ELF Executable",
              <code key="elf">.elf</code>,
              <Fragment key="elf-note">
                Extracts loadable <code>PT_LOAD</code> segments directly into flash space.
              </Fragment>,
            ],
            [
              "UF2 Container",
              <code key="uf2">.uf2</code>,
              "Parses 512-byte UF2 blocks and target flash offsets.",
            ],
          ]}
        />
      </DocSection>

      <DocSection id="pipeline-stages" title="Flash pipeline">
        <p>
          The desktop Flash Programmer renders a 32-sector memory map and steps through five stages:
        </p>
        <ol className="list-decimal space-y-2 pl-5">
          <li>
            <strong className="font-semibold text-[var(--strong)]">Parse</strong> — Validate format,
            address span, CRC-32, and SHA-256.
          </li>
          <li>
            <strong className="font-semibold text-[var(--strong)]">Erase</strong> — Sector-aligned
            or full-bank erase verified against OpenOCD output.
          </li>
          <li>
            <strong className="font-semibold text-[var(--strong)]">Program</strong> — Write bytes
            with size-scaled OpenOCD timeouts and concurrent pipe draining.
          </li>
          <li>
            <strong className="font-semibold text-[var(--strong)]">Verify</strong> — Readback CRC-32
            and byte comparison before reporting success.
          </li>
          <li>
            <strong className="font-semibold text-[var(--strong)]">Reset</strong> — Optional{" "}
            <code>reset run</code> to boot the flashed firmware immediately.
          </li>
        </ol>
      </DocSection>

      <DocSection id="hash-gates" title="Hash gates">
        <p>
          Pass <code>--expect-crc32</code> or <code>--expect-sha256</code> (or set them in the
          desktop Hash Gate popover) to block flashing if the file digest does not match your build
          artifact. Use <code>sigprobe-cli flash diff</code> to compare any two images across
          formats, such as a release <code>.mot</code> file against a <code>.bin</code> readback.
        </p>
      </DocSection>

      <DocSection id="live-safety" title="Live safety">
        <Callout tone="warning" title="Explicit confirmation required on live hardware">
          Under <code>--mode live</code>, destructive CLI commands (<code>flash write</code>,{" "}
          <code>flash erase</code>) require <code>--yes</code>. The desktop app displays a
          confirmation dialog before touching live flash (configurable under Settings → Flasher
          Safety).
        </Callout>
      </DocSection>
    </>
  );
}

export function McpDoc() {
  return (
    <>
      <DocSection id="client-setup" title="Client setup">
        <p>
          SigProbe includes a local MCP server (supporting the latest stateless protocol and legacy
          handshakes) so coding agents can scan probes, read logs, run diagnostics, and diff
          baselines. Print a ready-to-paste client snippet from the CLI or copy it from Agent Hub:
        </p>
        <CodeBlock
          filename="Generate client config snippets"
          code={`# Supported: antigravity | claude | codex | cursor | generic
sigprobe-cli --mode live agent-config --client antigravity
sigprobe-cli --mode live agent-config --client claude
sigprobe-cli --mode live agent-config --client codex \\
  --transport http --url http://127.0.0.1:8787/mcp`}
        />
      </DocSection>

      <DocSection id="streamable-http" title="HTTP security">
        <p>
          When running over HTTP, SigProbe binds to localhost by default, rejects untrusted browser
          origins to prevent DNS rebinding, and supports optional Bearer tokens:
        </p>
        <CodeBlock
          filename="Start local Streamable HTTP server"
          code={`sigprobe-cli --mode live mcp-http --bind 127.0.0.1:8787

# Optional Bearer token & extra allowed origin
sigprobe-cli --mode live mcp-http \\
  --bind 127.0.0.1:8787 \\
  --auth-token "your-local-secret" \\
  --allowed-origin "https://local-ide.example"`}
        />
        <Callout tone="warning" title="Read-only by default">
          Both <code>mcp</code> and <code>mcp-http</code> refuse flash writes and erases unless{" "}
          <code>--allow-writes</code> is set and the caller passes <code>confirm=true</code> or
          approves a task confirmation prompt.
        </Callout>
      </DocSection>

      <DocSection id="tool-catalog" title="Tool catalog">
        <McpToolsExplorer />
      </DocSection>

      <DocSection id="resources-and-prompts" title="Resources & prompts">
        <SpecTable
          headers={["URI / prompt", "Type", "Purpose"]}
          rows={[
            [
              <code key="r1">sigprobe://bench/snapshot</code>,
              "Resource",
              "Live JSON snapshot across attached probes and boards.",
            ],
            [
              <code key="r2">sigprobe://bench/report.md</code>,
              "Resource",
              "Formatted Markdown diagnostic report.",
            ],
            [
              <code key="r3">sigprobe://config/current</code>,
              "Resource",
              <Fragment key="r3-desc">
                Active <code>~/.config/sigprobe/config.json</code> settings.
              </Fragment>,
            ],
            [
              <code key="r4">sigprobe://system/udev-rules</code>,
              "Resource",
              <Fragment key="r4-desc">
                Complete <code>99-sigprobe.rules</code> template.
              </Fragment>,
            ],
            [
              <code key="r5">sigprobe://system/probes</code>,
              "Resource",
              "Supported probe VID:PID and Renesas flash catalog.",
            ],
            [
              <code key="t1">sigprobe://device/&#123;kind&#125;/&#123;slot&#125;</code>,
              "Template",
              "Per-channel telemetry and IDC pinout state.",
            ],
            [
              <code key="t2">sigprobe://flash/preset/&#123;family&#125;</code>,
              "Template",
              "Renesas target preset parameters and OpenOCD config.",
            ],
            [
              <code key="p1">diagnose_bench</code>,
              "Prompt",
              "Run scan, active checks, root-cause diagnosis, and propose minimal fixes.",
            ],
            [
              <code key="p2">verify_firmware_release</code>,
              "Prompt",
              "Inspect image, enforce golden hashes, and verify target flash.",
            ],
            [
              <code key="p3">regression_check</code>,
              "Prompt",
              "Run a soak test and compare against a saved Golden Baseline JSON.",
            ],
          ]}
        />
      </DocSection>

      <DocSection id="tasks-and-audit" title="Tasks & audit log">
        <p>
          Long-running calls like <code>sigprobe_soak</code> support <code>as_task=true</code> for
          background execution and cancellation. Every stdio, HTTP, and desktop sandbox invocation
          is appended to <code>~/.local/state/sigprobe/agent-events.jsonl</code> and visible live in
          Agent Hub → Activity.
        </p>
      </DocSection>
    </>
  );
}

export function CliDoc() {
  return (
    <>
      <DocSection id="diagnostic-commands" title="Common commands">
        <p>
          Use <code>sigprobe-cli</code> to scan probes, watch live health in a terminal, emit
          structured root-cause JSON, or run direct JTAG, SPI, and UART commands in CI scripts:
        </p>
        <CodeBlock
          filename="Diagnostics & transceivers"
          code={`# Passive USB scan / active check / live watch
sigprobe-cli scan
sigprobe-cli check --json
sigprobe-cli watch --interval-ms 1500

# Structured root-cause diagnosis with remediation commands
sigprobe-cli --mode sim-fleet diagnose --json

# Direct protocol transceivers
sigprobe-cli --mode sim-nominal openocd-cmd "scan_chain" --slot 0
sigprobe-cli --mode sim-nominal spi-xfer "9F 00 00 00" --slot 0
sigprobe-cli --mode sim-nominal uart-cmd "bdinfo" --slot 0`}
        />
      </DocSection>

      <DocSection id="global-flags" title="Global flags">
        <SpecTable
          headers={["Flag", "Default", "Values / description"]}
          rows={[
            [
              <code key="f-mode">--mode</code>,
              <code key="d-mode">live</code>,
              <span key="v-mode" className="flex flex-wrap gap-1.5">
                <code>live</code>
                <code>sim-fleet</code>
                <code>sim-nominal</code>
                <code>sim-weak-jtag</code>
                <code>sim-floating-vtref</code>
                <code>sim-intermittent-usb</code>
                <code>sim-cheetah-miso</code>
                <code>sim-renesas-uart</code>
              </span>,
            ],
            [
              <code key="f-jtag">--jtag-transport</code>,
              <code key="d-jtag">jtag</code>,
              <Fragment key="v-jtag">
                <code>jtag</code> or <code>swd</code>
              </Fragment>,
            ],
            [
              <code key="f-khz">--jtag-khz</code>,
              <code key="d-khz">1000</code>,
              "Target JTAG TCK frequency in kHz",
            ],
            [
              <code key="f-header">--jtag-header</code>,
              <code key="d-header">pin10</code>,
              <Fragment key="v-header">
                <code>pin10</code> (10-pin Cortex) or <code>pin20</code> (20-pin ARM)
              </Fragment>,
            ],
            [
              <code key="f-cheetah">--cheetah-max-khz</code>,
              <code key="d-cheetah">40000</code>,
              "Maximum Cheetah SPI sweep bitrate (1000..=40000 kHz)",
            ],
            [
              <code key="f-spi">--spi-mode</code>,
              <code key="d-spi">0</code>,
              <Fragment key="v-spi">
                SPI clock mode (<code>0</code>–<code>3</code>)
              </Fragment>,
            ],
            [
              <code key="f-fam">--renesas-family</code>,
              <code key="d-fam">rcar</code>,
              <span key="v-fam" className="flex flex-wrap gap-1.5">
                <code>rcar</code>
                <code>rz</code>
                <code>ra</code>
                <code>rx</code>
                <code>rh850</code>
                <code>rl78</code>
              </span>,
            ],
            [
              <code key="f-baud">--uart-baud</code>,
              <code key="d-baud">115200</code>,
              "Expected Renesas SCIF UART baud rate",
            ],
          ]}
        />
      </DocSection>

      <DocSection id="soak-and-baselines" title="Soak & baselines">
        <CodeBlock
          filename="Stability soak & CI regression gate"
          code={`sigprobe-cli --mode sim-fleet soak --cycles 25 --interval-ms 100 --json
sigprobe-cli --mode sim-fleet baseline capture -o golden.json --name "Lab-A Golden"
sigprobe-cli --mode sim-fleet baseline diff golden.json --markdown`}
        />
      </DocSection>

      <DocSection id="ci-exit-codes" title="Exit codes & exports">
        <SpecList
          items={[
            {
              term: "Exit 0",
              detail: "Checks passed, baseline matched, or flash and verify succeeded.",
            },
            {
              term: "Exit 1",
              detail: "Operational error, invalid flags, missing device, or check failure.",
            },
            {
              term: "Exit 2",
              detail: (
                <>
                  Golden Baseline regression detected by <code>baseline diff</code> (useful as a CI
                  gate).
                </>
              ),
            },
          ]}
        />
        <CodeBlock
          filename="Export telemetry reports"
          code={`sigprobe-cli --mode sim-fleet report --format markdown -o report.md
sigprobe-cli --mode sim-fleet report --format json -o report.json
sigprobe-cli --mode sim-fleet report --format csv -o fleet.csv`}
        />
      </DocSection>
    </>
  );
}

export function WorkbenchDoc() {
  return (
    <>
      <DocSection id="nine-views" title="Workbench views">
        <p>
          The desktop app organizes diagnostics into nine views accessible from the sidebar or with{" "}
          <code>Ctrl+1</code> through <code>Ctrl+9</code>:
        </p>
        <SpecTable
          headers={["Shortcut", "View", "Highlights"]}
          rows={[
            [
              "Ctrl+1",
              "Fleet Overview",
              "Fleet health gauge, check breakdown, channel comparison matrix, USB power draw, and USB Bus Inspector.",
            ],
            [
              "Ctrl+2",
              "JTAG / SWD",
              "Telemetry scope, VTref rail meter, logic timing analyzer, IDC-10/20 PCB pinout, TAP chain, and OpenOCD console.",
            ],
            [
              "Ctrl+3",
              "Cheetah SPI",
              "1–40 MHz bitrate sweep, SPI packet decoder, JEDEC and SR1/SR2 readouts, +5V rail toggle, and hex transceiver.",
            ],
            [
              "Ctrl+4",
              "Renesas Board",
              "Kernel framing/parity/overrun counters, modem LED bank, auto-baud scanner, loopback, and SCIF console.",
            ],
            [
              "Ctrl+5",
              "Flash Programmer",
              "32-sector memory map, five-stage pipeline, hash gates, cross-format diff, and readback hex preview.",
            ],
            [
              "Ctrl+6",
              "Agent Hub",
              "Setup snippets, interactive tool sandbox, resource browser, JSON-RPC task tester, and audit activity log.",
            ],
            [
              "Ctrl+7",
              "Bench Lab",
              "Multi-device soak runner with signal ranges and p95 latency alongside Golden Baseline diffing.",
            ],
            [
              "Ctrl+8",
              "Logs & Setup",
              "Custom USB VID:PID rules, searchable session log, report exporters, and udev rules viewer.",
            ],
            [
              "Ctrl+9",
              "Settings",
              "Six-category auto-saved preferences for appearance, retention, probe defaults, safety, MCP, and backups.",
            ],
          ]}
        />
      </DocSection>

      <DocSection id="keyboard-shortcuts" title="Keyboard shortcuts">
        <SpecList
          items={KEYBOARD_SHORTCUTS.map((s) => ({
            term: s.keys,
            detail: s.action,
          }))}
        />
      </DocSection>

      <DocSection id="settings-and-retention" title="Settings & retention">
        <p>
          Changes in Settings auto-save to <code>~/.config/sigprobe/config.json</code> (respecting{" "}
          <code>XDG_CONFIG_HOME</code>) and apply across every open view:
        </p>
        <SpecList
          items={[
            {
              term: "General",
              detail:
                "Theme, default startup mode, poll interval (250 ms–10 s), start paused, toast banners, and USB hotplug rescan.",
            },
            {
              term: "Logs & retention",
              detail:
                "Session log entry and age caps, audit JSONL toggle/path/limits, and on-demand pruning.",
            },
            {
              term: "Hardware probes",
              detail:
                "Default JTAG transport, clock, header, custom OpenOCD config, Cheetah bitrate/path, and Renesas family/baud.",
            },
            {
              term: "Flasher safety",
              detail:
                "Confirmation prompts on live flash/erase, default erase/verify/reset flags, and timeout bounds.",
            },
            {
              term: "MCP & agents",
              detail:
                "Default write arm state, HTTP bind address, allowed origins, Bearer token, and task TTL limits.",
            },
            {
              term: "Backup & reset",
              detail:
                "Export, import, or reload settings JSON, plus a guarded factory reset section.",
            },
          ]}
        />
      </DocSection>

      <DocSection id="simulator-profiles" title="Fault simulator">
        <p>
          Switch the headerbar dropdown or open <code>Ctrl+K</code> to rehearse fault triage across
          seven built-in profiles without connecting boards: 6-Board Lab Fleet, Nominal Bench, Weak
          JTAG Clock, Floating VTref, Intermittent USB, Cheetah MISO Stuck, and Renesas UART Errors.
        </p>
      </DocSection>
    </>
  );
}

export function ScreenshotsDoc() {
  return <InteractiveScreenshotGallery items={SCREENSHOTS} />;
}
