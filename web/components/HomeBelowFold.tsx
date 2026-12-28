"use client";

import { useState } from "react";
import Link from "next/link";
import { ArrowRight, ArrowUpRight, ChevronDown, Maximize2 } from "lucide-react";
import CodeBlock from "@/components/ui/CodeBlock";
import ImageLightbox from "@/components/ui/ImageLightbox";
import Reveal from "@/components/ui/Reveal";
import { themedScreenshotSrc, useActiveTheme } from "@/components/ui/useActiveTheme";
import { SCREENSHOTS, SITE } from "@/lib/sigprobe-data";

const FEATURED_SHOTS = SCREENSHOTS.filter((s) => s.featured);

const CAPABILITIES = [
  {
    title: "JTAG & SWD probes",
    desc: "Pin OpenOCD to each probe serial, sweep TCK clocks, and inspect IDC pinouts.",
    href: "/docs/probes#jtag-swd",
  },
  {
    title: "Cheetah SPI sweeps",
    desc: "Test Total Phase adapters up to 40 MHz, read JEDEC IDs, and run loopback checks.",
    href: "/docs/probes#cheetah-spi",
  },
  {
    title: "Renesas SCIF UART",
    desc: "Monitor framing errors, modem LEDs, auto-baud detection, and serial consoles.",
    href: "/docs/probes#renesas-scif",
  },
  {
    title: "Image flasher",
    desc: "Erase, write, and verify firmware formats with CRC-32 and SHA-256 hash gates.",
    href: "/docs/flasher",
  },
  {
    title: "AI agent support",
    desc: "Expose 34 read-only-by-default MCP tools to coding agents over stdio or localhost HTTP.",
    href: "/docs/mcp",
  },
  {
    title: "Bench lab & baselines",
    desc: "Run soak tests, diff against saved baselines in CI, or rehearse with simulated boards.",
    href: "/docs/workbench",
  },
] as const;

type InstallKey = "deb" | "tar" | "source" | "udev" | "mcp";

const INSTALL_SNIPPETS: Record<InstallKey, { label: string; filename: string; code: string }> = {
  deb: {
    label: ".deb",
    filename: "Ubuntu / Debian",
    code: `curl -LO ${SITE.debUrl}
sudo apt install ./sigprobe_${SITE.version}_amd64.deb
sigprobe`,
  },
  tar: {
    label: ".tar.gz",
    filename: "Portable Linux x86_64",
    code: `curl -LO ${SITE.tarUrl}
tar -xzf sigprobe-${SITE.version}-linux-x86_64.tar.gz
./sigprobe-${SITE.version}-linux-x86_64/sigprobe`,
  },
  source: {
    label: "source",
    filename: "Rust 1.85+ with GTK4 and Libadwaita",
    code: `sudo apt install -y build-essential pkg-config libgtk-4-dev libadwaita-1-dev openocd
git clone ${SITE.repo}.git && cd sigprobe
CARGO_BUILD_JOBS=2 cargo build --release --workspace`,
  },
  udev: {
    label: "udev",
    filename: "Non-root USB and serial permissions",
    code: `sigprobe-cli udev-rules | sudo tee /etc/udev/rules.d/99-sigprobe.rules > /dev/null
sudo udevadm control --reload-rules && sudo udevadm trigger
sudo usermod -aG plugdev,dialout "$USER"`,
  },
  mcp: {
    label: "mcp",
    filename: "Generate agent client config or start local HTTP",
    code: `sigprobe-cli --mode live agent-config --client antigravity
sigprobe-cli --mode live mcp-http --bind 127.0.0.1:8787`,
  },
};

const FAQ_ITEMS = [
  {
    q: "Does SigProbe need an internet connection or an account?",
    a: "No. Everything runs locally on your Linux machine with no telemetry, cloud sync, or sign-in required.",
  },
  {
    q: "Which Linux distributions are supported?",
    a: "Prebuilt .deb and portable .tar.gz releases target x86_64 Linux (Ubuntu 24.04+, Debian 12+, Fedora, Arch). Source builds work anywhere GTK4, Libadwaita, and Rust 1.85+ are available.",
  },
  {
    q: "Can I try SigProbe without physical hardware attached?",
    a: "Yes. Switch the app to a simulator profile or pass --mode sim-fleet to the CLI to test sweeps, flashing, baselines, and MCP tools without boards on your desk.",
  },
  {
    q: "Is it safe to connect AI agents to live hardware?",
    a: "Yes. The MCP server starts read-only by default. Destructive flash writes and erases stay locked unless you explicitly pass --allow-writes and confirm each operation.",
  },
];

export default function HomeBelowFold() {
  const theme = useActiveTheme();
  const [shotIdx, setShotIdx] = useState(0);
  const [lightboxIdx, setLightboxIdx] = useState<number | null>(null);
  const [installTab, setInstallTab] = useState<InstallKey>("deb");

  const activeShot = FEATURED_SHOTS[shotIdx] ?? FEATURED_SHOTS[0];
  const activeShotSrc = themedScreenshotSrc(activeShot.file, theme);

  return (
    <div className="relative z-10 bg-[var(--background)]">
      <div className="mx-auto w-full max-w-7xl space-y-24 px-4 py-20 sm:px-6 lg:px-8">
        {/* ── See it in action ──────────────────────────────────────────────── */}
        <section id="preview">
          <Reveal>
            <div className="flex flex-wrap items-baseline justify-between gap-4">
              <h2 className="text-[28px] font-medium tracking-[-0.03em] text-[var(--strong)]">
                See it in action
              </h2>
              <Link
                href="/docs/screenshots"
                className="link-underline gap-1.5 py-0.5 font-mono text-[12.5px] text-[var(--muted)] hover:text-[var(--strong)]"
              >
                <span>All screenshots</span>
                <ArrowRight size={13} />
              </Link>
            </div>

            <div role="tablist" aria-label="Application views" className="mt-5 flex flex-wrap gap-2">
              {FEATURED_SHOTS.map((shot, i) => {
                const active = i === shotIdx;
                return (
                  <button
                    key={shot.id}
                    role="tab"
                    type="button"
                    aria-selected={active}
                    onClick={() => setShotIdx(i)}
                    className={`inline-flex min-h-9 cursor-pointer items-center rounded-full border px-4 font-mono text-[12.5px] transition-all duration-150 active:scale-95 ${
                      active
                        ? "border-[var(--hairline-strong)] bg-[var(--accent-soft)] text-[var(--strong)]"
                        : "border-[var(--hairline)] bg-[var(--surface)] text-[var(--muted)] hover:border-[var(--hairline-strong)] hover:text-[var(--strong)]"
                    }`}
                  >
                    {shot.shortTitle}
                  </button>
                );
              })}
            </div>
          </Reveal>

          <Reveal delay={90}>
            <figure className="mt-5">
              <button
                key={activeShot.id}
                type="button"
                onClick={() => setLightboxIdx(shotIdx)}
                className="animate-panel-swap group relative block w-full cursor-zoom-in overflow-hidden rounded-xl border border-[var(--hairline)] bg-[var(--surface)] transition-all duration-300 hover:border-[var(--hairline-strong)]"
                aria-label={`Open full view of ${activeShot.title}`}
              >
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img
                  src={activeShotSrc}
                  alt={activeShot.title}
                  width={activeShot.width}
                  height={activeShot.height}
                  loading="lazy"
                  className="block h-auto w-full transition-transform duration-500 ease-out group-hover:scale-[1.008]"
                />
                <span
                  aria-hidden="true"
                  className="pointer-events-none absolute right-3 bottom-3 inline-flex translate-y-1 items-center gap-1.5 rounded-full border border-white/20 bg-black/70 px-3 py-1.5 font-mono text-[11.5px] text-white opacity-0 backdrop-blur-md transition-all duration-200 group-hover:translate-y-0 group-hover:opacity-100"
                >
                  <Maximize2 size={12} />
                  <span>Zoom</span>
                </span>
              </button>
              <figcaption className="mt-3 flex flex-wrap items-baseline justify-between gap-3 text-[14px] text-[var(--muted)]">
                <span>{activeShot.caption}</span>
                <button
                  type="button"
                  onClick={() => setLightboxIdx(shotIdx)}
                  className="link-underline shrink-0 cursor-pointer py-0.5 font-mono text-[12.5px] text-[var(--body)] hover:text-[var(--strong)]"
                >
                  Open full size
                </button>
              </figcaption>
            </figure>
          </Reveal>
        </section>

        {/* ── What it does — staggered portfolio hairline ledger ────────────── */}
        <section id="capabilities">
          <Reveal>
            <div className="flex flex-wrap items-baseline justify-between gap-4">
              <h2 className="text-[28px] font-medium tracking-[-0.03em] text-[var(--strong)]">
                What it does
              </h2>
              <Link
                href="/docs"
                className="link-underline gap-1.5 py-0.5 font-mono text-[12.5px] text-[var(--muted)] hover:text-[var(--strong)]"
              >
                <span>Read the docs</span>
                <ArrowRight size={13} />
              </Link>
            </div>
          </Reveal>

          <div className="mt-6 grid grid-cols-1 border-t border-[var(--hairline)] md:grid-cols-2 md:gap-x-10">
            {CAPABILITIES.map((cap, idx) => (
              <Reveal key={cap.title} delay={idx * 55}>
                <Link
                  href={cap.href}
                  className="group relative flex h-full items-start justify-between gap-4 py-6 transition-colors duration-200 hover:bg-[var(--surface-hover)] md:-mx-3 md:rounded-lg md:px-3"
                >
                  <span
                    aria-hidden="true"
                    className="pointer-events-none absolute right-0 bottom-0 left-0 h-px bg-[var(--hairline)] md:right-3 md:left-3"
                  />
                  <span
                    aria-hidden="true"
                    className="pointer-events-none absolute right-0 bottom-0 left-0 h-px origin-left scale-x-0 bg-[var(--accent)] opacity-80 transition-transform duration-300 ease-out group-hover:scale-x-100 group-focus-visible:scale-x-100 md:right-3 md:left-3"
                  />
                  <div>
                    <h3 className="text-[18px] font-medium tracking-[-0.015em] text-[var(--strong)] transition-transform duration-200 group-hover:translate-x-0.5">
                      {cap.title}
                    </h3>
                    <p className="mt-1.5 text-[15px] leading-[1.6] text-[var(--muted)] transition-colors duration-200 group-hover:text-[var(--body)]">
                      {cap.desc}
                    </p>
                  </div>
                  <ArrowRight
                    size={16}
                    strokeWidth={1.7}
                    className="mt-1 shrink-0 text-[var(--muted)] transition-all duration-200 group-hover:translate-x-1 group-hover:text-[var(--accent)]"
                  />
                </Link>
              </Reveal>
            ))}
          </div>
        </section>

        {/* ── Install ───────────────────────────────────────────────────────── */}
        <section id="install">
          <Reveal>
            <div className="flex flex-wrap items-end justify-between gap-4">
              <h2 className="text-[28px] font-medium tracking-[-0.03em] text-[var(--strong)]">
                Install
              </h2>

              <div role="tablist" aria-label="Install methods" className="flex flex-wrap gap-1.5">
                {(Object.keys(INSTALL_SNIPPETS) as InstallKey[]).map((key) => {
                  const active = installTab === key;
                  return (
                    <button
                      key={key}
                      role="tab"
                      type="button"
                      aria-selected={active}
                      onClick={() => setInstallTab(key)}
                      className={`inline-flex min-h-8 cursor-pointer items-center rounded-full border px-3.5 font-mono text-[12px] transition-all duration-150 active:scale-95 ${
                        active
                          ? "border-[var(--hairline-strong)] bg-[var(--accent-soft)] text-[var(--strong)]"
                          : "border-[var(--hairline)] bg-[var(--surface)] text-[var(--muted)] hover:border-[var(--hairline-strong)] hover:text-[var(--strong)]"
                      }`}
                    >
                      {INSTALL_SNIPPETS[key].label}
                    </button>
                  );
                })}
              </div>
            </div>

            <div key={installTab} className="animate-panel-swap mt-5">
              <CodeBlock
                code={INSTALL_SNIPPETS[installTab].code}
                filename={INSTALL_SNIPPETS[installTab].filename}
              />
            </div>
          </Reveal>
        </section>

        {/* ── FAQ ───────────────────────────────────────────────────────────── */}
        <section id="faq" className="max-w-3xl">
          <Reveal>
            <h2 className="text-[28px] font-medium tracking-[-0.03em] text-[var(--strong)]">
              FAQ
            </h2>

            <div className="mt-6 divide-y divide-[var(--hairline)] border-y border-[var(--hairline)]">
              {FAQ_ITEMS.map((item) => (
                <details key={item.q} className="faq-item group py-5">
                  <summary className="flex cursor-pointer items-center justify-between gap-4 text-[16px] font-medium text-[var(--strong)] transition-opacity hover:opacity-85">
                    <span>{item.q}</span>
                    <ChevronDown
                      size={16}
                      className="shrink-0 text-[var(--muted)] transition-transform duration-200 group-open:rotate-180"
                    />
                  </summary>
                  <p className="faq-body mt-3 text-[15px] leading-[1.65] text-[var(--body)]">
                    {item.a}
                  </p>
                </details>
              ))}
            </div>
          </Reveal>
        </section>

        {/* ── Quiet portfolio footer ────────────────────────────────────────── */}
        <Reveal>
          <footer className="flex flex-wrap items-center justify-between gap-4 border-t border-[var(--hairline)] pt-6 font-mono text-[12.5px] text-[var(--muted)]">
            <nav aria-label="Footer links" className="flex flex-wrap items-center gap-6">
              <Link href="/docs" className="link-underline py-0.5 hover:text-[var(--strong)]">
                Docs
              </Link>
              <Link
                href="/docs/installation"
                className="link-underline py-0.5 hover:text-[var(--strong)]"
              >
                Install
              </Link>
              <Link href="/docs/mcp" className="link-underline py-0.5 hover:text-[var(--strong)]">
                MCP
              </Link>
              <Link
                href="/docs/screenshots"
                className="link-underline py-0.5 hover:text-[var(--strong)]"
              >
                Screenshots
              </Link>
              <a
                href={SITE.repo}
                target="_blank"
                rel="noreferrer noopener"
                className="link-underline gap-1 py-0.5 hover:text-[var(--strong)]"
              >
                <span>GitHub</span>
                <ArrowUpRight size={12} />
              </a>
            </nav>
            <span>© 2026 {SITE.author} · MIT</span>
          </footer>
        </Reveal>
      </div>

      <ImageLightbox
        items={FEATURED_SHOTS}
        index={lightboxIdx}
        onClose={() => setLightboxIdx(null)}
        onChangeIndex={(next) => {
          setLightboxIdx(next);
          setShotIdx(next);
        }}
      />
    </div>
  );
}
