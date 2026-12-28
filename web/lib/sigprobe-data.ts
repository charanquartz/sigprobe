export const SITE = {
  name: "SigProbe",
  version: "0.3.0",
  tag: "v0.3.0",
  url: process.env.NEXT_PUBLIC_SITE_URL || "https://sigprobe.cqrtz.in",
  repo: "https://github.com/charanquartz/sigprobe",
  repoEditBase: "https://github.com/charanquartz/sigprobe/edit/main/web",
  releases: "https://github.com/charanquartz/sigprobe/releases/tag/v0.3.0",
  debUrl:
    "https://github.com/charanquartz/sigprobe/releases/download/v0.3.0/sigprobe_0.3.0_amd64.deb",
  tarUrl:
    "https://github.com/charanquartz/sigprobe/releases/download/v0.3.0/sigprobe-0.3.0-linux-x86_64.tar.gz",
  checksumsUrl:
    "https://github.com/charanquartz/sigprobe/releases/download/v0.3.0/SHA256SUMS.txt",
  portfolio: "https://cqrtz.in",
  author: "Charan Velusamy",
  license: "MIT",
  lastUpdated: "2026-12-27",
} as const;

export interface ScreenshotItem {
  id: string;
  file: string;
  width: number;
  height: number;
  title: string;
  shortTitle: string;
  category: "Overview" | "Probes" | "Flasher" | "Agent Hub" | "Workbench";
  caption: string;
  featured?: boolean;
}

export const SCREENSHOTS: ScreenshotItem[] = [
  {
    id: "fleet-overview",
    file: "/screenshots/01-fleet-overview.webp",
    width: 1440,
    height: 900,
    title: "Fleet Overview",
    shortTitle: "Overview",
    category: "Overview",
    caption:
      "Fleet health gauge, check distribution, poll latency, and live telemetry across six attached probes.",
    featured: true,
  },
  {
    id: "jtag-logic",
    file: "/screenshots/03-jtag-logic-analyzer.webp",
    width: 1440,
    height: 900,
    title: "Protocol Logic Timing Analyzer",
    shortTitle: "Probes",
    category: "Probes",
    caption:
      "Four-channel digital timing diagram for TCK, TMS, TDI, and TDO with zoom, trigger edge, and packet decoding.",
    featured: true,
  },
  {
    id: "flash-programmer",
    file: "/screenshots/07-flash-programmer.webp",
    width: 1440,
    height: 900,
    title: "Renesas JTAG / SWD Image Flasher",
    shortTitle: "Flasher",
    category: "Flasher",
    caption:
      "32-sector flash memory map, five-stage erase/write/verify pipeline, CRC-32/SHA-256 hash gates, and hex preview.",
    featured: true,
  },
  {
    id: "agent-setup",
    file: "/screenshots/11-agent-hub-setup.webp",
    width: 1440,
    height: 900,
    title: "AI Agent Hub (MCP)",
    shortTitle: "Agent Hub",
    category: "Agent Hub",
    caption:
      "Client config snippets for Antigravity, Claude, Codex, and Cursor with a localhost HTTP server toggle.",
    featured: true,
  },
  {
    id: "settings",
    file: "/screenshots/16-settings.webp",
    width: 1440,
    height: 900,
    title: "Settings & Log Retention",
    shortTitle: "Settings",
    category: "Workbench",
    caption:
      "Auto-saved preferences for appearance, polling interval, log retention limits, probe defaults, and flasher safety.",
    featured: true,
  },
  {
    id: "live-overview",
    file: "/screenshots/10-live-hardware-overview.webp",
    width: 1440,
    height: 900,
    title: "Live Hardware & USB Bus Inspector",
    shortTitle: "USB Bus Inspector",
    category: "Overview",
    caption:
      "Live Linux /sys/bus/usb enumeration with OpenOCD and group permission checks, power draw, and custom VID:PID rules.",
  },
  {
    id: "jtag-telemetry",
    file: "/screenshots/02-jtag-telemetry.webp",
    width: 1440,
    height: 900,
    title: "JTAG / SWD Telemetry & TAP Chain",
    shortTitle: "JTAG Telemetry",
    category: "Probes",
    caption:
      "VTref rail meter with ±5% tolerance band, dual-trace scope, TCK frequency sweep, and IEEE 1149.1 TAP decoder.",
  },
  {
    id: "jtag-pinout",
    file: "/screenshots/04-jtag-pinout-pcb.webp",
    width: 1440,
    height: 900,
    title: "IDC-10 / IDC-20 PCB Pinout",
    shortTitle: "IDC PCB Pinout",
    category: "Probes",
    caption:
      "Physical IDC connector shroud showing keyway notch, Pin-1 pad, live logic-state colors, and rail voltages.",
  },
  {
    id: "cheetah-spi",
    file: "/screenshots/05-cheetah-spi-logic.webp",
    width: 1440,
    height: 900,
    title: "Total Phase Cheetah SPI",
    shortTitle: "Cheetah SPI",
    category: "Probes",
    caption:
      "1–40 MHz bitrate sweep, NOR flash JEDEC (0x9F) and status register decoding, loopback, and raw SPI transfers.",
  },
  {
    id: "renesas-uart",
    file: "/screenshots/06-renesas-uart-health.webp",
    width: 1440,
    height: 900,
    title: "Renesas SCIF UART Health",
    shortTitle: "Renesas SCIF",
    category: "Probes",
    caption:
      "Kernel framing, parity, and overrun counters alongside modem control LEDs, auto-baud scan, and serial console.",
  },
  {
    id: "bench-lab",
    file: "/screenshots/08-bench-lab-soak.webp",
    width: 1440,
    height: 900,
    title: "Bench Lab Soak & Baselines",
    shortTitle: "Bench Lab",
    category: "Workbench",
    caption:
      "Multi-device soak stress runner with min/avg/max signal ranges, p95 latency, and Golden Baseline diffing.",
  },
  {
    id: "agent-sandbox",
    file: "/screenshots/12-agent-hub-sandbox.webp",
    width: 1440,
    height: 900,
    title: "Agent Hub — Tools Sandbox",
    shortTitle: "MCP Tools Sandbox",
    category: "Agent Hub",
    caption:
      "Interactive browser for all 34 MCP tools with JSON Schema inspection, example inputs, and live outputs.",
  },
  {
    id: "agent-resources",
    file: "/screenshots/13-agent-hub-resources.webp",
    width: 1440,
    height: 900,
    title: "Agent Hub — Resources & Prompts",
    shortTitle: "MCP Resources",
    category: "Agent Hub",
    caption:
      "Inspect static resources, dynamic URI templates, guided troubleshooting prompts, and argument completions.",
  },
  {
    id: "agent-protocol",
    file: "/screenshots/14-agent-hub-protocol.webp",
    width: 1440,
    height: 900,
    title: "Agent Hub — Tasks & JSON-RPC",
    shortTitle: "Tasks & RPC",
    category: "Agent Hub",
    caption:
      "Direct JSON-RPC tester for server discovery, version negotiation, and long-running task approvals.",
  },
  {
    id: "agent-activity",
    file: "/screenshots/15-agent-hub-activity.webp",
    width: 1440,
    height: 900,
    title: "Agent Hub — Audit Activity",
    shortTitle: "Audit Activity",
    category: "Agent Hub",
    caption:
      "Searchable live stream of every stdio, HTTP, and sandbox MCP call logged to disk.",
  },
  {
    id: "settings-backup",
    file: "/screenshots/17-settings-backup.webp",
    width: 1440,
    height: 900,
    title: "Settings — Backup & Reset",
    shortTitle: "Backup & Reset",
    category: "Workbench",
    caption:
      "Export, import, or reload configuration JSON, manage custom USB rules, or reset to defaults.",
  },
  {
    id: "command-palette",
    file: "/screenshots/09-command-palette.webp",
    width: 1440,
    height: 900,
    title: "Command Palette (Ctrl+K)",
    shortTitle: "Command Palette",
    category: "Workbench",
    caption:
      "Keyboard launcher for switching views, simulator profiles, active probes, report exports, and theme.",
  },
];

export interface McpToolItem {
  name: string;
  category: string;
  access: "RO" | "CFG" | "WRITE";
  summary: string;
}

export const MCP_TOOLS: McpToolItem[] = [
  { name: "sigprobe_scan", category: "Diagnostics", access: "RO", summary: "Passive sysfs USB & serial bus scan without active transactions." },
  { name: "sigprobe_check", category: "Diagnostics", access: "RO", summary: "Run full active signal, voltage, clock, and protocol checks across all boards." },
  { name: "sigprobe_diagnose", category: "Diagnostics", access: "RO", summary: "Prioritized root-cause fault diagnosis with shell remediations and follow-up tool hints." },
  { name: "sigprobe_device_detail", category: "Diagnostics", access: "RO", summary: "Full telemetry, pinout states, voltage rails, and check matrix for a single slot." },
  { name: "sigprobe_list_usb", category: "Diagnostics", access: "RO", summary: "Enumerate raw Linux /sys/bus/usb devices, drivers, speed, power draw, and permissions." },
  { name: "sigprobe_usb_permission_check", category: "Diagnostics", access: "RO", summary: "Inspect plugdev/dialout group membership, udev rule coverage, and device node RW access." },
  { name: "sigprobe_capabilities", category: "Diagnostics", access: "RO", summary: "Return supported probes, Renesas flash presets, firmware formats, and MCP extensions." },
  { name: "sigprobe_udev_rules", category: "Diagnostics", access: "RO", summary: "Return the complete 99-sigprobe.rules template and Linux install command." },
  { name: "sigprobe_report_export", category: "Diagnostics", access: "RO", summary: "Export current fleet snapshot to Markdown, JSON, or CSV." },
  { name: "sigprobe_audit_query", category: "Diagnostics", access: "RO", summary: "Query recent agent tool calls from the shared JSONL audit stream." },
  { name: "sigprobe_tck_sweep", category: "JTAG / SWD", access: "RO", summary: "Measure JTAG/SWD pass rate and jitter from 100 kHz up to 12 MHz." },
  { name: "sigprobe_openocd_cmd", category: "JTAG / SWD", access: "RO", summary: "Execute a serial-pinned OpenOCD TCL command against a JTAG slot." },
  { name: "sigprobe_mem_dump", category: "JTAG / SWD", access: "RO", summary: "Read target memory words/bytes over JTAG/SWD via OpenOCD." },
  { name: "sigprobe_target_reset", category: "JTAG / SWD", access: "CFG", summary: "Reset, halt, or run the connected target CPU over JTAG/SWD." },
  { name: "sigprobe_spi_sweep", category: "Cheetah SPI", access: "RO", summary: "Sweep Total Phase Cheetah SPI bitrates from 1 MHz to 40 MHz." },
  { name: "sigprobe_spi_xfer", category: "Cheetah SPI", access: "RO", summary: "Transceive raw hex bytes (e.g. 9F 00 00 00 JEDEC) over Cheetah SPI." },
  { name: "sigprobe_spi_loopback", category: "Cheetah SPI", access: "RO", summary: "Execute a 64-byte PRBS MOSI↔MISO SPI integrity loopback check." },
  { name: "sigprobe_uart_cmd", category: "Renesas SCIF", access: "RO", summary: "Send a command to a Renesas SCIF UART console and capture RX output." },
  { name: "sigprobe_uart_autobaud", category: "Renesas SCIF", access: "RO", summary: "Auto-detect active SCIF UART baud rate across standard rates." },
  { name: "sigprobe_uart_loopback", category: "Renesas SCIF", access: "RO", summary: "Run a 64-byte TX↔RX SCIF UART framing and loopback integrity test." },
  { name: "sigprobe_flash_presets", category: "Flasher", access: "RO", summary: "List built-in Renesas flash family presets, base addresses, and OpenOCD target configs." },
  { name: "sigprobe_flash_inspect", category: "Flasher", access: "RO", summary: "Parse .mot/.srec/.hex/.bin/.elf/.uf2 and return load range, IEEE CRC-32, and SHA-256." },
  { name: "sigprobe_flash_diff", category: "Flasher", access: "RO", summary: "Cross-format byte-level comparison between two firmware images or readback dumps." },
  { name: "sigprobe_flash_blank_check", category: "Flasher", access: "RO", summary: "Check whether target flash range is erased (0xFF)." },
  { name: "sigprobe_flash_verify", category: "Flasher", access: "RO", summary: "Verify target flash contents against a local firmware image and optional golden hashes." },
  { name: "sigprobe_flash_read", category: "Flasher", access: "RO", summary: "Read back / dump target flash range to a local binary file." },
  { name: "sigprobe_flash_write", category: "Flasher", access: "WRITE", summary: "Program & verify firmware over JTAG/SWD. Requires --allow-writes plus confirm=true or approval." },
  { name: "sigprobe_flash_erase", category: "Flasher", access: "WRITE", summary: "Erase target flash range or full bank. Requires --allow-writes plus confirm=true or approval." },
  { name: "sigprobe_soak", category: "Bench Lab", access: "RO", summary: "Run a multi-cycle stability soak test (synchronous or async task)." },
  { name: "sigprobe_baseline_capture", category: "Bench Lab", access: "RO", summary: "Capture a Golden Baseline snapshot JSON for regression comparison." },
  { name: "sigprobe_baseline_diff", category: "Bench Lab", access: "RO", summary: "Diff current bench telemetry against a saved Golden Baseline JSON." },
  { name: "sigprobe_config_get", category: "Configuration", access: "RO", summary: "Return the active ~/.config/sigprobe/config.json settings." },
  { name: "sigprobe_config_set_alias", category: "Configuration", access: "CFG", summary: "Assign or clear a persistent bay alias for a physical probe or board." },
  { name: "sigprobe_config_set_rule", category: "Configuration", access: "CFG", summary: "Add or update a custom USB VID:PID classification rule." },
];

export interface DocNavItem {
  slug: string;
  href: string;
  title: string;
  shortTitle: string;
  section: "Getting Started" | "Hardware & Flashing" | "Automation & Reference";
  summary: string;
  editPath: string;
  headings: { id: string; label: string }[];
}

export const DOC_PAGES: DocNavItem[] = [
  {
    slug: "",
    href: "/docs",
    title: "Overview & Quickstart",
    shortTitle: "Overview",
    section: "Getting Started",
    summary: "Architecture, supported hardware, and a quick simulator walkthrough on Linux.",
    editPath: "app/docs/page.tsx",
    headings: [
      { id: "sixty-second-quickstart", label: "Quickstart" },
      { id: "what-is-sigprobe", label: "What SigProbe includes" },
      { id: "workspace-architecture", label: "Workspace layout" },
      { id: "supported-hardware", label: "Supported hardware" },
    ],
  },
  {
    slug: "installation",
    href: "/docs/installation",
    title: "Installation & Linux Setup",
    shortTitle: "Installation",
    section: "Getting Started",
    summary: "Install via .deb, portable tarball, or source build, plus udev rules and optional cheetah.so.",
    editPath: "components/docs/DocPages.tsx",
    headings: [
      { id: "prebuilt-packages", label: "Prebuilt packages" },
      { id: "system-dependencies", label: "System libraries" },
      { id: "build-from-source", label: "Build from source" },
      { id: "udev-permissions", label: "Non-root udev rules" },
      { id: "cheetah-sdk", label: "Total Phase cheetah.so" },
    ],
  },
  {
    slug: "probes",
    href: "/docs/probes",
    title: "Hardware Probes & Protocols",
    shortTitle: "Hardware Probes",
    section: "Hardware & Flashing",
    summary: "JTAG/SWD with OpenOCD, Total Phase Cheetah SPI up to 40 MHz, and Renesas SCIF UART diagnostics.",
    editPath: "components/docs/DocPages.tsx",
    headings: [
      { id: "jtag-swd", label: "JTAG / SWD & OpenOCD" },
      { id: "cheetah-spi", label: "Cheetah SPI" },
      { id: "renesas-scif", label: "Renesas SCIF UART" },
      { id: "custom-usb-rules", label: "Custom USB VID:PID rules" },
    ],
  },
  {
    slug: "flasher",
    href: "/docs/flasher",
    title: "Renesas Image Flasher",
    shortTitle: "Image Flasher",
    section: "Hardware & Flashing",
    summary: "Parse firmware formats, enforce CRC-32/SHA-256 hash gates, and run erase/program/verify cycles safely.",
    editPath: "components/docs/DocPages.tsx",
    headings: [
      { id: "flash-cli-examples", label: "Quick example" },
      { id: "supported-formats", label: "Supported formats" },
      { id: "pipeline-stages", label: "Flash pipeline" },
      { id: "hash-gates", label: "Hash gates" },
      { id: "live-safety", label: "Live safety" },
    ],
  },
  {
    slug: "mcp",
    href: "/docs/mcp",
    title: "AI Agent Hub (MCP)",
    shortTitle: "AI Agent Hub",
    section: "Automation & Reference",
    summary: "Connect Antigravity, Claude, Codex, or Cursor to local hardware diagnostics over stdio or HTTP.",
    editPath: "components/docs/DocPages.tsx",
    headings: [
      { id: "client-setup", label: "Client setup" },
      { id: "streamable-http", label: "HTTP security" },
      { id: "tool-catalog", label: "Tool catalog" },
      { id: "resources-and-prompts", label: "Resources & prompts" },
      { id: "tasks-and-audit", label: "Tasks & audit log" },
    ],
  },
  {
    slug: "cli",
    href: "/docs/cli",
    title: "CLI Reference",
    shortTitle: "CLI Reference",
    section: "Automation & Reference",
    summary: "Flags, diagnostics, soak tests, Golden Baselines, report exports, and CI exit codes for sigprobe-cli.",
    editPath: "components/docs/DocPages.tsx",
    headings: [
      { id: "diagnostic-commands", label: "Common commands" },
      { id: "global-flags", label: "Global flags" },
      { id: "soak-and-baselines", label: "Soak & baselines" },
      { id: "ci-exit-codes", label: "Exit codes & exports" },
    ],
  },
  {
    slug: "workbench",
    href: "/docs/workbench",
    title: "Desktop Workbench & Settings",
    shortTitle: "Workbench & Settings",
    section: "Automation & Reference",
    summary: "Views, keyboard shortcuts, log retention, simulator profiles, and persistent configuration.",
    editPath: "components/docs/DocPages.tsx",
    headings: [
      { id: "nine-views", label: "Workbench views" },
      { id: "keyboard-shortcuts", label: "Keyboard shortcuts" },
      { id: "settings-and-retention", label: "Settings & retention" },
      { id: "simulator-profiles", label: "Fault simulator" },
    ],
  },
  {
    slug: "screenshots",
    href: "/docs/screenshots",
    title: "Screenshots",
    shortTitle: "Screenshots",
    section: "Automation & Reference",
    summary: "Full-resolution captures of Fleet Overview, Logic Analyzer, PCB Pinout, Flasher, Agent Hub, and Settings.",
    editPath: "components/docs/DocPages.tsx",
    headings: [],
  },
];

export const KEYBOARD_SHORTCUTS = [
  { keys: "Ctrl + K", action: "Open command palette (views, modes, probes, exports, themes)" },
  { keys: "Ctrl + R", action: "Trigger active hardware probe across attached boards" },
  { keys: "Ctrl + P", action: "Pause or resume the live polling loop" },
  { keys: "Ctrl + E", action: "Export diagnostic report as Markdown" },
  { keys: "Ctrl + Shift + E", action: "Export diagnostic report as JSON" },
  { keys: "Ctrl + Alt + E", action: "Export telemetry table as CSV" },
  { keys: "Ctrl + 1 … 9", action: "Switch directly between Fleet Overview and Settings" },
  { keys: "Ctrl + Q", action: "Quit SigProbe" },
];
