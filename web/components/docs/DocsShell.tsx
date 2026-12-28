"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { ArrowLeft, ArrowRight, ArrowUp, ArrowUpRight, ChevronDown, List } from "lucide-react";
import SiteTopBar, { type TopBarActive } from "@/components/SiteTopBar";
import { DOC_PAGES, SITE, type DocNavItem } from "@/lib/sigprobe-data";

const SECTIONS: DocNavItem["section"][] = [
  "Getting Started",
  "Hardware & Flashing",
  "Automation & Reference",
];

export default function DocsShell({
  currentSlug,
  children,
}: {
  currentSlug: string;
  children: React.ReactNode;
}) {
  const [mobileNavOpen, setMobileNavOpen] = useState(false);
  const [activeHeading, setActiveHeading] = useState<string>("");

  const currentIdx = DOC_PAGES.findIndex((p) => p.slug === currentSlug);
  const current = DOC_PAGES[currentIdx] ?? DOC_PAGES[0];
  const prev = currentIdx > 0 ? DOC_PAGES[currentIdx - 1] : null;
  const next =
    currentIdx >= 0 && currentIdx < DOC_PAGES.length - 1 ? DOC_PAGES[currentIdx + 1] : null;

  const isWideGallery = currentSlug === "screenshots";

  const activeTopBar: TopBarActive =
    currentSlug === "installation"
      ? "install"
      : currentSlug === "mcp"
        ? "mcp"
        : currentSlug === "screenshots"
          ? "screenshots"
          : "docs";

  useEffect(() => {
    if (isWideGallery || current.headings.length === 0) return;
    const ids = current.headings.map((h) => h.id);
    const elements = ids
      .map((id) => document.getElementById(id))
      .filter((el): el is HTMLElement => el !== null);
    if (elements.length === 0) return;

    const obs = new IntersectionObserver(
      (entries) => {
        const visible = entries
          .filter((e) => e.isIntersecting)
          .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top);
        if (visible[0]?.target.id) {
          setActiveHeading(visible[0].target.id);
        }
      },
      { rootMargin: "-90px 0px -65% 0px", threshold: 0 }
    );

    elements.forEach((el) => obs.observe(el));
    return () => obs.disconnect();
  }, [current.headings, isWideGallery]);

  const renderSidebarLinks = (onSelect?: () => void) => (
    <div className="space-y-6">
      {SECTIONS.map((sectionName) => {
        const items = DOC_PAGES.filter((p) => p.section === sectionName);
        return (
          <div key={sectionName}>
            <div className="mb-2 px-3 text-[13px] font-semibold text-[var(--strong)]">
              {sectionName}
            </div>
            <ul className="space-y-0.5">
              {items.map((page) => {
                const isActive = page.slug === current.slug;
                return (
                  <li key={page.href}>
                    <Link
                      href={page.href}
                      onClick={onSelect}
                      aria-current={isActive ? "page" : undefined}
                      className={`relative flex min-h-9 items-center rounded-md px-3 py-1.5 text-[14px] transition-colors ${
                        isActive
                          ? "font-medium text-[var(--strong)]"
                          : "text-[var(--muted)] hover:text-[var(--strong)]"
                      }`}
                    >
                      {isActive && (
                        <span
                          aria-hidden="true"
                          className="absolute top-2 bottom-2 left-0 w-[2px] rounded-full bg-[var(--strong)]"
                        />
                      )}
                      <span className="truncate">{page.shortTitle}</span>
                    </Link>
                  </li>
                );
              })}
            </ul>
          </div>
        );
      })}
    </div>
  );

  return (
    <div className="flex min-h-dvh flex-col bg-[var(--background)]">
      <SiteTopBar active={activeTopBar} />

      <div className="mx-auto flex w-full max-w-[84rem] flex-1 gap-8 px-4 py-10 sm:px-6 lg:gap-12 lg:px-8">
        {/* Left sticky sidebar — plain links, semibold headers, no promo card */}
        <aside aria-label="Documentation sidebar" className="hidden w-56 shrink-0 lg:block">
          <div className="sticky top-24 max-h-[calc(100vh-7rem)] overflow-y-auto pr-2 pb-6">
            {renderSidebarLinks()}
          </div>
        </aside>

        {/* Center content */}
        <main className={`animate-panel-swap min-w-0 flex-1 ${isWideGallery ? "" : "max-w-[49rem]"}`}>
          {/* Mobile collapsible docs navigation */}
          <div className="mb-8 lg:hidden">
            <button
              type="button"
              onClick={() => setMobileNavOpen((v) => !v)}
              aria-expanded={mobileNavOpen}
              className="flex min-h-11 w-full cursor-pointer items-center justify-between gap-2 rounded-lg border border-[var(--hairline)] bg-[var(--surface)] px-3.5 text-[14px] text-[var(--strong)]"
            >
              <span className="inline-flex min-w-0 items-center gap-2 truncate">
                <List size={15} className="shrink-0 text-[var(--muted)]" />
                <span className="text-[var(--muted)]">Docs:</span>
                <span className="truncate font-medium">{current.shortTitle}</span>
              </span>
              <ChevronDown
                size={15}
                className={`shrink-0 text-[var(--muted)] transition-transform ${
                  mobileNavOpen ? "rotate-180" : ""
                }`}
              />
            </button>

            {mobileNavOpen && (
              <div className="mt-2 rounded-lg border border-[var(--hairline)] bg-[var(--surface)] p-3">
                {renderSidebarLinks(() => setMobileNavOpen(false))}
              </div>
            )}
          </div>

          {/* Clean Docs header — no caps, no hairline dash */}
          <nav aria-label="Breadcrumb" className="font-mono text-[12px] text-[var(--muted)]">
            <Link href="/docs" className="link-underline py-0.5 hover:text-[var(--strong)]">
              Docs
            </Link>
            <span aria-hidden="true" className="mx-2 opacity-50">
              /
            </span>
            <span>{current.section}</span>
          </nav>

          <h1 className="mt-2.5 text-[36px] font-medium leading-[1.1] tracking-[-0.03em] text-[var(--strong)]">
            {current.title}
          </h1>

          <div className="mt-3.5 h-px w-8 bg-[var(--accent-line)]" />

          <p className="mt-4 max-w-[44rem] text-[16.5px] leading-[1.62] text-[var(--muted)]">
            {current.summary}
          </p>

          {/* Compact jump links when right TOC is hidden */}
          {!isWideGallery && current.headings.length > 0 && (
            <div className="mt-6 flex flex-wrap items-center gap-x-5 gap-y-2 border-y border-[var(--hairline)] py-3 text-[13px] xl:hidden">
              <span className="font-medium text-[var(--muted)]">On this page</span>
              {current.headings.map((h) => (
                <a
                  key={h.id}
                  href={`#${h.id}`}
                  className="text-[var(--body)] hover:text-[var(--strong)]"
                >
                  {h.label}
                </a>
              ))}
            </div>
          )}

          {/* Article body */}
          <div className="mt-10 space-y-12 text-[16px] leading-[1.68] text-[var(--body)]">
            {children}
          </div>

          {/* Last updated + Edit on GitHub */}
          <div className="mt-12 flex flex-wrap items-center justify-between gap-3 border-t border-[var(--hairline)] pt-5 font-mono text-[12px] text-[var(--muted)]">
            <span>Last updated {SITE.lastUpdated}</span>
            <a
              href={`${SITE.repoEditBase}/${current.editPath}`}
              target="_blank"
              rel="noreferrer noopener"
              className="link-underline gap-1 py-0.5 hover:text-[var(--strong)]"
            >
              <span>Edit this page on GitHub</span>
              <ArrowUpRight size={12} />
            </a>
          </div>

          {/* Prev / Next */}
          <div className="mt-6 grid grid-cols-1 gap-4 sm:grid-cols-2">
            {prev ? (
              <Link
                href={prev.href}
                className="group rounded-xl border border-[var(--hairline)] bg-[var(--surface)] p-4 backdrop-blur-sm transition-colors hover:border-[var(--hairline-strong)] hover:bg-[var(--surface-hover)]"
              >
                <div className="inline-flex items-center gap-1 font-mono text-[12px] text-[var(--muted)]">
                  <ArrowLeft size={12} />
                  <span>Previous</span>
                </div>
                <div className="mt-1 text-[15px] font-medium text-[var(--strong)]">
                  {prev.title}
                </div>
              </Link>
            ) : (
              <div />
            )}

            {next && (
              <Link
                href={next.href}
                className="group rounded-xl border border-[var(--hairline)] bg-[var(--surface)] p-4 text-right backdrop-blur-sm transition-colors hover:border-[var(--hairline-strong)] hover:bg-[var(--surface-hover)]"
              >
                <div className="inline-flex items-center gap-1 font-mono text-[12px] text-[var(--muted)]">
                  <span>Next</span>
                  <ArrowRight size={12} />
                </div>
                <div className="mt-1 text-[15px] font-medium text-[var(--strong)]">
                  {next.title}
                </div>
              </Link>
            )}
          </div>
        </main>

        {/* Right sticky "On this page" TOC */}
        {!isWideGallery && current.headings.length > 0 && (
          <aside aria-label="On this page" className="hidden w-52 shrink-0 xl:block">
            <div className="sticky top-24 space-y-4">
              <div className="text-[13px] font-semibold text-[var(--strong)]">On this page</div>
              <ul className="space-y-1 border-l border-[var(--hairline)] pl-3.5 text-[14px]">
                {current.headings.map((h) => {
                  const active = activeHeading === h.id;
                  return (
                    <li key={h.id}>
                      <a
                        href={`#${h.id}`}
                        className={`block py-1 transition-colors ${
                          active
                            ? "font-medium text-[var(--strong)]"
                            : "text-[var(--muted)] hover:text-[var(--strong)]"
                        }`}
                      >
                        {h.label}
                      </a>
                    </li>
                  );
                })}
              </ul>
              <div className="border-t border-[var(--hairline)] pt-3">
                <a
                  href="#top"
                  onClick={(e) => {
                    e.preventDefault();
                    window.scrollTo({ top: 0, behavior: "smooth" });
                  }}
                  className="inline-flex min-h-8 items-center gap-1.5 text-[13px] text-[var(--muted)] hover:text-[var(--strong)]"
                >
                  <ArrowUp size={13} />
                  <span>Back to top</span>
                </a>
              </div>
            </div>
          </aside>
        )}
      </div>

      {/* Footer */}
      <footer className="border-t border-[var(--hairline)] bg-[var(--background)]">
        <div className="mx-auto flex w-full max-w-[84rem] flex-wrap items-center justify-between gap-4 px-4 py-6 font-mono text-[12.5px] text-[var(--muted)] sm:px-6 lg:px-8">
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
