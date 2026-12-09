// Typisierter Client für die Admin-API (docs/ADMIN-API.md).

// ---------------------------------------------------------------------------
// Typen
// ---------------------------------------------------------------------------

/** `early_access`: nur für freigeschaltete Mitglieder eines Early-Access-Programms */
export type Visibility = "draft" | "hidden" | "public" | "early_access";
export type AuthRequired = "none" | "downloads" | "all";

export interface Media {
  id: string;
  url: string;
  thumbnailUrl: string | null;
  mime: string;
  size: number;
  width: number;
  height: number;
  createdAt: string;
}

export interface LaunchConfig {
  executable: string;
  args: string[];
  workingDir: string | null;
  env: Record<string, string>;
}

export interface BuildFile {
  path: string;
  size: number;
  sha256: string;
  executable: boolean;
}

export interface Build {
  id: number;
  versionId: number;
  platform: string;
  size: number;
  fileCount: number;
  launch: LaunchConfig;
  origin: string | null;
  createdAt: string;
  files?: BuildFile[];
}

export interface Version {
  id: number;
  gameId: string;
  version: string;
  title: string | null;
  channel: string;
  changelog: string | null;
  releasedAt: string | null;
  published: boolean;
  isLatest: boolean;
  origin: string | null;
  createdAt: string;
  updatedAt: string;
  /** Dateien wurden automatisch bereinigt */
  prunedAt: string | null;
  builds: Build[];
}

export interface GalleryItem {
  id: string;
  media: Media;
  caption: string | null;
  position: number;
}

export interface GameLink {
  label: string;
  url: string;
}

export interface Game {
  id: string;
  title: string;
  summary: string | null;
  /** fehlt in der Liste */
  description?: string | null;
  developer: string | null;
  website: string | null;
  tags: string[];
  links: GameLink[];
  visibility: Visibility;
  sortOrder: number;
  icon: Media | null;
  banner: Media | null;
  cover: Media | null;
  logo: Media | null;
  /** fehlt in der Liste */
  gallery?: GalleryItem[];
  latestOverride: string | null;
  latest: string | null;
  versionCount: number;
  platforms: string[];
  storageBytes: number;
  createdAt: string;
  updatedAt: string;
}

export type GamePatch = Partial<
  Omit<Game, "id" | "icon" | "banner" | "cover" | "logo" | "gallery" | "sortOrder" | "latest" | "versionCount" | "platforms" | "storageBytes" | "createdAt" | "updatedAt">
> & {
  iconMediaId?: string | null;
  bannerMediaId?: string | null;
  coverMediaId?: string | null;
  logoMediaId?: string | null;
};

export interface ApiErrorBody {
  code: string;
  message: string;
}

export interface ImportResult {
  buildId: number;
  versionId: number;
  version: string;
  platform: string;
  fileCount: number;
  size: number;
  launchSuggested: unknown;
  /** nur beim Import per manifest.json */
  downloadedFiles?: number;
  downloadedBytes?: number;
  reusedFiles?: number;
}

export type JobStatus = "queued" | "running" | "succeeded" | "failed";

export interface Job {
  id: string;
  kind: "build_import" | "gc" | string;
  status: JobStatus;
  phase: string | null;
  message: string | null;
  progress: number | null;
  bytesDone: number;
  bytesTotal: number | null;
  error: ApiErrorBody | null;
  result: unknown;
  gameId: string | null;
  version: string | null;
  createdAt: string;
  startedAt: string | null;
  finishedAt: string | null;
}

export interface Meta {
  product: string;
  productName: string;
  version: string;
  sourceName: string;
  publicUrl: string;
  features: {
    users: boolean;
    totp: boolean;
    accessKeys: boolean;
    github: { tokenConfigured: boolean; webhookConfigured: boolean; pollMinutes: number };
    [key: string]: unknown;
  };
  auth: AuthBlock | null;
  authOverridden: boolean;
  multiplayerOverridden: boolean;
  limits: { maxUploadBytes: number; chunkBytes: number; maxMediaBytes: number };
  storage: string;
}

export interface AuthBlock {
  mode: string;
  required?: string;
  [key: string]: unknown;
}

export interface Admin {
  id: string | number;
  username: string;
  totpEnabled: boolean;
  createdAt: string;
  lastLoginAt: string | null;
  isSelf: boolean;
}

export interface Overview {
  games: { total: number; public: number; hidden: number; draft: number; earlyAccess?: number };
  versions: number;
  builds: number;
  storage: { blobCount: number; blobBytes: number };
  recentJobs: Job[];
  github: { links: number; autoLinks: number; lastPollAt: string | null };
  /** offene Early-Access-Anfragen über alle Programme */
  earlyAccess?: { pending: number };
}

export interface Settings {
  id: string;
  name: string;
  description: string | null;
  homepage: string | null;
  icon: Media | null;
  authRequired: AuthRequired;
  multiplayerUrl: string | null;
  auth: AuthBlock | null;
  authOverridden: boolean;
  multiplayerOverridden: boolean;
  publicUrl: string | null;
  webhookUrl: string | null;
}

export interface SettingsPatch {
  id?: string;
  name?: string;
  description?: string | null;
  homepage?: string | null;
  iconMediaId?: string | null;
  authRequired?: AuthRequired;
  multiplayerUrl?: string | null;
}

export interface AuditEntry {
  id: string | number;
  at: string;
  adminId: string | number | null;
  adminUsername: string | null;
  action: string;
  target: string | null;
  details: unknown;
  ip: string | null;
}

export interface Upload {
  id: string;
  kind: "build" | "media";
  filename: string;
  size: number;
  received: number;
  status: "uploading" | "complete";
  sha256: string | null;
  chunkBytes: number;
  media?: Media;
  createdAt: string;
}

export interface StorageInfo {
  backend: "local" | "s3" | string;
  blobCount: number;
  blobBytes: number;
  referencedCount: number;
  referencedBytes: number;
  unreferencedCount: number;
  unreferencedBytes: number;
  mediaCount: number;
  mediaBytes: number;
  uploads: { count: number; bytes: number };
  games: { gameId: string; title: string; fileCount: number; bytes: number }[];
  lastGc: { at: string; deletedBlobs: number; freedBytes: number; deletedMedia: number; prunedVersions?: number } | null;
  gcGraceHours: number;
  /** 0 = keine regelmäßige Bereinigung */
  gcIntervalMinutes: number;
  retention: Retention;
  /** null = kein Download-Speicher eingerichtet */
  cdn: CdnStatus | null;
}

export interface CdnGame {
  gameId: string;
  title: string;
  enabled: boolean;
  /** neueste Version je Plattform */
  versions: { version: string; channel: string; platform: string }[];
  bytes: number;
  readyBytes: number;
}

/** Download-Speicher (R2/S3) */
export interface CdnStatus {
  healthy: boolean;
  error: string | null;
  bytes: number;
  unusedBytes: number;
  uploading: boolean;
  uploadBytes: number;
  games: CdnGame[];
}

/** Automatisches Löschen alter Versionen */
export interface Retention {
  enabled: boolean;
  keepVersions: number;
}

export interface RetentionPreview {
  builds: { gameId: string; title: string; version: string; channel: string; platform: string }[];
  bytes: number;
}

export interface GcResult {
  deletedBlobs: number;
  freedBytes: number;
  deletedMedia: number;
  prunedVersions: number;
  /** Alte Versionen blieben stehen, weil gerade ein Import lief. */
  pruneSkipped: boolean;
}

export interface ReleaseAsset {
  id: number;
  name: string;
  size: number;
  contentType: string;
  digest: string | null;
  platformGuess: string | null;
}

export interface Release {
  id: number;
  tag: string;
  version: string;
  name: string | null;
  body: string | null;
  prerelease: boolean;
  draft: boolean;
  publishedAt: string | null;
  htmlUrl: string;
  assets: ReleaseAsset[];
  /** Asset-ID der `manifest.json`, falls das Release eine hat */
  manifestAssetId: number | null;
}

export interface GithubLink {
  id: string;
  gameId: string;
  repo: string;
  assetPattern: string;
  platform: string;
  channel: string;
  autoImport: boolean;
  prereleasesAsBeta: boolean;
  publish: boolean;
  lastPollAt: string | null;
  lastPollStatus: "ok" | "not_modified" | "error" | null;
  lastError: string | null;
  lastImportedTag: string | null;
  createdAt: string;
  /** `asset`: ein Asset (ZIP/Datei) · `manifest`: Einzeldateien laut manifest.json */
  mode: GithubImportMode;
}

export type GithubImportMode = "asset" | "manifest";

/** Vorschau einer Release-`manifest.json` (`GET /github/manifest`). */
export interface ManifestPreview {
  assetId: number;
  assetName: string;
  id: string | null;
  title: string | null;
  version: string | null;
  engine: string | null;
  builds: ManifestBuildPreview[];
}

export interface ManifestBuildPreview {
  platform: string;
  size: number;
  fileCount: number;
  executable: string;
  reusedFiles: number;
  downloadFiles: number;
  downloadBytes: number;
  missing: string[];
  mismatched: string[];
}

export type GithubLinkInput = Pick<GithubLink, "gameId" | "repo" | "assetPattern" | "platform"> &
  Partial<Pick<GithubLink, "channel" | "autoImport" | "prereleasesAsBeta" | "publish" | "mode">>;

export interface GithubImportInput {
  repo: string;
  /** bei `mode: "manifest"` die ID der manifest.json */
  assetId: number;
  mode?: GithubImportMode;
  /** Pflicht bei `mode: "manifest"` */
  releaseId?: number;
  platform: string;
  version: string;
  title?: string | null;
  changelog?: string | null;
  channel?: string;
  releasedAt?: string | null;
  publish?: boolean;
  replace?: boolean;
  launch?: LaunchConfig | null;
  tag?: string;
}

export interface AccessKey {
  id: string;
  name: string;
  prefix: string;
  createdAt: string;
  lastUsedAt: string | null;
  expiresAt: string | null;
  revokedAt: string | null;
  active: boolean;
}

export interface User {
  id: string;
  username: string;
  email: string;
  emailVerified: boolean;
  disabled: boolean;
  createdAt: string;
  lastLoginAt: string | null;
}

export interface UserSession {
  id: string;
  device: string | null;
  createdAt: string;
  lastUsedAt: string | null;
  ip: string | null;
}

export type UserDetail = User & { sessions: UserSession[] };

export type MemberStatus = "pending" | "approved" | "rejected";

export interface EarlyAccessInvite {
  id: string;
  code: string;
  /** vollständige Einladungs-URL */
  url: string;
  label: string | null;
  maxUses: number | null;
  uses: number;
  expiresAt: string | null;
  revokedAt: string | null;
  createdAt: string;
  active: boolean;
}

export interface EarlyAccessProgram {
  id: string;
  name: string;
  description: string | null;
  games: { id: string; title: string; visibility: Visibility }[];
  counts: Record<MemberStatus, number>;
  invites: EarlyAccessInvite[];
  createdAt: string;
  updatedAt: string;
}

export interface EarlyAccessMember {
  principalId: string;
  name: string | null;
  status: MemberStatus;
  message: string | null;
  inviteId: string | null;
  inviteLabel: string | null;
  requestedAt: string;
  decidedAt: string | null;
  decidedBy: string | null;
}

export interface EarlyAccessProgramInput {
  name: string;
  description?: string | null;
  gameIds: string[];
}

export interface EarlyAccessInviteInput {
  label?: string | null;
  maxUses?: number | null;
  expiresAt?: string | null;
}

export interface Items<T> {
  items: T[];
}

export interface Page<T> {
  items: T[];
  total: number;
}

export type BuildSource =
  | { type: "upload"; uploadId: string }
  | { type: "uploads"; files: { uploadId: string; path: string }[] }
  | { type: "url"; url: string }
  | { type: "github"; repo: string; assetId: number }
  | { type: "githubManifest"; repo: string; releaseId: number; manifestAssetId: number };

export interface BuildCreateInput {
  platform: string;
  source: BuildSource;
  format?: "auto" | "zip" | "file";
  launch?: LaunchConfig | null;
  replace?: boolean;
  /** Teil-Update: übrige Dateien aus diesem Build übernehmen */
  baseBuildId?: number;
  /** Version zusammen mit dem fertigen Build anlegen */
  createVersion?: {
    title?: string | null;
    changelog?: string | null;
    channel?: string;
    releasedAt?: string | null;
    publish?: boolean;
  };
}

export interface VersionInput {
  version?: string;
  title?: string | null;
  channel?: string;
  changelog?: string | null;
  releasedAt?: string | null;
  published?: boolean;
}

// ---------------------------------------------------------------------------
// Fehler & Transport
// ---------------------------------------------------------------------------

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly retryAfter: number | null;

  constructor(status: number, code: string, message: string, retryAfter: number | null = null) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.retryAfter = retryAfter;
  }
}

const API_BASE = "/admin/api";

let unauthorizedHandler: (() => void) | null = null;

/** Wird aufgerufen, wenn der Server `401 auth_required` meldet. */
export function onUnauthorized(handler: () => void): void {
  unauthorizedHandler = handler;
}

type Query = Record<string, string | number | boolean | null | undefined>;

export interface RequestOptions {
  body?: unknown;
  raw?: BodyInit;
  contentType?: string;
  query?: Query;
  signal?: AbortSignal;
  /** 401 nicht als „Sitzung abgelaufen“ behandeln (Login, Meta). */
  skipAuthRedirect?: boolean;
}

export function apiUrl(path: string, query?: Query): string {
  let url = API_BASE + path;
  if (query) {
    const params = new URLSearchParams();
    for (const [key, value] of Object.entries(query)) {
      if (value !== undefined && value !== null && value !== "") params.set(key, String(value));
    }
    const qs = params.toString();
    if (qs) url += "?" + qs;
  }
  return url;
}

const FALLBACK_MESSAGES: Record<number, string> = {
  400: "Die Eingabe ist ungültig.",
  401: "Bitte melde dich an.",
  403: "Diese Aktion ist nicht erlaubt.",
  404: "Nicht gefunden.",
  409: "Konflikt mit dem aktuellen Zustand.",
  413: "Die Datei ist zu groß.",
  415: "Dieses Dateiformat wird nicht unterstützt.",
  429: "Zu viele Versuche. Bitte warte kurz.",
  502: "Der externe Dienst ist nicht erreichbar.",
};

export async function request<T>(method: string, path: string, opts: RequestOptions = {}): Promise<T> {
  const headers: Record<string, string> = { Accept: "application/json" };
  const mutating = method !== "GET" && method !== "HEAD";
  if (mutating) headers["X-Vibe-Admin"] = "1";

  let body: BodyInit | undefined;
  if (opts.raw !== undefined) {
    body = opts.raw;
    headers["Content-Type"] = opts.contentType ?? "application/octet-stream";
  } else if (opts.body !== undefined) {
    body = JSON.stringify(opts.body);
    headers["Content-Type"] = "application/json";
  }

  let res: Response;
  try {
    res = await fetch(apiUrl(path, opts.query), {
      method,
      headers,
      body,
      credentials: "same-origin",
      signal: opts.signal,
    });
  } catch (err) {
    if (err instanceof DOMException && err.name === "AbortError") throw err;
    throw new ApiError(0, "network", "Der Server ist nicht erreichbar. Bitte prüfe die Verbindung.");
  }

  if (res.status === 204) return undefined as T;

  const text = await res.text();
  let data: unknown = null;
  if (text) {
    try {
      data = JSON.parse(text);
    } catch {
      data = null;
    }
  }

  if (!res.ok) {
    const errBody = (data as { error?: Partial<ApiErrorBody> } | null)?.error;
    const code = errBody?.code ?? (res.status >= 500 ? "internal" : "http_" + res.status);
    const message = errBody?.message || FALLBACK_MESSAGES[res.status] || `Serverfehler (${res.status}).`;
    const retryHeader = res.headers.get("Retry-After");
    const retryAfter = retryHeader ? Number.parseInt(retryHeader, 10) || null : null;
    const error = new ApiError(res.status, code, message, retryAfter);
    if (res.status === 401 && code === "auth_required" && !opts.skipAuthRedirect) unauthorizedHandler?.();
    throw error;
  }

  return data as T;
}

const get = <T>(path: string, query?: Query, signal?: AbortSignal) => request<T>("GET", path, { query, signal });
const post = <T>(path: string, body?: unknown, query?: Query) => request<T>("POST", path, { body: body ?? {}, query });
const patch = <T>(path: string, body: unknown) => request<T>("PATCH", path, { body });
const put = <T>(path: string, body: unknown) => request<T>("PUT", path, { body });
const del = (path: string) => request<void>("DELETE", path);

const enc = encodeURIComponent;

/** Gut lesbare Fehlermeldung (Deutsch) für beliebige Fehler. */
export function errorMessage(err: unknown): string {
  if (err instanceof ApiError) {
    switch (err.code) {
      case "auth_required":
        return "Deine Sitzung ist abgelaufen. Bitte melde dich erneut an.";
      case "invalid_credentials":
        return "Benutzername oder Passwort ist falsch.";
      case "invalid_totp":
        return "Der Bestätigungscode ist falsch.";
      case "csrf_failed":
        return "Sicherheitsprüfung fehlgeschlagen. Bitte lade die Seite neu.";
      case "rate_limited":
        return err.retryAfter
          ? `Zu viele Versuche. Bitte warte ${Math.ceil(err.retryAfter / 60)} Minute(n).`
          : "Zu viele Versuche. Bitte warte einen Moment.";
      case "github_not_configured":
        return "Auf dem Server ist kein GitHub-Token hinterlegt. " + err.message;
      default:
        return err.message;
    }
  }
  if (err instanceof Error) return err.message;
  return String(err);
}

export function isAbort(err: unknown): boolean {
  return err instanceof DOMException && err.name === "AbortError";
}

// ---------------------------------------------------------------------------
// Endpunkte
// ---------------------------------------------------------------------------

export const api = {
  meta: () => request<Meta>("GET", "/meta", { skipAuthRedirect: true }),

  auth: {
    login: (username: string, password: string, totp?: string) =>
      request<{ admin: Admin }>("POST", "/auth/login", {
        body: { username, password, ...(totp ? { totp } : {}) },
        skipAuthRedirect: true,
      }),
    logout: () => request<void>("POST", "/auth/logout", { body: {}, skipAuthRedirect: true }),
    me: () => request<{ admin: Admin }>("GET", "/auth/me", { skipAuthRedirect: true }),
    changePassword: (currentPassword: string, newPassword: string) =>
      post<void>("/auth/password", { currentPassword, newPassword }),
    totpSetup: () => post<{ secret: string; otpauthUrl: string; qrPng: string }>("/auth/totp/setup"),
    totpEnable: (code: string) => post<{ admin: Admin }>("/auth/totp/enable", { code }),
    totpDisable: (password: string) => post<{ admin: Admin }>("/auth/totp/disable", { password }),
  },

  admins: {
    list: () => get<Items<Admin>>("/admins"),
    create: (username: string, password: string) => post<Admin>("/admins", { username, password }),
    resetPassword: (id: Admin["id"], newPassword: string, resetTotp: boolean) =>
      post<void>(`/admins/${enc(String(id))}/password`, { newPassword, resetTotp }),
    remove: (id: Admin["id"]) => del(`/admins/${enc(String(id))}`),
  },

  overview: () => get<Overview>("/overview"),

  settings: {
    get: () => get<Settings>("/settings"),
    update: (patchBody: SettingsPatch) => patch<Settings>("/settings", patchBody),
  },

  audit: (limit: number, offset: number) => get<Page<AuditEntry>>("/audit", { limit, offset }),

  games: {
    list: () => get<Items<Game>>("/games"),
    create: (body: { id: string; title: string; summary?: string; visibility?: Visibility }) =>
      post<Game>("/games", body),
    get: (id: string) => get<Game>(`/games/${enc(id)}`),
    update: (id: string, body: GamePatch) => patch<Game>(`/games/${enc(id)}`, body),
    remove: (id: string) => del(`/games/${enc(id)}`),
    reorder: (ids: string[]) => put<Items<Game>>("/games/order", { ids }),
    galleryAdd: (id: string, mediaId: string, caption?: string | null) =>
      post<GalleryItem>(`/games/${enc(id)}/gallery`, { mediaId, caption: caption ?? null }),
    galleryUpdate: (id: string, itemId: string, caption: string | null) =>
      patch<GalleryItem>(`/games/${enc(id)}/gallery/${enc(itemId)}`, { caption }),
    galleryRemove: (id: string, itemId: string) => del(`/games/${enc(id)}/gallery/${enc(itemId)}`),
    galleryOrder: (id: string, order: string[]) => put<Items<GalleryItem>>(`/games/${enc(id)}/gallery`, { order }),
    githubImport: (id: string, body: GithubImportInput) =>
      post<{ job: Job }>(`/games/${enc(id)}/github-import`, body),
  },

  versions: {
    list: (gameId: string) => get<Items<Version>>(`/games/${enc(gameId)}/versions`),
    get: (gameId: string, version: string) => get<Version>(`/games/${enc(gameId)}/versions/${enc(version)}`),
    create: (gameId: string, body: VersionInput & { version: string }) =>
      post<Version>(`/games/${enc(gameId)}/versions`, body),
    update: (gameId: string, version: string, body: VersionInput) =>
      patch<Version>(`/games/${enc(gameId)}/versions/${enc(version)}`, body),
    remove: (gameId: string, version: string) => del(`/games/${enc(gameId)}/versions/${enc(version)}`),
    addBuild: (gameId: string, version: string, body: BuildCreateInput) =>
      post<{ job: Job }>(`/games/${enc(gameId)}/versions/${enc(version)}/builds`, body),
  },

  builds: {
    get: (id: number) => get<Build>(`/builds/${id}`),
    update: (id: number, body: { platform?: string; launch?: LaunchConfig }) => patch<Build>(`/builds/${id}`, body),
    remove: (id: number) => del(`/builds/${id}`),
  },

  blobUrl: (sha256: string, filename: string) => apiUrl(`/blobs/${enc(sha256)}`, { filename }),

  uploads: {
    create: (kind: "build" | "media", filename: string, size: number) =>
      post<Upload>("/uploads", { kind, filename, size }),
    get: (id: string, signal?: AbortSignal) => get<Upload>(`/uploads/${enc(id)}`, undefined, signal),
    putChunk: (id: string, offset: number, chunk: Blob, signal?: AbortSignal) =>
      request<Upload>("PUT", `/uploads/${enc(id)}`, { raw: chunk, query: { offset }, signal }),
    complete: (id: string, sha256?: string) =>
      post<Upload>(`/uploads/${enc(id)}/complete`, sha256 ? { sha256 } : {}),
    remove: (id: string) => del(`/uploads/${enc(id)}`),
  },

  media: {
    upload: (file: File, signal?: AbortSignal) =>
      request<Media>("POST", "/media", {
        raw: file,
        contentType: file.type || "application/octet-stream",
        query: { filename: file.name },
        signal,
      }),
    get: (id: string) => get<Media>(`/media/${enc(id)}`),
  },

  jobs: {
    list: (limit: number, offset: number, gameId?: string) => get<Page<Job>>("/jobs", { limit, offset, gameId }),
    get: (id: string, signal?: AbortSignal) => get<Job>(`/jobs/${enc(id)}`, undefined, signal),
  },

  storage: {
    get: () => get<StorageInfo>("/storage"),
    gc: () => post<GcResult>("/storage/gc"),
    setRetention: (body: Retention) => put<Retention>("/storage/retention", body),
    setCdn: (gameId: string, enabled: boolean) => put<CdnStatus | null>(`/storage/cdn/${enc(gameId)}`, { enabled }),
    retentionPreview: (keepVersions: number) => get<RetentionPreview>("/storage/retention/preview", { keepVersions }),
  },

  github: {
    releases: (repo: string) => get<Items<Release>>("/github/releases", { repo }),
    manifest: (repo: string, releaseId: number, assetId?: number, signal?: AbortSignal) =>
      get<ManifestPreview>("/github/manifest", { repo, releaseId, assetId }, signal),
    links: (gameId?: string) => get<Items<GithubLink>>("/github/links", { gameId }),
    createLink: (body: GithubLinkInput) => post<GithubLink>("/github/links", body),
    updateLink: (id: string, body: Partial<GithubLinkInput>) => patch<GithubLink>(`/github/links/${enc(id)}`, body),
    removeLink: (id: string) => del(`/github/links/${enc(id)}`),
    poll: (id: string) => post<{ link: GithubLink; jobs: Job[] }>(`/github/links/${enc(id)}/poll`),
  },

  accessKeys: {
    list: () => get<Items<AccessKey>>("/access-keys"),
    create: (name: string, expiresAt: string | null) =>
      post<{ key: string; accessKey: AccessKey }>("/access-keys", { name, ...(expiresAt ? { expiresAt } : {}) }),
    revoke: (id: string) => post<AccessKey>(`/access-keys/${enc(id)}/revoke`),
    remove: (id: string) => del(`/access-keys/${enc(id)}`),
  },

  earlyAccess: {
    list: () => get<{ programs: EarlyAccessProgram[]; pending: number }>("/early-access"),
    get: (id: string) => get<EarlyAccessProgram>(`/early-access/${enc(id)}`),
    create: (body: EarlyAccessProgramInput) => post<EarlyAccessProgram>("/early-access", body),
    update: (id: string, body: Partial<EarlyAccessProgramInput>) => patch<EarlyAccessProgram>(`/early-access/${enc(id)}`, body),
    remove: (id: string) => del(`/early-access/${enc(id)}`),
    createInvite: (id: string, body: EarlyAccessInviteInput) =>
      post<EarlyAccessInvite>(`/early-access/${enc(id)}/invites`, body),
    revokeInvite: (id: string, inviteId: string) => del(`/early-access/${enc(id)}/invites/${enc(inviteId)}`),
    members: (id: string, status?: MemberStatus) =>
      get<{ members: EarlyAccessMember[] }>(`/early-access/${enc(id)}/members`, { status }),
    decide: (id: string, principalId: string, status: Exclude<MemberStatus, "pending">) =>
      put<EarlyAccessMember>(`/early-access/${enc(id)}/members/${enc(principalId)}`, { status }),
    removeMember: (id: string, principalId: string) => del(`/early-access/${enc(id)}/members/${enc(principalId)}`),
  },

  users: {
    list: (q: string, limit: number, offset: number) => get<Page<User>>("/users", { q, limit, offset }),
    get: (id: string) => get<UserDetail>(`/users/${enc(id)}`),
    update: (id: string, body: { disabled?: boolean; emailVerified?: boolean }) =>
      patch<User>(`/users/${enc(id)}`, body),
    logoutAll: (id: string) => post<void>(`/users/${enc(id)}/logout-all`),
    remove: (id: string) => del(`/users/${enc(id)}`),
  },
};
