"use client";

import { useMemo, useState } from "react";
import { AlertTriangle, Check, Info, LayoutGrid, Rows3 } from "lucide-react";
import ImageLightbox from "@/components/ui/ImageLightbox";
import { themedScreenshotSrc, useActiveTheme } from "@/components/ui/useActiveTheme";
import type { ScreenshotItem } from "@/lib/sigprobe-data";

export function DocSection({
  id,
  title,
  children,
}: {
  id: string;
  title: string;
  children: React.ReactNode;
}) {
  const [copied, setCopied] = useState(false);

  const copyAnchor = async () => {
    const url = `${window.location.origin}${window.location.pathname}#${id}`;
    window.history.replaceState(null, "", `#${id}`);
    try {
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 1400);
    } catch {
      // ignore clipboard errors
    }
  };

  return (
    <section id={id} className="space-y-4">
      <h2 className="flex items-center gap-2 border-b border-[var(--hairline)] pb-2.5 text-[24px] font-semibold tracking-[-0.02em] text-[var(--strong)]">
        <span>{title}</span>
        <button
          type="button"
          onClick={copyAnchor}
          aria-label={`Copy link to ${title}`}
          title="Copy section link"
          className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-md text-[15px] font-normal text-[var(--muted)] opacity-50 transition-opacity hover:bg-[var(--surface-hover)] hover:text-[var(--strong)] hover:opacity-100 focus-visible:opacity-100"
        >
          {copied ? <Check size={14} style={{ color: "var(--status-ok)" }} /> : "#"}
        </button>
      </h2>
      {children}
    </section>
  );
}

/** Neutral callout with a 2px left border; color is used only for warnings. */
export function Callout({
  tone = "info",
  title,
  children,
}: {
  tone?: "info" | "tip" | "warning";
  title: string;
  children: React.ReactNode;
}) {
  const isWarning = tone === "warning";
  const Icon = isWarning ? AlertTriangle : Info;

  return (
    <div
      className="rounded-r-lg border-l-2 px-4 py-3.5 text-[15px] leading-[1.6] text-[var(--body)]"
      style={{
        backgroundColor: isWarning ? "var(--status-warn-bg)" : "var(--surface)",
        borderColor: isWarning ? "var(--status-warn-border)" : "var(--hairline-strong)",
      }}
    >
      <div className="flex items-center gap-2 text-[14px] font-semibold text-[var(--strong)]">
        <Icon
          size={15}
          style={{ color: isWarning ? "var(--status-warn)" : "var(--muted)" }}
        />
        <span>{title}</span>
      </div>
      <div className="mt-1">{children}</div>
    </div>
  );
}

/** Clean definition list for short two-column reference items. */
export function SpecList({ items }: { items: { term: string; detail: React.ReactNode }[] }) {
  return (
    <dl className="divide-y divide-[var(--hairline)] border-y border-[var(--hairline)]">
      {items.map((item) => (
        <div
          key={item.term}
          className="grid grid-cols-1 gap-1 py-3.5 sm:grid-cols-[12.5rem_1fr] sm:gap-6"
        >
          <dt className="text-[14px] font-semibold text-[var(--strong)]">{item.term}</dt>
          <dd className="text-[15px] leading-[1.6] text-[var(--body)]">{item.detail}</dd>
        </div>
      ))}
    </dl>
  );
}

export function SpecTable({
  headers,
  rows,
}: {
  headers: string[];
  rows: (string | React.ReactNode)[][];
}) {
  return (
    <div className="overflow-x-auto rounded-xl border border-[var(--hairline)] bg-[var(--surface)]">
      <table className="w-full border-collapse text-left text-[14px]">
        <thead>
          <tr className="border-b border-[var(--hairline)] text-[13px] font-medium text-[var(--muted)]">
            {headers.map((h) => (
              <th key={h} className="whitespace-nowrap px-4 py-3 font-medium">
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="divide-y divide-[var(--hairline)]">
          {rows.map((row, rIdx) => (
            <tr key={rIdx} className="transition-colors hover:bg-[var(--surface-hover)]">
              {row.map((cell, cIdx) => (
                <td
                  key={cIdx}
                  className={`px-4 py-3.5 align-top leading-[1.6] ${
                    cIdx === 0
                      ? "whitespace-nowrap font-medium text-[var(--strong)]"
                      : "text-[var(--body)]"
                  }`}
                >
                  {cell}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

const GALLERY_CATEGORIES = [
  "All",
  "Overview",
  "Probes",
  "Flasher",
  "Agent Hub",
  "Workbench",
] as const;

type GalleryCategory = (typeof GALLERY_CATEGORIES)[number];

export function InteractiveScreenshotGallery({ items }: { items: ScreenshotItem[] }) {
  const theme = useActiveTheme();
  const [category, setCategory] = useState<GalleryCategory>("All");
  const [layout, setLayout] = useState<"grid" | "large">("grid");
  const [lightboxIdx, setLightboxIdx] = useState<number | null>(null);

  const filtered = useMemo(() => {
    if (category === "All") return items;
    return items.filter((s) => s.category === category);
  }, [items, category]);

  return (
    <div className="space-y-6">
      {/* Portfolio pill category filters + layout toggle */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div role="tablist" aria-label="Screenshot categories" className="flex flex-wrap gap-1.5">
          {GALLERY_CATEGORIES.map((cat) => {
            const active = cat === category;
            return (
              <button
                key={cat}
                role="tab"
                type="button"
                aria-selected={active}
                onClick={() => {
                  setCategory(cat);
                  setLightboxIdx(null);
                }}
                className={`inline-flex min-h-8 cursor-pointer items-center rounded-full border px-3.5 font-mono text-[12px] transition-all duration-150 active:scale-95 ${
                  active
                    ? "border-[var(--hairline-strong)] bg-[var(--accent-soft)] text-[var(--strong)]"
                    : "border-[var(--hairline)] bg-[var(--surface)] text-[var(--muted)] hover:border-[var(--hairline-strong)] hover:text-[var(--strong)]"
                }`}
              >
                {cat}
              </button>
            );
          })}
        </div>

        <div className="inline-flex items-center gap-0.5 rounded-full border border-[var(--hairline)] bg-[var(--surface)] p-1 font-mono text-[12px]">
          <button
            type="button"
            onClick={() => setLayout("grid")}
            aria-pressed={layout === "grid"}
            className={`inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-full px-3 transition-all duration-150 active:scale-95 ${
              layout === "grid"
                ? "bg-[var(--accent-soft)] text-[var(--strong)]"
                : "text-[var(--muted)] hover:text-[var(--strong)]"
            }`}
          >
            <LayoutGrid size={13} />
            <span>Grid</span>
          </button>
          <button
            type="button"
            onClick={() => setLayout("large")}
            aria-pressed={layout === "large"}
            className={`inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-full px-3 transition-all duration-150 active:scale-95 ${
              layout === "large"
                ? "bg-[var(--accent-soft)] text-[var(--strong)]"
                : "text-[var(--muted)] hover:text-[var(--strong)]"
            }`}
          >
            <Rows3 size={13} />
            <span>Large</span>
          </button>
        </div>
      </div>

      {/* Screenshots — no highlight chips */}
      <div
        className={
          layout === "grid" ? "grid grid-cols-1 gap-8 md:grid-cols-2" : "grid grid-cols-1 gap-10"
        }
      >
        {filtered.map((item, idx) => (
          <figure key={item.id} className="space-y-3">
            <button
              type="button"
              onClick={() => setLightboxIdx(idx)}
              className="block w-full cursor-zoom-in overflow-hidden rounded-xl border border-[var(--hairline)] bg-[var(--surface)] transition-colors hover:border-[var(--hairline-strong)]"
              aria-label={`Open full view of ${item.title}`}
            >
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img
                src={themedScreenshotSrc(item.file, theme)}
                alt={item.title}
                width={item.width}
                height={item.height}
                loading="lazy"
                className="block h-auto w-full"
              />
            </button>
            <figcaption className="space-y-1">
              <div className="text-[15px] font-medium text-[var(--strong)]">{item.title}</div>
              <p className="text-[14px] leading-[1.55] text-[var(--muted)]">{item.caption}</p>
            </figcaption>
          </figure>
        ))}
      </div>

      <ImageLightbox
        items={filtered}
        index={lightboxIdx}
        onClose={() => setLightboxIdx(null)}
        onChangeIndex={setLightboxIdx}
      />
    </div>
  );
}
