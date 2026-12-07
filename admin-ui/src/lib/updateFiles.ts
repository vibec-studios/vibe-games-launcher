// Dateien für ein Update einsammeln (Auswahl, Ordner, Drag & Drop) und ihren Zielpfad bestimmen.

export interface PickedFile {
  file: File;
  /** Pfad wie ausgewählt; bei Ordnern mit Ordnername */
  path: string;
}

const JUNK = /(^|\/)(\.DS_Store|Thumbs\.db|desktop\.ini|__MACOSX\/.*)$/i;

export function fromInput(list: FileList): PickedFile[] {
  return [...list].map((file) => ({ file, path: file.webkitRelativePath || file.name })).filter((p) => !JUNK.test(p.path));
}

/** Liest abgelegte Dateien und Ordner (rekursiv). */
export async function fromDrop(data: DataTransfer): Promise<PickedFile[]> {
  // Einträge sofort holen – nach dem ersten `await` ist die Liste leer.
  const entries = [...data.items].map((i) => i.webkitGetAsEntry()).filter((e) => e !== null);
  if (entries.length === 0) return fromInput(data.files);
  const out: PickedFile[] = [];
  const walk = async (entry: FileSystemEntry): Promise<void> => {
    const path = entry.fullPath.replace(/^\//, "");
    if (entry.isFile) {
      const file = await new Promise<File>((res, rej) => (entry as FileSystemFileEntry).file(res, rej));
      if (!JUNK.test(path)) out.push({ file, path });
      return;
    }
    const reader = (entry as FileSystemDirectoryEntry).createReader();
    for (;;) {
      // liefert höchstens 100 Einträge pro Aufruf
      const batch = await new Promise<FileSystemEntry[]>((res, rej) => reader.readEntries(res, rej));
      if (batch.length === 0) break;
      for (const e of batch) await walk(e);
    }
  };
  for (const e of entries) await walk(e);
  return out;
}

function stripRoot(paths: string[]): string[] | null {
  const cut = paths[0]?.indexOf("/") ?? -1;
  if (cut < 0) return null;
  const root = paths[0].slice(0, cut + 1);
  return paths.every((p) => p.startsWith(root)) ? paths.map((p) => p.slice(root.length)) : null;
}

/**
 * Zielpfade im Spielordner. Ohne `base` (ganzes Spiel) fällt der gemeinsame Ordner weg. Mit `base` (nur
 * geänderte Dateien) wird so lange gekürzt, bis etwas zur Vorversion passt; einzelne Dateien landen dort,
 * wo eine gleichnamige liegt, sofern das eindeutig ist.
 */
export function targetPaths(picked: PickedFile[], base: string[] | null): string[] {
  const original = picked.map((p) => p.path);
  if (!base) {
    let paths = original;
    for (let next = stripRoot(paths); next; next = stripRoot(paths)) paths = next;
    return paths;
  }
  const known = new Set(base.map((p) => p.toLowerCase()));
  for (let paths: string[] | null = original; paths; paths = stripRoot(paths)) {
    if (paths.some((p) => known.has(p.toLowerCase()))) return paths.map((p) => place(p, base, known));
  }
  return original.map((p) => place(p, base, known));
}

function place(path: string, base: string[], known: Set<string>): string {
  if (known.has(path.toLowerCase()) || path.includes("/")) return path;
  const same = base.filter((b) => b.split("/").pop()!.toLowerCase() === path.toLowerCase());
  return same.length === 1 ? same[0] : path;
}

/** Nächste Versionsnummer: `0.17.0` → `0.17.1`, `1.0.0-beta.2` → `1.0.0-beta.3`. */
export function nextVersion(current: string | undefined, existing: string[]): string {
  if (!current) return "1.0.0";
  let v = current;
  do {
    const m = /^(.*?)(\d+)$/.exec(v);
    if (!m) return "";
    v = m[1] + (Number(m[2]) + 1);
  } while (existing.includes(v));
  return v;
}
