// Hell/Dunkel: System-Standard oder manuell (gespeichert in localStorage).

export type ThemeChoice = "system" | "light" | "dark";

const KEY = "vibe-admin-theme";

function load(): ThemeChoice {
  try {
    const v = localStorage.getItem(KEY);
    if (v === "light" || v === "dark" || v === "system") return v;
  } catch {
    /* localStorage nicht verfügbar */
  }
  return "system";
}

export const theme = $state<{ choice: ThemeChoice }>({ choice: load() });

export function applyTheme(): void {
  const root = document.documentElement;
  if (theme.choice === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", theme.choice);
}

export function setTheme(choice: ThemeChoice): void {
  theme.choice = choice;
  try {
    localStorage.setItem(KEY, choice);
  } catch {
    /* ignorieren */
  }
  applyTheme();
}

export function cycleTheme(): void {
  const order: ThemeChoice[] = ["system", "light", "dark"];
  setTheme(order[(order.indexOf(theme.choice) + 1) % order.length]);
}
