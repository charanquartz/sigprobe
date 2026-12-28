"use client";

import { useEffect, useRef } from "react";
import { createPortal } from "react-dom";
import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { themedScreenshotSrc, useActiveTheme } from "@/components/ui/useActiveTheme";
import type { ScreenshotItem } from "@/lib/sigprobe-data";

export default function ImageLightbox({
  items,
  index,
  onClose,
  onChangeIndex,
}: {
  items: ScreenshotItem[];
  index: number | null;
  onClose: () => void;
  onChangeIndex?: (nextIndex: number) => void;
}) {
  const theme = useActiveTheme();
  const touchStartX = useRef<number | null>(null);
  const isOpen = index !== null && index >= 0 && index < items.length;
  const active = isOpen ? items[index] : null;
  const canStep = isOpen && items.length > 1 && Boolean(onChangeIndex);

  useEffect(() => {
    if (!isOpen) return;
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";

    // Preload adjacent screenshots for instant stepping
    if (items.length > 1 && index !== null) {
      const preload = (src: string) => {
        const img = new window.Image();
        img.src = themedScreenshotSrc(src, theme);
      };
      preload(items[(index + 1) % items.length].file);
      preload(items[(index - 1 + items.length) % items.length].file);
    }

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      } else if (e.key === "ArrowLeft" && canStep && onChangeIndex && index !== null) {
        e.preventDefault();
        onChangeIndex((index - 1 + items.length) % items.length);
      } else if (e.key === "ArrowRight" && canStep && onChangeIndex && index !== null) {
        e.preventDefault();
        onChangeIndex((index + 1) % items.length);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => {
      document.body.style.overflow = prevOverflow;
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [isOpen, canStep, index, items, onClose, onChangeIndex, theme]);

  if (!isOpen || !active || typeof document === "undefined") return null;

  return createPortal(
    <div
      className="fixed inset-0 z-[120] flex items-center justify-center bg-black/90 p-3 backdrop-blur-sm sm:p-6"
      onClick={onClose}
      role="dialog"
      aria-modal="true"
      aria-label={active.title}
    >
      <div
        className="relative flex max-h-[94vh] w-full max-w-[min(94vw,1440px)] flex-col overflow-hidden rounded-xl border border-white/15 bg-[#0c0e12] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
        onTouchStart={(e) => {
          touchStartX.current = e.touches[0]?.clientX ?? null;
        }}
        onTouchEnd={(e) => {
          if (!canStep || !onChangeIndex || index === null || touchStartX.current === null) return;
          const endX = e.changedTouches[0]?.clientX ?? touchStartX.current;
          const dx = endX - touchStartX.current;
          touchStartX.current = null;
          if (Math.abs(dx) < 45) return;
          if (dx < 0) onChangeIndex((index + 1) % items.length);
          else onChangeIndex((index - 1 + items.length) % items.length);
        }}
      >
        {/* Top bar */}
        <div className="flex items-center justify-between gap-3 border-b border-white/10 px-4 py-3 text-[14px] text-white/90">
          <div className="flex min-w-0 items-center gap-3">
            <span className="truncate font-medium">{active.title}</span>
            {items.length > 1 && (
              <span className="shrink-0 font-mono text-[13px] tabular-nums text-white/60">
                {(index ?? 0) + 1} / {items.length}
              </span>
            )}
          </div>

          <div className="flex shrink-0 items-center gap-1.5">
            {canStep && onChangeIndex && index !== null && (
              <>
                <button
                  type="button"
                  onClick={() => onChangeIndex((index - 1 + items.length) % items.length)}
                  aria-label="Previous screenshot"
                  title="Previous (←)"
                  className="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-lg border border-white/15 text-white/85 transition-colors hover:bg-white/10 hover:text-white focus-visible:outline-white"
                >
                  <ChevronLeft size={17} />
                </button>
                <button
                  type="button"
                  onClick={() => onChangeIndex((index + 1) % items.length)}
                  aria-label="Next screenshot"
                  title="Next (→)"
                  className="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-lg border border-white/15 text-white/85 transition-colors hover:bg-white/10 hover:text-white focus-visible:outline-white"
                >
                  <ChevronRight size={17} />
                </button>
              </>
            )}
            <button
              type="button"
              onClick={onClose}
              aria-label="Close lightbox"
              title="Close (Esc)"
              className="inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-lg border border-white/15 text-white/85 transition-colors hover:bg-white/10 hover:text-white focus-visible:outline-white"
            >
              <X size={17} />
            </button>
          </div>
        </div>

        {/* Full-resolution image */}
        <div className="flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-[#090b0f] p-2 sm:p-4">
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img
            src={themedScreenshotSrc(active.file, theme)}
            alt={active.title}
            width={active.width}
            height={active.height}
            className="max-h-[76vh] w-auto max-w-full rounded-md object-contain"
          />
        </div>

        {/* Caption */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-white/10 px-4 py-3 text-[14px] text-white/75">
          <p className="max-w-4xl">{active.caption}</p>
          <span className="shrink-0 text-[13px] text-white/50">
            {canStep ? "Swipe or use arrow keys · Esc to close" : "Esc to close"}
          </span>
        </div>
      </div>
    </div>,
    document.body
  );
}
