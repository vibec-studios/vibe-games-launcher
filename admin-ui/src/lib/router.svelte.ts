// Kleiner History-Router für die SPA unter /admin/.

import { confirmDialog } from "./confirm.svelte";

/** Basis ohne abschließenden Schrägstrich, z. B. „/admin“. */
export const BASE = import.meta.env.BASE_URL.replace(/\/+$/, "");

export function href(path: string): string {
  if (!path.startsWith("/")) path = "/" + path;
  return BASE + (path === "/" ? "/" : path);
}

function currentPath(): string {
  let p = window.location.pathname;
  if (p.startsWith(BASE)) p = p.slice(BASE.length);
  if (!p.startsWith("/")) p = "/" + p;
  if (p.length > 1) p = p.replace(/\/+$/, "");
  return p;
}

type Guard = () => boolean;

class Router {
  /** Pfad relativ zur Basis, z. B. „/games/salzwind/versions“. */
  path = $state(currentPath());
  search = $state(window.location.search);
  private guard: Guard | null = null;

  constructor() {
    window.addEventListener("popstate", () => {
      this.path = currentPath();
      this.search = window.location.search;
    });
    window.addEventListener("beforeunload", (e) => {
      if (this.guard?.()) e.preventDefault();
    });
  }

  get query(): URLSearchParams {
    return new URLSearchParams(this.search);
  }

  /** Registriert eine Prüfung auf ungespeicherte Änderungen. Gibt eine Aufräumfunktion zurück. */
  setGuard(guard: Guard): () => void {
    this.guard = guard;
    return () => {
      if (this.guard === guard) this.guard = null;
    };
  }

  async navigate(to: string, opts: { replace?: boolean; force?: boolean } = {}): Promise<void> {
    const url = new URL(to.startsWith(BASE) ? to : href(to), window.location.origin);
    if (url.pathname + url.search === window.location.pathname + window.location.search) return;
    if (!opts.force && this.guard?.()) {
      const ok = await confirmDialog({
        title: "Änderungen verwerfen?",
        message: "Du hast ungespeicherte Änderungen. Wenn du die Seite verlässt, gehen sie verloren.",
        confirmLabel: "Verwerfen",
        danger: true,
      });
      if (!ok) return;
      this.guard = null;
    }
    if (opts.replace) window.history.replaceState(null, "", url.pathname + url.search);
    else window.history.pushState(null, "", url.pathname + url.search);
    this.path = currentPath();
    this.search = url.search;
    if (!opts.replace) window.scrollTo(0, 0);
  }

  /** Fängt Klicks auf interne Links ab (SPA-Navigation). */
  interceptLinks(root: Document): void {
    root.addEventListener("click", (e) => {
      if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      const a = (e.target as Element | null)?.closest?.("a[href]") as HTMLAnchorElement | null;
      if (!a || a.target || a.hasAttribute("download") || a.origin !== window.location.origin) return;
      if (!a.pathname.startsWith(BASE + "/") && a.pathname !== BASE) return;
      if (a.pathname.startsWith(BASE + "/api/")) return;
      e.preventDefault();
      void this.navigate(a.pathname + a.search);
    });
  }
}

export const router = new Router();

/** Prüft ein Muster wie „/games/:id/:tab?“ gegen einen Pfad. */
export function match(pattern: string, path: string): Record<string, string> | null {
  const pp = pattern.split("/").filter(Boolean);
  const sp = path.split("/").filter(Boolean);
  const params: Record<string, string> = {};
  let i = 0;
  for (; i < pp.length; i++) {
    const seg = pp[i];
    const optional = seg.endsWith("?");
    const value = sp[i];
    if (seg.startsWith(":")) {
      const name = seg.slice(1).replace(/\?$/, "");
      if (value === undefined) {
        if (optional) continue;
        return null;
      }
      params[name] = decodeURIComponent(value);
    } else if (seg !== value) {
      return null;
    }
  }
  if (sp.length > pp.length) return null;
  return params;
}
