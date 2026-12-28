import Link from "next/link";
import { ArrowRight, Download } from "lucide-react";
import BrailleChipBackdrop from "@/components/BrailleChipBackdrop";
import HomeBelowFold from "@/components/HomeBelowFold";
import ReleaseStatusPill from "@/components/ReleaseStatusPill";
import SignalScopeStrip from "@/components/SignalScopeStrip";
import SiteTopBar from "@/components/SiteTopBar";

const SUPPORTED_HARDWARE = [
  "J-Link",
  "ST-LINK",
  "CMSIS-DAP",
  "FTDI MPSSE",
  "Total Phase Cheetah",
  "Renesas E1 / E2 / E20",
];

export default function HomePage() {
  return (
    <div className="min-h-dvh bg-[var(--background)]">
      <SiteTopBar active="home" showRipple />

      {/* Hero: live Braille 3D QFP microprocessor IC (overflow clipped strictly to backdrop layer) */}
      <section className="relative z-20 border-b border-[var(--hairline)]">
        <div aria-hidden="true" className="pointer-events-none absolute inset-0 overflow-hidden">
          <BrailleChipBackdrop scene="chip" />
          <div className="chip-ambient-glow absolute inset-0 z-[2]" />
          <div className="absolute inset-y-0 left-0 z-[5] hidden w-[min(60%,44rem)] bg-gradient-to-r from-[var(--background)] via-[var(--background)]/88 via-58% to-transparent md:block" />
        </div>

        <main className="relative z-10 mx-auto flex w-full max-w-7xl items-center px-4 py-16 sm:px-6 md:min-h-[min(calc(100dvh-4rem),43rem)] md:py-20 lg:px-8">
          <div className="w-full max-w-[33rem]">
            <div
              className="animate-hero-rise flex items-center gap-2 font-mono text-[12px] tracking-[0.04em] text-[var(--muted)]"
              style={{ animationDelay: "40ms" }}
            >
              <span className="text-[var(--body)]">sigprobe</span>
              <span aria-hidden="true" className="opacity-45">
                /
              </span>
              <span>linux hardware workbench</span>
              <span
                aria-hidden="true"
                className="animate-cursor-blink ml-0.5 inline-block h-3 w-[2px] bg-[var(--accent)]"
              />
            </div>

            <h1
              className="animate-hero-rise mt-3 text-[clamp(2.2rem,4.1vw,3.15rem)] font-medium leading-[1.07] tracking-[-0.035em] text-[var(--strong)]"
              style={{ animationDelay: "120ms" }}
            >
              Debug JTAG, SPI and Renesas boards from one Linux app.
            </h1>

            <div
              className="animate-draw-line mt-4 h-px w-10 bg-[var(--accent-line)]"
              style={{ animationDelay: "220ms" }}
            />

            <p
              className="animate-hero-rise mt-4 max-w-[30rem] text-[16px] leading-[1.64] text-[var(--body)]"
              style={{ animationDelay: "260ms" }}
            >
              A local Rust desktop workbench and CLI for hardware probes, firmware flashing, and AI
              agent (MCP) support.
            </p>

            {/* Portfolio-style rounded-full pill buttons with hover sheen */}
            <div
              className="animate-hero-rise mt-7 flex flex-wrap items-center gap-3"
              style={{ animationDelay: "340ms" }}
            >
              <a
                href="#install"
                className="btn-sheen inline-flex min-h-10 items-center gap-2 rounded-full bg-[var(--strong)] px-5 font-mono text-[12.5px] font-medium text-[var(--background)] transition-all duration-150 hover:opacity-92 active:scale-95"
              >
                <Download size={14} strokeWidth={1.9} />
                <span>Download for Linux</span>
              </a>
              <Link
                href="/docs"
                className="group inline-flex min-h-10 items-center gap-2 rounded-full border border-[var(--hairline-strong)] bg-[var(--surface)] px-5 font-mono text-[12.5px] text-[var(--strong)] backdrop-blur-md transition-all duration-150 hover:bg-[var(--surface-hover)] active:scale-95"
              >
                <span>Read the docs</span>
                <ArrowRight
                  size={14}
                  strokeWidth={1.8}
                  className="transition-transform duration-200 group-hover:translate-x-0.5"
                />
              </Link>
            </div>

            <div className="animate-hero-rise mt-6" style={{ animationDelay: "420ms" }}>
              <ReleaseStatusPill />
            </div>
          </div>
        </main>
      </section>

      {/* Quiet supported hardware strip + live 2-channel hardware oscilloscope ribbon */}
      <div className="relative z-10 border-b border-[var(--hairline)] bg-[var(--background)]">
        <div className="mx-auto flex w-full max-w-7xl flex-wrap items-center justify-between gap-x-6 gap-y-2 px-4 pt-4 pb-1 font-mono text-[12.5px] text-[var(--muted)] sm:px-6 lg:px-8">
          <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
            <span className="text-[var(--body)]">Works with</span>
            <span className="flex flex-wrap items-center gap-x-3.5 gap-y-1">
              {SUPPORTED_HARDWARE.map((name, i) => (
                <span key={name} className="inline-flex items-center gap-3.5">
                  <span className="transition-colors hover:text-[var(--strong)]">{name}</span>
                  {i < SUPPORTED_HARDWARE.length - 1 && (
                    <span aria-hidden="true" className="text-[var(--hairline-strong)]">
                      ·
                    </span>
                  )}
                </span>
              ))}
            </span>
          </div>
          <span className="hidden items-center gap-1.5 text-[11px] text-[var(--muted)] lg:inline-flex">
            <span className="h-1.5 w-1.5 rounded-full bg-[var(--accent)] opacity-60" />
            <span>live signal preview</span>
          </span>
        </div>
        <div className="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
          <SignalScopeStrip />
        </div>
      </div>

      <HomeBelowFold />
    </div>
  );
}
