"use client";

import { useEffect, useState } from "react";
import { isThemeMode, type ThemeMode } from "@/lib/theme";

/** Returns the live `data-theme` mode so product screenshots automatically match Light vs Dark/Green. */
export function useActiveTheme(): ThemeMode {
  const [theme, setTheme] = useState<ThemeMode>("dark");

  useEffect(() => {
    const root = document.documentElement;
    const sync = () => {
      const t = root.dataset.theme;
      setTheme(isThemeMode(t) ? t : "dark");
    };
    sync();
    const obs = new MutationObserver(sync);
    obs.observe(root, { attributes: true, attributeFilter: ["data-theme"] });
    return () => obs.disconnect();
  }, []);

  return theme;
}

export function themedScreenshotSrc(file: string, theme: ThemeMode): string {
  if (theme === "light") {
    return file.replace("/screenshots/", "/screenshots-light/");
  }
  return file;
}
