// Status eines Spiels für Kachel und Hauptaktion.
import type { Job, LibraryGame, Phase, SourceInfo } from "./api";
import { percent } from "./format";

export type PrimaryAction =
  | "install"
  | "update"
  | "play"
  | "running"
  | "queued"
  | "downloading"
  | "paused"
  | "failed"
  | "unsupported"
  | "login"
  | "unavailable";

/** Verlangt die Source für Downloads eine Anmeldung, die (noch) fehlt? */
export function loginMissing(src: SourceInfo | null | undefined): boolean {
  if (!src || src.auth.mode === "none" || src.auth.required === "none") return false;
  return src.auth.mode === "account" ? !src.account : !src.hasKey;
}

/**
 * Hauptaktion eines Spiels. `needsLogin` (siehe {@link loginMissing}) macht aus „Installieren“ ein „Anmelden“,
 * weil der Download sonst mit `401` scheitern würde.
 */
export function primaryAction(g: LibraryGame, job: Job | null | undefined, needsLogin = false): PrimaryAction {
  if (job) {
    switch (job.state) {
      case "running":
        return "downloading";
      case "queued":
        return "queued";
      case "paused":
        return "paused";
      case "failed":
        return "failed";
    }
  }
  if (g.running) return "running";
  if (g.installedVersion) return g.updateAvailable ? "update" : "play";
  if (g.needsAuth) return "login";
  if (!g.listed) return "unavailable";
  if (!g.supported) return "unsupported";
  if (needsLogin) return "login";
  return "install";
}

export const PHASE_LABEL: Record<Phase, string> = {
  preparing: "Wird vorbereitet",
  verifying: "Dateien werden geprüft",
  downloading: "Wird heruntergeladen",
  installing: "Wird installiert",
};

export type Tone = "muted" | "accent" | "warning" | "danger" | "success";

export interface TileStatus {
  text: string;
  tone: Tone;
  /** Fortschritt in Prozent, falls ein Job läuft/pausiert ist. */
  progress?: number;
}

export function tileStatus(g: LibraryGame, job: Job | null | undefined, needsLogin = false): TileStatus | null {
  const a = primaryAction(g, job, needsLogin);
  const p = job ? percent(job.progress.done, job.progress.total) : undefined;
  switch (a) {
    case "downloading":
      return { text: `${PHASE_LABEL[job!.phase]} · ${Math.floor(p ?? 0)} %`, tone: "accent", progress: p };
    case "queued":
      return { text: "In der Warteschlange", tone: "muted", progress: p };
    case "paused":
      return { text: `Pausiert · ${Math.floor(p ?? 0)} %`, tone: "warning", progress: p };
    case "failed":
      return { text: "Fehler beim Download", tone: "danger" };
    case "running":
      return { text: "Läuft", tone: "success" };
    case "update":
      return { text: "Update verfügbar", tone: "accent" };
    case "play":
      return { text: "Installiert", tone: "muted" };
    case "login":
      return { text: "Anmeldung nötig", tone: "warning" };
    case "unsupported":
      return { text: "Nicht für dein System", tone: "muted" };
    case "unavailable":
      return { text: "Nicht mehr im Katalog", tone: "muted" };
    default:
      return null;
  }
}
