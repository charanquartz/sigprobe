import type { Metadata } from "next";
import Link from "next/link";
import { ArrowRight } from "lucide-react";
import DocsShell from "@/components/docs/DocsShell";
import { Callout, DocSection, SpecList, SpecTable } from "@/components/docs/DocPrimitives";
import CodeBlock from "@/components/ui/CodeBlock";
import { SITE } from "@/lib/sigprobe-data";

export const metadata: Metadata = {
  title: "Overview & Quickstart",
  description: "Architecture, supported hardware, and a quick simulator walkthrough for SigProbe.",
};

export default function DocsOverviewPage() {
  return (
    <DocsShell currentSlug="">
      <DocSection id="sixty-second-quickstart" title="Quickstart">
        <p>
          SigProbe is a local Linux desktop workbench (built with Rust, GTK4, and Libadwaita) and
          headless CLI for embedded bring-up benches. Install the package and inspect the built-in
          six-board simulator without connecting physical hardware:
        </p>
        <CodeBlock
          filename="Install and run simulator checks"
          code={`curl -LO ${SITE.debUrl}
sudo apt install ./sigprobe_${SITE.version}_amd64.deb

# Inspect the 6-board simulator in the CLI
sigprobe-cli --mode sim-fleet check

# Generate and flash a sample S-Record in virtual flash
sigprobe-cli --mode sim-fleet flash generate-sample /tmp/renesas.mot --len 4K
sigprobe-cli --mode sim-fleet flash write /tmp/renesas.mot --slot 0

# Launch the desktop workbench
sigprobe`}
        />
        <Callout tone="info" title="No hardware on your desk yet?">
          Every workflow—sweeps, logic traces, flash erase/write/verify cycles, baselines, and all
          34 MCP tools—works immediately with <code>--mode sim-fleet</code>.
        </Callout>
      </DocSection>

      <DocSection id="what-is-sigprobe" title="What SigProbe includes">
        <p>
          Everything runs locally on your Linux machine with direct access to USB sysfs entries,
          serial termios and ioctl calls, serial-pinned OpenOCD sessions, and optional Total Phase
          shared libraries. There are no cloud accounts or background telemetry.
        </p>
      </DocSection>

      <DocSection id="workspace-architecture" title="Workspace layout">
        <SpecList
          items={[
            {
              term: "sigprobe-core",
              detail:
                "Hardware probing engine, Linux sysfs/ioctl/OpenOCD/Cheetah backends, Renesas flasher, soak runner, Golden Baseline diffing, simulator, and MCP server.",
            },
            {
              term: "sigprobe-cli",
              detail:
                "Headless CLI for CI pipelines, flashing, raw JTAG/SPI/UART consoles, report exports, root-cause JSON diagnosis, and MCP hosting.",
            },
            {
              term: "sigprobe-gui",
              detail:
                "Native GTK4 and Libadwaita desktop app with nine views, live oscilloscopes, logic timing analyzer, IDC pinouts, Agent Hub, and Settings.",
            },
            {
              term: "assets/",
              detail: (
                <>
                  Application SVG icon, desktop launcher entry, and non-root{" "}
                  <code>99-sigprobe.rules</code> udev template.
                </>
              ),
            },
          ]}
        />
      </DocSection>

      <DocSection id="supported-hardware" title="Supported hardware">
        <SpecTable
          headers={["Channel", "Adapters & targets", "Capabilities"]}
          rows={[
            [
              "JTAG / SWD",
              "J-Link, ST-LINK, CMSIS-DAP, FTDI MPSSE, custom VID:PID",
              "Serial-pinned OpenOCD, TAP IDCODEs, VTref rail checks, TCK sweeps, IDC-10/20 pinouts, TCL console",
            ],
            [
              "Cheetah SPI",
              "Total Phase Cheetah SPI (1679:2002)",
              "USB 480 Mbps check, 1–40 MHz bitrate sweeps, Modes 0–3, +5V rail, JEDEC ID and SR1/SR2, loopback",
            ],
            [
              "Renesas SCIF",
              "R-Car, RZ, RA, RX, RH850, RL78 + E1/E2/E2 Lite/E20",
              "Termios baud check, modem LEDs, RTS/DTR and BREAK pulse, kernel error counters, auto-baud, loopback",
            ],
            [
              "Image Flasher",
              "Any connected JTAG / SWD probe slot",
              "S-Record, Intel HEX, binary, ELF, and UF2 parsing, hash gates, erase, blank check, write+verify, diff",
            ],
          ]}
        />

        <div className="grid grid-cols-1 gap-4 pt-2 sm:grid-cols-2">
          {[
            {
              title: "Installation & udev rules",
              href: "/docs/installation",
              desc: "Prebuilt packages, distro dependencies, source builds, and permissions.",
            },
            {
              title: "AI Agent Hub (MCP)",
              href: "/docs/mcp",
              desc: "Connect Antigravity, Claude, Codex, or Cursor over stdio or HTTP.",
            },
          ].map((card) => (
            <Link
              key={card.href}
              href={card.href}
              className="group rounded-xl border border-[var(--hairline)] bg-[var(--surface)] p-4 transition-colors hover:border-[var(--hairline-strong)]"
            >
              <div className="flex items-center justify-between text-[15px] font-medium text-[var(--strong)]">
                <span>{card.title}</span>
                <ArrowRight
                  size={15}
                  className="text-[var(--muted)] transition-transform group-hover:translate-x-0.5 group-hover:text-[var(--strong)]"
                />
              </div>
              <p className="mt-1.5 text-[14px] leading-[1.5] text-[var(--muted)]">{card.desc}</p>
            </Link>
          ))}
        </div>
      </DocSection>
    </DocsShell>
  );
}
