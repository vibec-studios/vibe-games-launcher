// Gestückelter Upload (POST /uploads → PUT ?offset= → complete) mit
// inkrementellem SHA-256 parallel zum Hochladen. Die Datei wird nie komplett
// in den Speicher geladen, sondern scheibchenweise per `file.slice` gelesen.

import { sha256 } from "@noble/hashes/sha2.js";
import { bytesToHex } from "@noble/hashes/utils.js";
import { api, ApiError, isAbort, type Upload } from "./api";

// ---------------------------------------------------------------------------
// SHA-256 (bevorzugt im Worker, sonst im Hauptthread)
// ---------------------------------------------------------------------------

interface Hasher {
  update(data: ArrayBuffer): Promise<void>;
  digest(): Promise<string>;
  dispose(): void;
}

class WorkerHasher implements Hasher {
  private worker: Worker;
  private nextId = 1;
  private pending = new Map<number, { resolve: (v: string | undefined) => void; reject: (e: Error) => void }>();

  constructor() {
    this.worker = new Worker(new URL("./sha256.worker.ts", import.meta.url), { type: "module" });
    this.worker.onmessage = (e: MessageEvent<{ id: number; ok: boolean; hex?: string; error?: string }>) => {
      const p = this.pending.get(e.data.id);
      if (!p) return;
      this.pending.delete(e.data.id);
      if (e.data.ok) p.resolve(e.data.hex);
      else p.reject(new Error(e.data.error ?? "SHA-256 fehlgeschlagen"));
    };
    this.worker.onerror = (e) => {
      const err = new Error("SHA-256-Worker fehlgeschlagen: " + e.message);
      for (const p of this.pending.values()) p.reject(err);
      this.pending.clear();
    };
  }

  private call(msg: { type: string; data?: ArrayBuffer }): Promise<string | undefined> {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      if (msg.data) this.worker.postMessage({ id, ...msg }, [msg.data]);
      else this.worker.postMessage({ id, ...msg });
    });
  }

  async update(data: ArrayBuffer): Promise<void> {
    await this.call({ type: "update", data });
  }

  async digest(): Promise<string> {
    return (await this.call({ type: "digest" })) ?? "";
  }

  dispose(): void {
    this.worker.terminate();
  }
}

class MainThreadHasher implements Hasher {
  private hash = sha256.create();

  async update(data: ArrayBuffer): Promise<void> {
    this.hash.update(new Uint8Array(data));
    // dem Browser Luft zum Zeichnen lassen
    await new Promise((r) => setTimeout(r, 0));
  }

  async digest(): Promise<string> {
    return bytesToHex(this.hash.digest());
  }

  dispose(): void {}
}

function createHasher(): Hasher {
  try {
    if (typeof Worker !== "undefined") return new WorkerHasher();
  } catch {
    /* Fallback */
  }
  return new MainThreadHasher();
}

/** SHA-256 einer Datei, scheibchenweise berechnet. */
export async function hashFile(file: Blob, onProgress?: (done: number) => void, sliceBytes = 16 * 1024 * 1024): Promise<string> {
  const hasher = createHasher();
  try {
    for (let offset = 0; offset < file.size; offset += sliceBytes) {
      const buf = await file.slice(offset, Math.min(offset + sliceBytes, file.size)).arrayBuffer();
      await hasher.update(buf);
      onProgress?.(Math.min(offset + sliceBytes, file.size));
    }
    return await hasher.digest();
  } finally {
    hasher.dispose();
  }
}

// ---------------------------------------------------------------------------
// Gestückelter Upload
// ---------------------------------------------------------------------------

export interface UploadProgress {
  /** vom Server bestätigte Bytes */
  uploaded: number;
  /** bereits gehashte Bytes */
  hashed: number;
  total: number;
  /** Bytes pro Sekunde (gleitend), 0 = unbekannt */
  rate: number;
  phase: "preparing" | "uploading" | "finishing" | "done";
}

const MAX_RETRIES = 3;

const sleep = (ms: number, signal?: AbortSignal) =>
  new Promise<void>((resolve, reject) => {
    const t = setTimeout(resolve, ms);
    signal?.addEventListener("abort", () => {
      clearTimeout(t);
      reject(new DOMException("Abgebrochen", "AbortError"));
    });
  });

export class ChunkedUpload {
  readonly file: File;
  readonly kind: "build" | "media";
  upload: Upload | null = null;

  private hasher: Hasher | null = null;
  private hashedUpTo = 0;
  private controller: AbortController | null = null;
  private readonly fallbackChunk: number;
  private readonly onProgress: (p: UploadProgress) => void;
  private rateSamples: { t: number; bytes: number }[] = [];
  private hashLock: Promise<void> = Promise.resolve();

  constructor(file: File, kind: "build" | "media", chunkBytes: number, onProgress: (p: UploadProgress) => void) {
    this.file = file;
    this.kind = kind;
    this.fallbackChunk = chunkBytes > 0 ? chunkBytes : 32 * 1024 * 1024;
    this.onProgress = onProgress;
  }

  /** Startet den Upload bzw. setzt ihn fort (fragt dann `received` beim Server ab). */
  async run(): Promise<Upload> {
    this.controller = new AbortController();
    const signal = this.controller.signal;
    this.hasher ??= createHasher();

    this.emit(this.upload?.received ?? 0, "preparing");
    if (!this.upload) {
      this.upload = await api.uploads.create(this.kind, this.file.name, this.file.size);
    } else {
      this.upload = await api.uploads.get(this.upload.id, signal);
    }
    if (this.upload.status === "complete") {
      this.emit(this.file.size, "done");
      return this.upload;
    }

    const chunk = Math.max(1, Math.min(this.upload.chunkBytes || this.fallbackChunk, this.fallbackChunk));
    let offset = this.upload.received;
    this.rateSamples = [{ t: performance.now(), bytes: offset }];

    while (offset < this.file.size) {
      if (signal.aborted) throw new DOMException("Abgebrochen", "AbortError");
      const end = Math.min(offset + chunk, this.file.size);
      const [, up] = await Promise.all([this.hashForward(end, chunk, signal), this.putChunk(offset, end, signal)]);
      this.upload = up;
      offset = up.received;
      this.emit(offset, "uploading");
    }

    await this.hashForward(this.file.size, chunk, signal);
    this.emit(this.file.size, "finishing");
    const hex = await this.hasher.digest();
    this.upload = await api.uploads.complete(this.upload.id, hex);
    this.upload.sha256 ??= hex;
    this.emit(this.file.size, "done");
    this.dispose();
    return this.upload;
  }

  /** Bricht laufende Anfragen ab; `run()` kann danach fortsetzen. */
  cancel(): void {
    this.controller?.abort();
  }

  /** Verwirft den Upload auch auf dem Server. */
  async discard(): Promise<void> {
    this.cancel();
    this.dispose();
    if (this.upload && this.upload.status !== "complete") {
      try {
        await api.uploads.remove(this.upload.id);
      } catch {
        /* wird serverseitig nach 24 h entfernt */
      }
    }
  }

  dispose(): void {
    this.hasher?.dispose();
    this.hasher = null;
  }

  /**
   * Hasht die Datei bis `target`. Der Hash läuft nur vorwärts und darf dem Upload
   * vorauseilen (beim Fortsetzen wird so nichts doppelt gelesen). Aufrufe werden
   * serialisiert, damit ein abgebrochener Lauf und ein neuer sich nicht überholen.
   */
  private hashForward(target: number, step: number, signal: AbortSignal): Promise<void> {
    const run = this.hashLock.then(async () => {
      while (this.hashedUpTo < target) {
        if (signal.aborted) throw new DOMException("Abgebrochen", "AbortError");
        if (!this.hasher) throw new Error("Hasher nicht bereit");
        const end = Math.min(this.hashedUpTo + step, target);
        const buf = await this.file.slice(this.hashedUpTo, end).arrayBuffer();
        await this.hasher.update(buf);
        this.hashedUpTo = end;
      }
    });
    this.hashLock = run.catch(() => undefined);
    return run;
  }

  private async putChunk(offset: number, end: number, signal: AbortSignal): Promise<Upload> {
    const id = this.upload!.id;
    let attempt = 0;
    for (;;) {
      try {
        return await api.uploads.putChunk(id, offset, this.file.slice(offset, end), signal);
      } catch (err) {
        if (isAbort(err)) throw err;
        if (err instanceof ApiError && err.status === 409) {
          // Offset passt nicht – Stand vom Server holen und dort weitermachen.
          return await api.uploads.get(id, signal);
        }
        const retryable = !(err instanceof ApiError) || err.status === 0 || err.status >= 500 || err.status === 429;
        if (!retryable || attempt >= MAX_RETRIES) throw err;
        attempt++;
        await sleep(1000 * 2 ** (attempt - 1), signal);
      }
    }
  }

  private emit(uploaded: number, phase: UploadProgress["phase"]): void {
    const now = performance.now();
    this.rateSamples.push({ t: now, bytes: uploaded });
    while (this.rateSamples.length > 2 && now - this.rateSamples[0].t > 10_000) this.rateSamples.shift();
    const first = this.rateSamples[0];
    const dt = (now - first.t) / 1000;
    const rate = dt > 0.5 ? Math.max(0, (uploaded - first.bytes) / dt) : 0;
    this.onProgress({ uploaded, hashed: this.hashedUpTo, total: this.file.size, rate, phase });
  }
}

// ---------------------------------------------------------------------------
// Mehrere Dateien
// ---------------------------------------------------------------------------

const PARALLEL = 3;

/** Lädt mehrere Dateien hoch (wenige gleichzeitig) und lässt sich anhalten und fortsetzen. */
export class UploadQueue {
  private readonly items: { upload: ChunkedUpload; done: number; id: string | null }[];
  private readonly total: number;
  private readonly onProgress: (p: UploadProgress) => void;
  private samples: { t: number; bytes: number }[] = [];
  private stopped = false;

  constructor(files: File[], chunkBytes: number, onProgress: (p: UploadProgress) => void) {
    this.onProgress = onProgress;
    this.total = files.reduce((n, f) => n + f.size, 0);
    this.items = files.map((file, i) => ({
      upload: new ChunkedUpload(file, "build", chunkBytes, (p) => {
        this.items[i].done = p.uploaded;
        this.emit();
      }),
      done: 0,
      id: null,
    }));
  }

  /** Upload-IDs in der Reihenfolge der Dateien. Fertige Dateien werden nicht erneut übertragen. */
  async run(): Promise<string[]> {
    this.stopped = false;
    this.samples = [];
    const open = this.items.filter((x) => x.id === null);
    const worker = async () => {
      for (let item = open.shift(); item; item = open.shift()) {
        if (this.stopped) throw new DOMException("Abgebrochen", "AbortError");
        item.id = (await item.upload.run()).id;
      }
    };
    const failures: unknown[] = [];
    await Promise.all(
      Array.from({ length: PARALLEL }, () =>
        worker().catch((err) => {
          failures.push(err);
          this.cancel();
        }),
      ),
    );
    if (failures.length) throw failures[0];
    return this.items.map((x) => x.id!);
  }

  cancel(): void {
    this.stopped = true;
    for (const x of this.items) if (x.id === null) x.upload.cancel();
  }

  /** Verwirft alles auf dem Server (den Rest räumt er nach 24 h selbst auf). */
  async discard(): Promise<void> {
    this.cancel();
    for (const x of this.items) {
      if (x.id !== null) await api.uploads.remove(x.id).catch(() => undefined);
      else await x.upload.discard();
    }
  }

  private emit(): void {
    const uploaded = this.items.reduce((n, x) => n + x.done, 0);
    const now = performance.now();
    this.samples.push({ t: now, bytes: uploaded });
    while (this.samples.length > 2 && now - this.samples[0].t > 10_000) this.samples.shift();
    const dt = (now - this.samples[0].t) / 1000;
    const rate = dt > 0.5 ? Math.max(0, (uploaded - this.samples[0].bytes) / dt) : 0;
    this.onProgress({ uploaded, hashed: uploaded, total: this.total, rate, phase: "uploading" });
  }
}
