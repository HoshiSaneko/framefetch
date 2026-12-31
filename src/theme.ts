import { useLayoutEffect, useState } from "react";

export type Theme = "system" | "light" | "dark";
const KEY = "framefetch.theme";
function saved(): Theme {
  try { const value = localStorage.getItem(KEY); return value === "light" || value === "dark" ? value : "system"; } catch { return "system"; }
}

export function useTheme() {
  const [theme, setTheme] = useState<Theme>(saved);
  useLayoutEffect(() => {
    const dark = window.matchMedia?.("(prefers-color-scheme: dark)");
    const apply = () => { document.documentElement.dataset.theme = theme === "system" ? dark?.matches ? "dark" : "light" : theme; };
    apply();
    try { localStorage.setItem(KEY, theme); } catch { /* The choice still holds until the app closes. */ }
    dark?.addEventListener("change", apply);
    return () => dark?.removeEventListener("change", apply);
  }, [theme]);
  return [theme, setTheme] as const;
}
