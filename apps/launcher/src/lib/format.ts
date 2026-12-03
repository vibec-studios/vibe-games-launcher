// Formatierung für die Oberfläche (deutsch).

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** Bytes in lesbarer Form (Basis 1000, wie im Rust-Kern), z. B. „1,5 GB“. */
export function formatBytes(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n) || n < 0) return "–";
  let v = n;
  let i = 0;
  while (v >= 1000 && i < UNITS.length - 1) {
    v /= 1000;
    i++;
  }
  if (i === 0) return `${Math.round(v)} B`;
  const digits = v >= 100 ? 0 : 1;
  return `${v.toLocaleString("de-DE", { minimumFractionDigits: digits, maximumFractionDigits: digits })} ${UNITS[i]}`;
}

export function formatSpeed(bytesPerSec: number): string {
  if (!bytesPerSec || bytesPerSec <= 0) return "–";
  return `${formatBytes(bytesPerSec)}/s`;
}

/** Restzeit, z. B. „45 Sek.“, „3 Min.“, „1 Std. 5 Min.“. */
export function formatEta(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs) || secs < 0) return "–";
  if (secs < 60) return `${Math.max(1, Math.round(secs))} Sek.`;
  const mins = Math.round(secs / 60);
  if (mins < 60) return `${mins} Min.`;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  return m === 0 ? `${h} Std.` : `${h} Std. ${m} Min.`;
}

export function percent(done: number, total: number): number {
  if (!total || total <= 0) return 0;
  return Math.max(0, Math.min(100, (done / total) * 100));
}

/** Datum, z. B. „3. Dezember 2026“. */
export function formatDate(iso: string | null | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleDateString("de-DE", { day: "numeric", month: "long", year: "numeric" });
}

export function formatPlaytime(secs: number): string {
  if (!secs || secs < 60) return secs > 0 ? "unter 1 Min." : "noch nicht gespielt";
  const mins = Math.round(secs / 60);
  if (mins < 60) return `${mins} Min.`;
  const h = secs / 3600;
  return `${h.toLocaleString("de-DE", { maximumFractionDigits: h < 10 ? 1 : 0 })} Std.`;
}

const PLATFORM_LABELS: Record<string, string> = {
  "windows-x86_64": "Windows (x64)",
  "windows-aarch64": "Windows (ARM64)",
  "linux-x86_64": "Linux (x64)",
  "linux-aarch64": "Linux (ARM64)",
  "macos-x86_64": "macOS (Intel)",
  "macos-aarch64": "macOS (Apple Silicon)",
  "macos-universal": "macOS (Universal)",
  any: "Alle Plattformen",
};

export function platformLabel(id: string): string {
  return PLATFORM_LABELS[id] ?? id;
}
