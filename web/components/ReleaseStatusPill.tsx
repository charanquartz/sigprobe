"use client";

import { useEffect, useRef, useState } from "react";
import { ArrowUpRight, Check, ChevronDown, Copy, Download } from "lucide-react";
import { SITE } from "@/lib/sigprobe-data";

const INSTALL_ONE_LINER = `curl -LO ${SITE.debUrl} && sudo apt install ./sigprobe_${SITE.version}_amd64.deb`;

export default function ReleaseStatusPill() {
  const [open, setOpen] = useState(false);
  const [openUp, setOpenUp] = useState(false);
  const [copied, setCopied] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (ev: PointerEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(ev.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const copyInstall = async () => {
    try {
      await navigator.clipboard.writeText(INSTALL_ONE_LINER);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      // ignore clipboard errors
    }
  };

  return (
    <div ref={wrapRef} className="relative inline-block">
      <button
        type="button"
        onClick={() => {
          setOpen((prev) => {
            const next = !prev;
            if (next && wrapRef.current) {
              const rect = wrapRef.current.getBoundingClientRect();
              setOpenUp(rect.bottom + 270 > window.innerHeight && rect.top > 270);
            }
            return next;
          });
        }}
        aria-expanded={open}
        aria-haspopup="dialog"
        className="group inline-flex cursor-pointer items-center gap-2 rounded-full border px-3 py-1.5 font-mono text-[12px] text-[var(--link)] backdrop-blur-md transition-all duration-150 hover:brightness-110 active:scale-[0.98]"
        style={{
          backgroundColor: "var(--status-ok-bg)",
          borderColor: open ? "var(--hairline-strong)" : "var(--status-ok-border)",
        }}
      >
        <span aria-hidden="true" className="relative flex h-2 w-2 items-center justify-center">
          <span
            className="animate-status-radar absolute inset-0 rounded-full"
            style={{ backgroundColor: "var(--status-ok)" }}
          />
          <span
            className="relative h-1.5 w-1.5 rounded-full"
            style={{
              backgroundColor: "var(--status-ok)",
              boxShadow: "0 0 8px var(--status-ok-glow)",
            }}
          />
        </span>
        <span>{SITE.tag} · Linux x86_64 · MIT</span>
        <ChevronDown
          size={12}
          strokeWidth={1.8}
          className={`text-[var(--muted)] transition-transform duration-200 group-hover:text-[var(--strong)] ${
            open ? "rotate-180 text-[var(--strong)]" : ""
          }`}
        />
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="SigProbe release downloads"
          style={{ boxShadow: "var(--shadow-popover)" }}
          className={`animate-popover-in absolute left-0 z-50 w-[min(21rem,calc(100vw-2rem))] rounded-xl border border-[var(--hairline-strong)] bg-[var(--surface-elevated)] p-3 font-mono text-[12px] text-[var(--body)] backdrop-blur-xl ${
            openUp ? "bottom-[calc(100%+8px)]" : "top-[calc(100%+8px)]"
          }`}
        >
          <div className="mb-2 flex items-center justify-between border-b border-[var(--hairline)] pb-2">
            <span className="font-medium text-[var(--strong)]">Release Downloads</span>
            <span style={{ color: "var(--status-ok)" }}>{SITE.tag}</span>
          </div>

          <div className="space-y-1">
            {[
              { label: `sigprobe_${SITE.version}_amd64.deb`, sub: "Ubuntu / Debian", href: SITE.debUrl },
              {
                label: `sigprobe-${SITE.version}-linux-x86_64.tar.gz`,
                sub: "Portable bundle",
                href: SITE.tarUrl,
              },
              { label: "SHA256SUMS.txt", sub: "Checksums", href: SITE.checksumsUrl },
            ].map((asset) => (
              <a
                key={asset.label}
                href={asset.href}
                target="_blank"
                rel="noreferrer noopener"
                className="flex items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-[var(--link)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--strong)]"
              >
                <span className="min-w-0 truncate">
                  <span className="block truncate">{asset.label}</span>
                  <span className="font-sans text-[12px] text-[var(--muted)]">{asset.sub}</span>
                </span>
                <Download size={13} className="shrink-0 text-[var(--muted)]" />
              </a>
            ))}
          </div>

          <div className="mt-2.5 flex items-center justify-between gap-2 border-t border-[var(--hairline)] pt-2">
            <button
              type="button"
              onClick={copyInstall}
              className="inline-flex min-h-8 cursor-pointer items-center gap-1.5 text-[12px] text-[var(--body)] hover:text-[var(--strong)]"
            >
              {copied ? (
                <>
                  <Check size={12} style={{ color: "var(--status-ok)" }} />
                  <span style={{ color: "var(--status-ok)" }}>Copied install</span>
                </>
              ) : (
                <>
                  <Copy size={12} />
                  <span>Copy .deb install</span>
                </>
              )}
            </button>
            <a
              href={SITE.releases}
              target="_blank"
              rel="noreferrer noopener"
              className="inline-flex items-center gap-1 text-[12px] text-[var(--muted)] hover:text-[var(--strong)]"
            >
              <span>Notes</span>
              <ArrowUpRight size={12} />
            </a>
          </div>
        </div>
      )}
    </div>
  );
}
