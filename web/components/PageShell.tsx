import Link from "next/link";
import { ArrowUpRight } from "lucide-react";
import BrailleChipBackdrop, { type BrailleScene } from "@/components/BrailleChipBackdrop";
import SiteTopBar, { type TopBarActive } from "@/components/SiteTopBar";
import { SITE } from "@/lib/sigprobe-data";

export default function PageShell({
  children,
  active = "none",
  scene,
  maxWidthClass = "max-w-3xl",
}: {
  children: React.ReactNode;
  active?: TopBarActive;
  scene?: BrailleScene;
  maxWidthClass?: string;
}) {
  return (
    <div className="flex min-h-dvh flex-col bg-[var(--background)]">
      <SiteTopBar active={active} showRipple={Boolean(scene)} />

      <div className="relative z-20 flex flex-1 flex-col">
        {scene && (
          <div aria-hidden="true" className="pointer-events-none absolute inset-0 overflow-hidden">
            <BrailleChipBackdrop scene={scene} />
            <div className="absolute inset-y-0 left-0 z-[5] hidden w-[min(60%,40rem)] bg-gradient-to-r from-[var(--background)] via-[var(--background)]/88 via-62% to-transparent md:block" />
          </div>
        )}

        <main
          className={`relative z-10 mx-auto flex w-full flex-1 ${maxWidthClass} flex-col justify-center px-4 py-20 sm:px-6 lg:px-8`}
        >
          {children}
        </main>
      </div>

      <footer className="relative z-10 border-t border-[var(--hairline)] bg-[var(--background)]">
        <div className="mx-auto flex w-full max-w-7xl flex-wrap items-center justify-between gap-4 px-4 py-6 font-mono text-[12.5px] text-[var(--muted)] sm:px-6 lg:px-8">
          <nav aria-label="Footer navigation" className="flex flex-wrap items-center gap-6">
            <Link href="/" className="link-underline py-0.5 hover:text-[var(--strong)]">
              Home
            </Link>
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
        </div>
      </footer>
    </div>
  );
}
