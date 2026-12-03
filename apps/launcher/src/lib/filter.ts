// Filter und Suche der Bibliothek.
import type { LibraryGame } from "./api";

export type LibraryFilter = "all" | "installed";

function norm(s: string): string {
  return s
    .toLocaleLowerCase("de-DE")
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "");
}

/** Filtert nach „Alle/Installiert“ und Suchbegriffen (Titel, Source, Tags; alle Wörter müssen passen). */
export function filterGames(games: LibraryGame[], filter: LibraryFilter, query: string): LibraryGame[] {
  const words = norm(query.trim()).split(/\s+/).filter(Boolean);
  return games.filter((g) => {
    if (filter === "installed" && !g.installedVersion && !g.job) return false;
    if (words.length === 0) return true;
    const hay = norm([g.title, g.sourceName, g.summary ?? "", ...g.tags].join(" "));
    return words.every((w) => hay.includes(w));
  });
}

/** Sortierung: laufende Downloads, dann installierte (zuletzt gespielt zuerst), dann alphabetisch. */
export function sortGames(games: LibraryGame[]): LibraryGame[] {
  const rank = (g: LibraryGame) => (g.job ? 0 : g.installedVersion ? 1 : 2);
  return [...games].sort((a, b) => {
    const r = rank(a) - rank(b);
    if (r !== 0) return r;
    if (a.lastPlayed !== b.lastPlayed) return (b.lastPlayed ?? "").localeCompare(a.lastPlayed ?? "");
    return a.title.localeCompare(b.title, "de-DE");
  });
}
