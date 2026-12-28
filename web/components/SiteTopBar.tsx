"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { ArrowUpRight, Menu, Search, X } from "lucide-react";
import MinimalControls, { useSiteControls } from "@/components/MinimalControls";
import { SITE } from "@/lib/sigprobe-data";
import { THEME_LABEL, THEME_ORDER } from "@/lib/theme";

export type TopBarActive = "home" | "docs" | "install" | "mcp" | "screenshots" | "none";

const NAV_ITEMS: { key: Exclude<TopBarActive, "none">; label: string; href: string }[] = [
  { key: "home", label: "Home", href: "/" },
  { key: "docs", label: "Docs", href: "/docs" },
  { key: "install", label: "Install", href: "/docs/installation" },
  { key: "mcp", label: "MCP", href: "/docs/mcp" },
  { key: "screenshots", label: "Screenshots", href: "/docs/screenshots" },
];

export default function SiteTopBar({
  active = "none",
  showRipple = false,
}: {
  active?: TopBarActive;
  showRipple?: boolean;
}) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [scrollProgress, setScrollProgress] = useState(0);
  const { theme, setThemeDirect, setSearchOpen } = useSiteControls(false);

  useEffect(() => {
    const update = () => {
      const max = document.documentElement.scrollHeight - window.innerHeight;
      setScrollProgress(max > 16 ? Math.min(1, Math.max(0, window.scrollY / max)) : 0);
    };
    update();
    window.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update, { passive: true });
    return () => {
      window.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
    };
  }, []);

  useEffect(() => {
    if (!menuOpen) return;
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") setMenuOpen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [menuOpen]);

  return (
    <header className="sticky top-0 z-40 border-b border-[var(--hairline)] bg-[var(--background)]/82 backdrop-blur-md">
      <div className="mx-auto flex h-16 w-full max-w-7xl items-center justify-between gap-4 px-4 sm:px-6 lg:px-8">
        {/* Brand */}
        <Link
          href="/"
          className="link-underline inline-flex min-w-0 items-center gap-2.5 py-1 font-mono text-[13px] text-[var(--strong)]"
        >
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img
            src="/sigprobe-icon.svg"
            alt=""
            width={20}
            height={20}
            className="h-5 w-5 shrink-0 rounded-[4px]"
          />
          <span className="font-medium">sigprobe</span>
          <span className="hidden text-[var(--muted)] sm:inline">/ {SITE.tag}</span>
        </Link>

        {/* Portfolio `.link-underline` navigation */}
        <nav
          aria-label="Primary navigation"
          className="hidden items-center gap-6 font-mono text-[13px] md:flex"
        >
          {NAV_ITEMS.map((item) => {
            const isCurrent = active === item.key;
            return (
              <Link
                key={item.href}
                href={item.href}
                aria-current={isCurrent ? "page" : undefined}
                className={`link-underline py-1 ${
                  isCurrent ? "text-[var(--strong)]" : "text-[var(--muted)] hover:text-[var(--strong)]"
                }`}
              >
                {item.label}
              </Link>
            );
          })}
          <a
            href={SITE.repo}
            target="_blank"
            rel="noreferrer noopener"
            className="link-underline gap-1 py-1 text-[var(--muted)] hover:text-[var(--strong)]"
          >
            <span>GitHub</span>
            <ArrowUpRight size={12} />
          </a>
        </nav>

        {/* Desktop frosted portfolio pill controls */}
        <div className="hidden md:block">
          <MinimalControls showRipple={showRipple} />
        </div>

        {/* Mobile controls */}
        <div className="flex items-center gap-2 md:hidden">
          <button
            type="button"
            onClick={() => setSearchOpen(true)}
            aria-label="Search docs and tools"
            className="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-full border border-[var(--hairline)] bg-[var(--surface)] text-[var(--strong)] backdrop-blur-md"
          >
            <Search size={15} />
          </button>
          <button
            type="button"
            onClick={() => setMenuOpen((v) => !v)}
            aria-expanded={menuOpen}
            aria-label={menuOpen ? "Close navigation menu" : "Open navigation menu"}
            aria-controls="mobile-site-nav"
            className="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-full border border-[var(--hairline)] bg-[var(--surface)] text-[var(--strong)] backdrop-blur-md"
          >
            {menuOpen ? <X size={16} /> : <Menu size={16} />}
          </button>
        </div>
      </div>

      {/* Mobile drawer */}
      {menuOpen && (
        <nav
          id="mobile-site-nav"
          aria-label="Mobile navigation"
          className="border-t border-[var(--hairline)] bg-[var(--background)] px-4 py-4 md:hidden"
        >
          <ul className="space-y-1 font-mono text-[14px]">
            {NAV_ITEMS.map((item) => {
              const isCurrent = active === item.key;
              return (
                <li key={item.href}>
                  <Link
                    href={item.href}
                    onClick={() => setMenuOpen(false)}
                    aria-current={isCurrent ? "page" : undefined}
                    className={`flex min-h-11 items-center rounded-full px-4 transition-colors ${
                      isCurrent
                        ? "bg-[var(--accent-soft)] text-[var(--strong)]"
                        : "text-[var(--body)] hover:bg-[var(--surface-hover)] hover:text-[var(--strong)]"
                    }`}
                  >
                    {item.label}
                  </Link>
                </li>
              );
            })}
            <li>
              <a
                href={SITE.repo}
                target="_blank"
                rel="noreferrer noopener"
                onClick={() => setMenuOpen(false)}
                className="flex min-h-11 items-center justify-between rounded-full px-4 text-[var(--body)] hover:bg-[var(--surface-hover)] hover:text-[var(--strong)]"
              >
                <span>GitHub</span>
                <ArrowUpRight size={14} />
              </a>
            </li>
          </ul>
          <div className="mt-4 flex items-center justify-between gap-3 border-t border-[var(--hairline)] pt-4">
            <span className="font-mono text-[12px] text-[var(--muted)]">Theme</span>
            <div className="inline-flex items-center gap-0.5 rounded-full border border-[var(--hairline)] bg-[var(--surface)] p-1 font-mono text-[12px]">
              {THEME_ORDER.map((mode) => (
                <button
                  key={mode}
                  type="button"
                  onClick={() => setThemeDirect(mode)}
                  aria-pressed={theme === mode}
                  className={`cursor-pointer rounded-full px-3 py-1 transition-colors ${
                    theme === mode
                      ? "bg-[var(--accent-soft)] text-[var(--strong)]"
                      : "text-[var(--muted)] hover:text-[var(--strong)]"
                  }`}
                >
                  {THEME_LABEL[mode]}
                </button>
              ))}
            </div>
          </div>
        </nav>
      )}
      {/* Subtle scroll progress hairline along the bottom edge of the header */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute right-0 bottom-0 left-0 h-[1.5px] origin-left bg-[var(--accent)] opacity-55 transition-transform duration-75"
        style={{ transform: `scaleX(${scrollProgress})` }}
      />
    </header>
  );
}
