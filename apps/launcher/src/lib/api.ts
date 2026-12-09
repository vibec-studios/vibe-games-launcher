// Typisierte Schnittstelle zum Rust-Kern (Tauri-Commands und Events).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Theme = "system" | "light" | "dark";
export type JobKind = "install" | "update" | "repair";
export type JobState = "queued" | "running" | "paused" | "failed";
export type Phase = "preparing" | "verifying" | "downloading" | "installing";
export type SourceStatus = "loading" | "ok" | "offline" | "error" | "incompatible" | "disabled";
export type AuthMode = "none" | "account" | "key";
export type AuthRequired = "none" | "downloads" | "all";

export interface Progress {
  done: number;
  total: number;
  filesDone: number;
  filesTotal: number;
  speed: number;
  eta: number | null;
}

export interface Job {
  key: string;
  title: string;
  kind: JobKind;
  state: JobState;
  phase: Phase;
  version: string | null;
  progress: Progress;
  error: string | null;
}

export interface LibraryGame {
  key: string;
  sourceKey: string;
  sourceName: string;
  gameId: string;
  title: string;
  summary: string | null;
  cover: string | null;
  banner: string | null;
  icon: string | null;
  tags: string[];
  installedVersion: string | null;
  targetVersion: string | null;
  updateAvailable: boolean;
  supported: boolean;
  listed: boolean;
  /** Early Access: nur für freigeschaltete Konten sichtbar. */
  earlyAccess: boolean;
  needsAuth: boolean;
  running: boolean;
  /** Beenden angefordert, Prozess läuft noch. */
  stopping: boolean;
  job: Job | null;
  playtimeSecs: number;
  lastPlayed: string | null;
}

export interface GalleryItem {
  kind: "image" | "video";
  url: string;
  thumbnail: string;
  caption: string | null;
  width: number | null;
  height: number | null;
}

export interface VersionInfo {
  version: string;
  title: string | null;
  releasedAt: string | null;
  channel: string;
  changelog: string | null;
  installed: boolean;
  target: boolean;
  supported: boolean;
}

export interface FilesInfo {
  origin: "installed" | "target";
  version: string;
  platform: string;
  mode: "files" | "archive";
  files: { path: string; size: number }[];
  totalSize: number;
  downloadSize: number;
  installDir: string | null;
}

export interface GameDetail extends LibraryGame {
  description: string | null;
  developer: string | null;
  website: string | null;
  logo: string | null;
  links: { label: string; url: string }[];
  gallery: GalleryItem[];
  versions: VersionInfo[];
  files: FilesInfo | null;
  platform: string;
  manifestError: string | null;
  sourceUrl: string;
}

export interface AccountInfo {
  id: string;
  username: string;
  email: string;
}

export interface SourceInfo {
  key: string;
  url: string;
  id: string | null;
  name: string;
  description: string | null;
  homepage: string | null;
  icon: string | null;
  isDefault: boolean;
  enabled: boolean;
  status: SourceStatus;
  error: string | null;
  gameCount: number;
  auth: {
    mode: AuthMode;
    required: AuthRequired;
    registration: boolean;
    gameTokens: boolean;
    accountUrl: string | null;
  };
  account: AccountInfo | null;
  hasKey: boolean;
  needsAuth: boolean;
}

export interface SourcePreview {
  url: string;
  id: string;
  name: string;
  description: string | null;
  homepage: string | null;
  gameCount: number;
  games: string[];
  authMode: AuthMode;
  authRequired: AuthRequired;
}

export interface Settings {
  theme: Theme;
  channel: "stable" | "beta";
  autoUpdate: boolean;
  installDir: string;
  installDirIsDefault: boolean;
}

export interface AppInfo {
  version: string;
  platform: string;
  dataDir: string;
  defaultSources: string[];
  selfUpdateCheck: boolean;
}

export interface ApiError {
  code: string;
  message: string;
}

/** Fehlermeldung aus einem abgelehnten Command. */
export function errorMessage(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as ApiError).message);
  if (typeof e === "string") return e;
  return "Unbekannter Fehler";
}

export interface UpdateCheck {
  updateAvailable: boolean;
  installedVersion: string | null;
  targetVersion: string | null;
  /** Update wird automatisch heruntergeladen. */
  autoUpdate: boolean;
}

export const api = {
  appInfo: () => invoke<AppInfo>("get_app_info"),
  settings: () => invoke<Settings>("get_settings"),
  updateSettings: (patch: Partial<Pick<Settings, "theme" | "channel" | "autoUpdate">>) =>
    invoke<Settings>("update_settings", { patch }),
  chooseInstallDir: () => invoke<Settings | null>("choose_install_dir"),
  resetInstallDir: () => invoke<Settings>("reset_install_dir"),

  library: () => invoke<LibraryGame[]>("get_library"),
  refreshLibrary: () => invoke<LibraryGame[]>("refresh_library"),
  gameDetail: (key: string) => invoke<GameDetail>("get_game_detail", { key }),

  sources: () => invoke<SourceInfo[]>("get_sources"),
  refreshSource: (key: string) => invoke<SourceInfo>("refresh_source", { key }),
  previewSource: (url: string) => invoke<SourcePreview>("preview_source", { url }),
  addSource: (url: string) => invoke<SourceInfo>("add_source", { url }),
  removeSource: (key: string) => invoke<void>("remove_source", { key }),
  setSourceEnabled: (key: string, enabled: boolean) => invoke<void>("set_source_enabled", { key, enabled }),
  restoreDefaultSources: () => invoke<void>("restore_default_sources"),

  install: (key: string) => invoke<void>("install_game", { key }),
  update: (key: string) => invoke<void>("update_game", { key }),
  verify: (key: string) => invoke<void>("verify_game", { key }),
  pause: (key: string) => invoke<void>("pause_download", { key }),
  resume: (key: string) => invoke<void>("resume_download", { key }),
  cancel: (key: string) => invoke<void>("cancel_download", { key }),
  downloads: () => invoke<Job[]>("get_downloads"),
  uninstall: (key: string) => invoke<{ removed: number; keptDir: boolean }>("uninstall_game", { key }),
  openInstallDir: (key: string) => invoke<void>("open_install_dir", { key }),
  launch: (key: string) => invoke<void>("launch_game", { key }),
  stop: (key: string) => invoke<void>("stop_game", { key }),
  checkUpdate: (key: string) => invoke<UpdateCheck>("check_game_update", { key }),

  register: (sourceKey: string, email: string, username: string, password: string) =>
    invoke<AccountInfo>("account_register", { sourceKey, email, username, password }),
  login: (sourceKey: string, login: string, password: string) =>
    invoke<AccountInfo>("account_login", { sourceKey, login, password }),
  logout: (sourceKey: string) => invoke<void>("account_logout", { sourceKey }),
  me: (sourceKey: string) => invoke<AccountInfo>("account_me", { sourceKey }),
  changePassword: (sourceKey: string, current: string, next: string) =>
    invoke<void>("account_change_password", { sourceKey, current, new: next }),
  setAccessKey: (sourceKey: string, key: string) => invoke<void>("set_access_key", { sourceKey, key }),
  clearAccessKey: (sourceKey: string) => invoke<void>("clear_access_key", { sourceKey }),

  openExternal: (url: string) => invoke<void>("open_external", { url }),
};

export const EVENTS = {
  libraryChanged: "library-changed",
  sourcesChanged: "sources-changed",
  queueChanged: "queue-changed",
  downloadProgress: "download-progress",
  gameState: "game-state",
  authChanged: "auth-changed",
  notify: "notify",
} as const;

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
