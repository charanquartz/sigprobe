"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useRouter } from "next/navigation";
import { BookOpen, CornerDownLeft, Cpu, Search, Terminal, X } from "lucide-react";
import { DOC_PAGES, MCP_TOOLS, SITE } from "@/lib/sigprobe-data";

interface SearchHit {
  id: string;
  title: string;
  subtitle: string;
  href: string;
  kind: "Doc" | "Section" | "MCP Tool" | "Action";
  badge?: string;
}

export default function CommandSearch({
  open,
  onClose,
}: {
  open: boolean;
  onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const router = useRouter();

  const allItems = useMemo<SearchHit[]>(() => {
    const items: SearchHit[] = [
      {
        id: "home",
        title: "SigProbe Home",
        subtitle: "Overview, screenshots, and Linux install instructions",
        href: "/",
        kind: "Action",
      },
      {
        id: "download",
        title: `Download SigProbe ${SITE.tag}`,
        subtitle: "Prebuilt Linux x86_64 packages on GitHub Releases",
        href: SITE.releases,
        kind: "Action",
      },
    ];

    for (const page of DOC_PAGES) {
      items.push({
        id: `doc-${page.slug || "index"}`,
        title: page.title,
        subtitle: page.summary,
        href: page.href,
        kind: "Doc",
        badge: page.section,
      });
      for (const h of page.headings) {
        items.push({
          id: `sec-${page.slug}-${h.id}`,
          title: `${page.shortTitle}: ${h.label}`,
          subtitle: page.summary,
          href: `${page.href}#${h.id}`,
          kind: "Section",
        });
      }
    }

    for (const tool of MCP_TOOLS) {
      items.push({
        id: `mcp-${tool.name}`,
        title: tool.name,
        subtitle: tool.summary,
        href: `/docs/mcp/#tool-${tool.name}`,
        kind: "MCP Tool",
        badge: tool.access,
      });
    }

    return items;
  }, []);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return allItems.slice(0, 12);
    return allItems
      .filter(
        (i) =>
          i.title.toLowerCase().includes(q) ||
          i.subtitle.toLowerCase().includes(q) ||
          (i.badge && i.badge.toLowerCase().includes(q))
      )
      .slice(0, 14);
  }, [allItems, query]);

  const activeIdx = Math.min(selected, Math.max(0, filtered.length - 1));

  useEffect(() => {
    if (!open) return;
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    const t = setTimeout(() => inputRef.current?.focus(), 20);
    return () => {
      clearTimeout(t);
      document.body.style.overflow = prevOverflow;
    };
  }, [open]);

  const navigate = (hit: SearchHit) => {
    onClose();
    setQuery("");
    if (hit.href.startsWith("http")) {
      window.open(hit.href, "_blank", "noopener,noreferrer");
    } else {
      router.push(hit.href);
    }
  };

  if (!open || typeof document === "undefined") return null;

  return createPortal(
    <div
      className="fixed inset-0 z-[120] flex items-start justify-center bg-black/62 px-4 pt-[12vh] backdrop-blur-sm"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label="Search documentation and MCP tools"
    >
      <div
        className="w-full max-w-xl overflow-hidden rounded-xl border border-[var(--hairline-strong)] bg-[var(--surface-elevated)]"
        style={{ boxShadow: "var(--shadow-popover)" }}
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            onClose();
          } else if (e.key === "ArrowDown") {
            e.preventDefault();
            setSelected((prev) => Math.min(prev + 1, Math.max(0, filtered.length - 1)));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setSelected((prev) => Math.max(prev - 1, 0));
          } else if (e.key === "Enter" && filtered[activeIdx]) {
            e.preventDefault();
            navigate(filtered[activeIdx]);
          }
        }}
      >
        <div className="flex items-center gap-3 border-b border-[var(--hairline)] px-4 py-3">
          <Search size={16} className="shrink-0 text-[var(--muted)]" />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelected(0);
            }}
            placeholder="Search docs, CLI commands, or MCP tools…"
            className="w-full bg-transparent text-[15px] text-[var(--strong)] placeholder:text-[var(--muted)] focus:outline-none"
          />
          <button
            type="button"
            onClick={onClose}
            aria-label="Close search"
            className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-md text-[var(--muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--strong)]"
          >
            <X size={16} />
          </button>
        </div>

        <div className="max-h-[56vh] overflow-y-auto p-2">
          {filtered.length === 0 ? (
            <div className="px-4 py-10 text-center text-[14px] text-[var(--muted)]">
              No matches for &ldquo;{query}&rdquo;
            </div>
          ) : (
            <ul className="space-y-0.5">
              {filtered.map((hit, idx) => {
                const isActive = idx === activeIdx;
                const Icon =
                  hit.kind === "MCP Tool" ? Cpu : hit.kind === "Action" ? Terminal : BookOpen;
                return (
                  <li key={hit.id}>
                    <button
                      type="button"
                      onMouseEnter={() => setSelected(idx)}
                      onClick={() => navigate(hit)}
                      className={`flex w-full cursor-pointer items-center justify-between gap-3 rounded-lg px-3 py-2.5 text-left transition-colors ${
                        isActive
                          ? "bg-[var(--surface-hover)] text-[var(--strong)]"
                          : "text-[var(--body)] hover:bg-[var(--surface-hover)]"
                      }`}
                    >
                      <div className="flex min-w-0 items-start gap-2.5">
                        <Icon
                          size={15}
                          className={`mt-1 shrink-0 ${
                            isActive ? "text-[var(--strong)]" : "text-[var(--muted)]"
                          }`}
                        />
                        <div className="min-w-0">
                          <div
                            className={`truncate text-[14px] font-medium ${
                              hit.kind === "MCP Tool" ? "font-mono text-[13px]" : ""
                            }`}
                          >
                            {hit.title}
                          </div>
                          <div className="truncate text-[13px] text-[var(--muted)]">
                            {hit.subtitle}
                          </div>
                        </div>
                      </div>
                      <div className="flex shrink-0 items-center gap-2">
                        {hit.badge && (
                          <span className="rounded bg-[var(--inline-code-bg)] px-2 py-0.5 text-[12px] text-[var(--muted)]">
                            {hit.badge}
                          </span>
                        )}
                        {isActive && <CornerDownLeft size={13} className="text-[var(--strong)]" />}
                      </div>
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </div>

        <div className="flex items-center justify-between border-t border-[var(--hairline)] px-4 py-2.5 text-[12px] text-[var(--muted)]">
          <span>↑↓ navigate · Enter open · Esc close</span>
          <span className="font-mono">{SITE.tag}</span>
        </div>
      </div>
    </div>,
    document.body
  );
}
