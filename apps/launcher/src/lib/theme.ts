// Hell/Dunkel: folgt dem System oder der Wahl in den Einstellungen.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauri, type Theme } from "./api";

const media = typeof window !== "undefined" ? window.matchMedia("(prefers-color-scheme: dark)") : null;

export function resolveTheme(theme: Theme, systemDark: boolean): "light" | "dark" {
  if (theme === "system") return systemDark ? "dark" : "light";
  return theme;
}

let current: Theme = "system";

function apply() {
  const resolved = resolveTheme(current, media?.matches ?? false);
  document.documentElement.dataset.theme = resolved;
  document.documentElement.style.colorScheme = resolved;
}

export function applyTheme(theme: Theme) {
  current = theme;
  apply();
  if (isTauri) {
    // Native Titelleiste passend einfärben (Windows/macOS).
    getCurrentWindow()
      .setTheme(theme === "system" ? null : theme)
      .catch(() => {});
  }
}

media?.addEventListener("change", apply);
