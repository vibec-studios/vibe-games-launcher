// Globaler Zustand der Oberfläche (Svelte-5-Runes). Der Rust-Kern ist die Quelle der Wahrheit; Events
// halten diesen Zustand aktuell.
import {
  api,
  EVENTS,
  errorMessage,
  isTauri,
  on,
  type AppInfo,
  type Job,
  type LibraryGame,
  type Settings,
  type SourceInfo,
  type Theme,
} from "./api";

export type Route = { name: "library" } | { name: "game"; key: string };

export type SettingsSection = "sources" | "accounts" | "install" | "appearance" | "about";

export interface Toast {
  id: number;
  level: "info" | "success" | "warning" | "error";
  message: string;
}

class AppState {
  route = $state<Route>({ name: "library" });
  /** Einstellungen als Popup über der aktuellen Ansicht. */
  settingsOpen = $state(false);
  settingsSection = $state<SettingsSection>("sources");
  /** Spiel, das die Startseite gerade groß zeigt (bestimmt auch das Hintergrundbild). */
  spotlightKey = $state<string | null>(null);
  library = $state<LibraryGame[]>([]);
  jobs = $state<Record<string, Job>>({});
  sources = $state<SourceInfo[]>([]);
  settings = $state<Settings | null>(null);
  info = $state<AppInfo | null>(null);
  loading = $state(true);
  refreshing = $state(false);
  loadError = $state<string | null>(null);
  toasts = $state<Toast[]>([]);
  /** Version, die libraryChanged auslöst – Detailansicht lädt dann neu. */
  revision = $state(0);

  #toastId = 0;
  #reloadTimer: ReturnType<typeof setTimeout> | null = null;

  /** Aktueller Job eines Spiels (Event-Stand hat Vorrang vor dem Bibliotheksstand). */
  jobFor(key: string): Job | null {
    return this.jobs[key] ?? null;
  }

  activeJob(): Job | null {
    return Object.values(this.jobs).find((j) => j.state === "running") ?? null;
  }

  navigate(route: Route) {
    this.route = route;
    this.settingsOpen = false;
    document.getElementById("main-scroll")?.scrollTo({ top: 0 });
  }

  openSettings(section: SettingsSection = this.settingsSection) {
    this.settingsSection = section;
    this.settingsOpen = true;
  }

  closeSettings() {
    this.settingsOpen = false;
  }

  toast(level: Toast["level"], message: string) {
    const id = ++this.#toastId;
    this.toasts = [...this.toasts, { id, level, message }].slice(-4);
    setTimeout(() => this.dismiss(id), level === "error" ? 8000 : 5000);
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  /** Führt eine Aktion aus und zeigt Fehler als Hinweis. */
  async run<T>(fn: () => Promise<T>, success?: string): Promise<T | undefined> {
    try {
      const r = await fn();
      if (success) this.toast("success", success);
      return r;
    } catch (e) {
      this.toast("error", errorMessage(e));
      return undefined;
    }
  }

  async loadLibrary() {
    try {
      this.library = await api.library();
      this.loadError = null;
    } catch (e) {
      this.loadError = errorMessage(e);
    }
  }

  async loadSources() {
    try {
      this.sources = await api.sources();
    } catch (e) {
      this.loadError = errorMessage(e);
    }
  }

  async loadJobs() {
    const list = await api.downloads();
    this.setJobs(list);
  }

  setJobs(list: Job[]) {
    const next: Record<string, Job> = {};
    for (const j of list) next[j.key] = j;
    this.jobs = next;
  }

  scheduleReload() {
    if (this.#reloadTimer) return;
    this.#reloadTimer = setTimeout(async () => {
      this.#reloadTimer = null;
      await this.loadLibrary();
      this.revision++;
    }, 120);
  }

  async refresh() {
    this.refreshing = true;
    try {
      this.library = await api.refreshLibrary();
      await this.loadSources();
      this.revision++;
    } catch (e) {
      this.toast("error", errorMessage(e));
    } finally {
      this.refreshing = false;
    }
  }

  async setTheme(theme: Theme) {
    const s = await this.run(() => api.updateSettings({ theme }));
    if (s) this.settings = s;
  }

  async init() {
    if (!isTauri) {
      this.loading = false;
      this.loadError = "Die Oberfläche läuft nur innerhalb des Launchers.";
      return;
    }
    await Promise.all([
      on(EVENTS.libraryChanged, () => this.scheduleReload()),
      on(EVENTS.sourcesChanged, () => this.loadSources()),
      on(EVENTS.authChanged, () => this.loadSources()),
      on<Job[]>(EVENTS.queueChanged, (jobs) => this.setJobs(jobs)),
      on<Job>(EVENTS.downloadProgress, (job) => {
        this.jobs = { ...this.jobs, [job.key]: job };
      }),
      on(EVENTS.gameState, () => this.scheduleReload()),
      on<{ level: Toast["level"]; message: string }>(EVENTS.notify, (n) => this.toast(n.level, n.message)),
    ]);
    try {
      const [info, settings] = await Promise.all([api.appInfo(), api.settings()]);
      this.info = info;
      this.settings = settings;
      await Promise.all([this.loadLibrary(), this.loadSources(), this.loadJobs()]);
    } catch (e) {
      this.loadError = errorMessage(e);
    } finally {
      this.loading = false;
    }
  }
}

export const app = new AppState();
