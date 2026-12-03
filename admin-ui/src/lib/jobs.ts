// Job-Abfrage im Sekundentakt, solange er läuft.

import { api, isAbort, type Job, type ImportResult } from "./api";

export function isJobActive(job: Pick<Job, "status">): boolean {
  return job.status === "queued" || job.status === "running";
}

export async function pollJob(
  id: string,
  onUpdate: (job: Job) => void,
  signal?: AbortSignal,
  intervalMs = 1000,
): Promise<Job> {
  let failures = 0;
  for (;;) {
    if (signal?.aborted) throw new DOMException("Abgebrochen", "AbortError");
    try {
      const job = await api.jobs.get(id, signal);
      failures = 0;
      onUpdate(job);
      if (!isJobActive(job)) return job;
    } catch (err) {
      if (isAbort(err)) throw err;
      failures++;
      if (failures >= 5) throw err;
    }
    await new Promise<void>((resolve) => {
      const t = setTimeout(resolve, intervalMs);
      signal?.addEventListener("abort", () => {
        clearTimeout(t);
        resolve();
      });
    });
  }
}

export const JOB_STATUS_LABELS: Record<string, string> = {
  queued: "Wartet",
  running: "Läuft",
  succeeded: "Fertig",
  failed: "Fehlgeschlagen",
};

export const JOB_KIND_LABELS: Record<string, string> = {
  build_import: "Build-Import",
  gc: "Speicherbereinigung",
};

export const JOB_PHASE_LABELS: Record<string, string> = {
  download: "Herunterladen",
  verify: "Prüfen",
  extract: "Entpacken",
  store: "Speichern",
  done: "Fertig",
};

export function importResult(job: Job): ImportResult | null {
  if (job.kind !== "build_import" || !job.result || typeof job.result !== "object") return null;
  const r = job.result as Partial<ImportResult>;
  return typeof r.buildId === "number" ? (r as ImportResult) : null;
}
