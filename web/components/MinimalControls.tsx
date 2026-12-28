"use client";

import { useCallback, useEffect, useState } from "react";
import { Leaf, Moon, RotateCcw, Search, Sun } from "lucide-react";
import {
  THEME_LABEL,
  THEME_ORDER,
  isThemeMode,
  syncThemeColorMeta,
  type ThemeMode,
} from "@/lib/theme";
import { RIPPLE_EVENT } from "@/components/BrailleChipBackdrop";
import CommandSearch from "@/components/ui/CommandSearch";

export function useSiteControls(enableShortcuts = true) {
  const [theme, setTheme] = useState<ThemeMode>("dark");
  const [searchOpen, setSearchOpen] = useState(false);

  useEffect(() => {
    const root = document.documentElement;
    const sync = () => {
      const t = root.dataset.theme;
      if (isThemeMode(t)) {
        setTheme(t);
        syncThemeColorMeta(t);
      } else {
        setTheme("dark");
        syncThemeColorMeta("dark");
      }
    };
    sync();
    const obs = new MutationObserver(sync);
    obs.observe(root, { attributes: true, attributeFilter: ["data-theme"] });
    return () => obs.disconnect();
  }, []);

  const cycleTheme = useCallback(() => {
    const root = document.documentElement;
    const current = isThemeMode(root.dataset.theme) ? root.dataset.theme : theme;
    const next = THEME_ORDER[(THEME_ORDER.indexOf(current) + 1) % THEME_ORDER.length];
    root.dataset.theme = next;
    syncThemeColorMeta(next);
    try {
      localStorage.setItem("theme", next);
    } catch {
      // ignore storage errors
    }
    setTheme(next);
  }, [theme]);

  const setThemeDirect = useCallback((next: ThemeMode) => {
    const root = document.documentElement;
    root.dataset.theme = next;
    syncThemeColorMeta(next);
    try {
      localStorage.setItem("theme", next);
    } catch {
      // ignore storage errors
    }
    setTheme(next);
  }, []);

  const triggerRipple = useCallback(() => {
    window.dispatchEvent(new CustomEvent(RIPPLE_EVENT));
  }, []);

  useEffect(() => {
    if (!enableShortcuts) return;
    const onKeyDown = (ev: KeyboardEvent) => {
      if ((ev.metaKey || ev.ctrlKey) && ev.key.toLowerCase() === "k") {
        ev.preventDefault();
        setSearchOpen((prev) => !prev);
        return;
      }
      if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
      const t = ev.target as HTMLElement | null;
      if (
        t &&
        (t.tagName === "INPUT" ||
          t.tagName === "TEXTAREA" ||
          t.tagName === "SELECT" ||
          t.isContentEditable)
      ) {
        return;
      }
      if (ev.key === "/") {
        ev.preventDefault();
        setSearchOpen(true);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [enableShortcuts]);

  return { theme, cycleTheme, setThemeDirect, triggerRipple, searchOpen, setSearchOpen };
}

/** Exact portfolio frosted pill controls (`Search | Dark/Light/Green | Ripple`). */
export default function MinimalControls({
  showRipple = false,
  enableShortcuts = true,
}: {
  showRipple?: boolean;
  enableShortcuts?: boolean;
}) {
  const { theme, cycleTheme, triggerRipple, searchOpen, setSearchOpen } =
    useSiteControls(enableShortcuts);

  const nextTheme = THEME_ORDER[(THEME_ORDER.indexOf(theme) + 1) % THEME_ORDER.length];

  return (
    <>
      <nav
        aria-label="Search and theme controls"
        className="inline-flex shrink-0 items-center gap-0.5 rounded-full border border-[var(--hairline)] bg-[var(--surface)] p-1 font-mono text-[12px] text-[var(--strong)] backdrop-blur-md"
      >
        <button
          type="button"
          onClick={() => setSearchOpen(true)}
          aria-label="Search docs and MCP tools (Ctrl+K)"
          title="Search (/ or Ctrl+K)"
          className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-full px-3 text-[var(--strong)] transition-all duration-150 hover:bg-[var(--surface-hover)] active:scale-95"
        >
          <Search size={13} strokeWidth={1.75} />
          <span className="hidden sm:inline">Search</span>
        </button>

        <span aria-hidden="true" className="mx-0.5 h-3.5 w-px bg-[var(--hairline)]" />

        <button
          type="button"
          onClick={cycleTheme}
          aria-label={`Theme: ${THEME_LABEL[theme]}. Switch to ${THEME_LABEL[nextTheme]}`}
          title={`Theme: ${THEME_LABEL[theme]} — click for ${THEME_LABEL[nextTheme]}`}
          className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-full px-3 text-[var(--strong)] transition-all duration-150 hover:bg-[var(--surface-hover)] active:scale-95"
        >
          {theme === "light" ? (
            <Sun size={13} strokeWidth={1.75} />
          ) : theme === "green" ? (
            <Leaf size={13} strokeWidth={1.75} className="text-[var(--accent)]" />
          ) : (
            <Moon size={13} strokeWidth={1.75} />
          )}
          <span className="hidden sm:inline">{THEME_LABEL[theme]}</span>
        </button>

        {showRipple && (
          <>
            <span aria-hidden="true" className="mx-0.5 h-3.5 w-px bg-[var(--hairline)]" />
            <button
              type="button"
              onClick={triggerRipple}
              aria-label="Pulse Braille chip animation"
              title="Pulse chip animation"
              className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-[var(--strong)] transition-all duration-150 hover:bg-[var(--surface-hover)] active:scale-95"
            >
              <RotateCcw size={13} strokeWidth={1.75} />
            </button>
          </>
        )}
      </nav>

      <CommandSearch open={searchOpen} onClose={() => setSearchOpen(false)} />
    </>
  );
}
