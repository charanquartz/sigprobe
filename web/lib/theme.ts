export type ThemeMode = "dark" | "light" | "green";

export const THEME_ORDER: ThemeMode[] = ["dark", "light", "green"];

export const THEME_LABEL: Record<ThemeMode, string> = {
  dark: "Dark",
  light: "Light",
  green: "Green",
};

export const THEME_CHROME_COLOR: Record<ThemeMode, string> = {
  dark: "#0a0a0a",
  light: "#f2f1ee",
  green: "#090b0a",
};

export function isThemeMode(value: string | undefined | null): value is ThemeMode {
  return value === "dark" || value === "light" || value === "green";
}

export function syncThemeColorMeta(theme: ThemeMode): void {
  const color = THEME_CHROME_COLOR[theme];
  document.documentElement.style.backgroundColor = color;
  document.querySelectorAll('meta[data-sp-theme="true"]').forEach((el) => el.remove());
  const m = document.createElement("meta");
  m.name = "theme-color";
  m.setAttribute("data-sp-theme", "true");
  m.content = color;
  document.head.appendChild(m);
}
