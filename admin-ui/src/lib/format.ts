// Formatierung von Zahlen, Größen und Datumsangaben (Deutsch).

const LOCALE = "de-DE";

const intFormat = new Intl.NumberFormat(LOCALE);
const oneDecimal = new Intl.NumberFormat(LOCALE, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const percentFormat = new Intl.NumberFormat(LOCALE, { style: "percent", maximumFractionDigits: 0 });

export function formatNumber(n: number | null | undefined): string {
  if (n === null || n === undefined || Number.isNaN(n)) return "–";
  return intFormat.format(n);
}

const UNITS = ["Bytes", "KB", "MB", "GB", "TB"];

/** Größe in Bytes, z. B. „114,2 MB“ (Basis 1024, wie im Windows-Explorer). */
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || Number.isNaN(bytes)) return "–";
  if (bytes < 1024) return `${intFormat.format(bytes)} ${bytes === 1 ? "Byte" : "Bytes"}`;
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${oneDecimal.format(value)} ${UNITS[unit]}`;
}

export function formatPercent(fraction: number | null | undefined): string {
  if (fraction === null || fraction === undefined) return "–";
  return percentFormat.format(Math.max(0, Math.min(1, fraction)));
}

const dateTimeFormat = new Intl.DateTimeFormat(LOCALE, {
  day: "numeric",
  month: "short",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});
const dateFormat = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "short", year: "numeric" });
const relativeFormat = new Intl.RelativeTimeFormat(LOCALE, { numeric: "auto", style: "long" });

function parse(value: string | null | undefined): Date | null {
  if (!value) return null;
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? null : d;
}

/** „3. Dez. 2026, 14:30“ */
export function formatDateTime(value: string | null | undefined): string {
  const d = parse(value);
  return d ? dateTimeFormat.format(d) : "–";
}

/** „3. Dez. 2026“ */
export function formatDate(value: string | null | undefined): string {
  const d = parse(value);
  return d ? dateFormat.format(d) : "–";
}

/** „vor 5 Minuten“, „gestern“ … */
export function formatRelative(value: string | null | undefined, now: number = Date.now()): string {
  const d = parse(value);
  if (!d) return "–";
  const diff = (d.getTime() - now) / 1000;
  const abs = Math.abs(diff);
  if (abs < 45) return "gerade eben";
  const steps: [number, Intl.RelativeTimeFormatUnit][] = [
    [60, "second"],
    [60, "minute"],
    [24, "hour"],
    [7, "day"],
    [4.345, "week"],
    [12, "month"],
    [Number.POSITIVE_INFINITY, "year"],
  ];
  let amount = diff;
  for (const [size, unit] of steps) {
    if (Math.abs(amount) < size) return relativeFormat.format(Math.round(amount), unit);
    amount /= size;
  }
  return dateTimeFormat.format(d);
}

/** Wandelt RFC-3339 in den Wert eines `<input type="datetime-local">` (lokale Zeit). */
export function toDateTimeLocal(value: string | null | undefined): string {
  const d = parse(value);
  if (!d) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Wandelt einen `datetime-local`-Wert in RFC 3339 (UTC). */
export function fromDateTimeLocal(value: string): string | null {
  if (!value) return null;
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? null : d.toISOString().replace(/\.\d{3}Z$/, "Z");
}

/** Wandelt einen `date`-Wert (JJJJ-MM-TT) in RFC 3339 am Ende des Tages (lokal). */
export function endOfDayIso(value: string): string | null {
  if (!value) return null;
  const d = new Date(`${value}T23:59:59`);
  return Number.isNaN(d.getTime()) ? null : d.toISOString().replace(/\.\d{3}Z$/, "Z");
}

export function shortHash(sha: string | null | undefined, len = 10): string {
  if (!sha) return "–";
  return sha.length > len ? sha.slice(0, len) + "…" : sha;
}

export function plural(n: number, one: string, many: string): string {
  return `${formatNumber(n)} ${n === 1 ? one : many}`;
}

/** Vorschlag für eine Spiel-ID aus einem Titel. */
export function slugify(title: string): string {
  const map: Record<string, string> = { ä: "ae", ö: "oe", ü: "ue", ß: "ss" };
  return title
    .toLowerCase()
    .replace(/[äöüß]/g, (c) => map[c] ?? c)
    .normalize("NFKD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^[^a-z0-9]+/, "")
    .replace(/[-._]+$/, "")
    .slice(0, 64);
}

export const ID_PATTERN = /^[a-z0-9][a-z0-9._-]{0,63}$/;
export const VERSION_PATTERN = /^[A-Za-z0-9][A-Za-z0-9._+-]{0,63}$/;
export const REPO_PATTERN = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/;

export function isHttpUrl(value: string): boolean {
  try {
    const u = new URL(value);
    return u.protocol === "https:" || u.protocol === "http:";
  } catch {
    return false;
  }
}

export function basename(path: string): string {
  const i = path.lastIndexOf("/");
  return i >= 0 ? path.slice(i + 1) : path;
}

/** Normalisiert Repo-Eingaben wie „https://github.com/owner/name“ zu „owner/name“. */
export function normalizeRepo(input: string): string {
  let v = input.trim();
  v = v.replace(/^https?:\/\/(www\.)?github\.com\//i, "").replace(/\.git$/i, "");
  v = v.replace(/\/+$/, "");
  const parts = v.split("/");
  return parts.length >= 2 ? `${parts[0]}/${parts[1]}` : v;
}

/** Restzeit grob, z. B. „noch 3 Min.“ */
export function formatEta(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "";
  if (seconds < 60) return `noch ${Math.max(1, Math.round(seconds))} s`;
  if (seconds < 3600) return `noch ${Math.round(seconds / 60)} Min.`;
  const h = Math.floor(seconds / 3600);
  const m = Math.round((seconds % 3600) / 60);
  return `noch ${h} Std.${m ? ` ${m} Min.` : ""}`;
}
