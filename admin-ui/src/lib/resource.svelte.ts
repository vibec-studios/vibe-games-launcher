// Einfache Lade-Hülle: Daten, Fehler, Ladezustand.

import { untrack } from "svelte";

export class Resource<T> {
  data = $state<T | null>(null);
  error = $state<unknown>(null);
  loading = $state(false);
  private readonly fetcher: () => Promise<T>;
  private seq = 0;

  constructor(fetcher: () => Promise<T>, autoload = true) {
    this.fetcher = fetcher;
    if (autoload) void this.load();
  }

  /**
   * Lädt neu. `silent`: vorhandene Daten bleiben sichtbar (kein Lade-Spinner).
   * Läuft ohne Abhängigkeitsverfolgung, damit ein Aufruf aus `$effect` keine Schleife erzeugt.
   */
  load(silent = false): Promise<void> {
    return untrack(() => this.run(silent));
  }

  private async run(silent: boolean): Promise<void> {
    const seq = ++this.seq;
    if (!silent || this.data === null) this.loading = true;
    this.error = null;
    try {
      const data = await this.fetcher();
      if (seq === this.seq) this.data = data;
    } catch (err) {
      if (seq === this.seq) this.error = err;
    } finally {
      if (seq === this.seq) this.loading = false;
    }
  }

  reload = (): Promise<void> => this.load(true);
}
