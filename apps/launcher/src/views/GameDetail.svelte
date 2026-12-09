<script lang="ts">
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import DownloadPanel from "../components/DownloadPanel.svelte";
  import Icon from "../components/Icon.svelte";
  import Lightbox from "../components/Lightbox.svelte";
  import Markdown from "../components/Markdown.svelte";
  import Media from "../components/Media.svelte";
  import { api, errorMessage, type ApiError, type GameDetail } from "../lib/api";
  import { formatBytes, formatDate, formatPlaytime, platformLabel } from "../lib/format";
  import { app } from "../lib/state.svelte";
  import { loginMissing, primaryAction } from "../lib/status";

  let { gameKey }: { gameKey: string } = $props();

  type Tab = "about" | "gallery" | "changelog" | "files";
  let detail = $state<GameDetail | null>(null);
  let error = $state<string | null>(null);
  let tab = $state<Tab>("about");
  let lightbox = $state<number | null>(null);
  let confirmUninstall = $state(false);
  let busy = $state(false);
  let showAllFiles = $state(false);

  $effect(() => {
    const key = gameKey;
    void app.revision;
    api
      .gameDetail(key)
      .then((d) => {
        if (key === gameKey) {
          detail = d;
          error = null;
        }
      })
      .catch((e) => {
        if (key !== gameKey) return;
        error = errorMessage(e);
        // Spiel ist aus dem Katalog verschwunden (z. B. Early Access nach dem Abmelden).
        if ((e as Partial<ApiError> | null)?.code === "not_found") detail = null;
      });
  });
  $effect(() => {
    void gameKey;
    tab = "about";
    showAllFiles = false;
  });

  const job = $derived(detail ? (app.jobFor(detail.key) ?? null) : null);
  const needsLogin = $derived(detail ? loginMissing(app.sources.find((s) => s.key === detail!.sourceKey)) : false);
  const action = $derived(detail ? primaryAction(detail, job, needsLogin) : null);
  const installed = $derived(!!detail?.installedVersion);
  const files = $derived(
    detail?.files ? [...detail.files.files].sort((a, b) => a.path.localeCompare(b.path)) : [],
  );
  const shownFiles = $derived(showAllFiles ? files : files.slice(0, 200));

  async function act(fn: () => Promise<unknown>) {
    busy = true;
    await app.run(fn);
    busy = false;
  }

  let checking = $state(false);
  async function checkUpdate() {
    if (!detail || checking) return;
    const key = detail.key;
    checking = true;
    const r = await app.run(() => api.checkUpdate(key));
    checking = false;
    if (!r) return;
    if (r.updateAvailable) {
      app.toast(
        "info",
        r.autoUpdate
          ? `Update auf ${r.targetVersion} gefunden – wird heruntergeladen.`
          : `Update auf ${r.targetVersion} verfügbar.`,
      );
    } else {
      app.toast("success", `Kein Update – ${r.installedVersion ?? "die installierte Version"} ist aktuell.`);
    }
    app.scheduleReload();
  }

  async function uninstall() {
    confirmUninstall = false;
    if (!detail) return;
    await act(() => api.uninstall(detail!.key));
    app.scheduleReload();
  }
</script>

{#if error && !detail}
  <section class="page narrow" data-testid="game-detail-error">
    <button class="btn quiet back-plain" type="button" onclick={() => app.navigate({ name: "library" })}>
      <Icon name="back" size={16} /> Bibliothek
    </button>
    <div class="empty">
      <Icon name="alert" size={26} />
      <h2>Spiel nicht gefunden</h2>
      <p class="muted">{error}</p>
    </div>
  </section>
{:else if detail}
  {@const d = detail}
  <article class="detail" data-testid="game-detail" data-game-key={d.key}>
    <div class="hero" aria-hidden="true">
      {#if d.banner}
        <Media src={d.banner} alt="" />
      {/if}
    </div>

    <div class="content">
      <button class="btn back" type="button" onclick={() => app.navigate({ name: "library" })} data-testid="detail-back">
        <Icon name="back" size={16} /> Bibliothek
      </button>

      <header class="intro">
        <div class="icon">
          <Media src={d.icon} alt="" placeholder={d.title} />
        </div>
        <div class="intro-text">
          {#if d.logo}
            <img class="logo" src={d.logo} alt={d.title} />
            <h1 class="sr-only" data-testid="game-title">{d.title}</h1>
          {:else}
            <h1 data-testid="game-title">{d.title}</h1>
          {/if}
          <div class="by muted">
            {#if d.developer}<span>{d.developer}</span><span class="dot">·</span>{/if}
            <span>{d.sourceName}</span>
            {#if d.earlyAccess}
              <span class="chip accent" title="Nur für freigeschaltete Konten sichtbar" data-testid="game-early-access">Early Access</span>
            {/if}
          </div>
          {#if d.summary}<p class="summary">{d.summary}</p>{/if}
        </div>
      </header>

      <div class="actions">
        {#if action === "install"}
          <button class="btn primary large" type="button" disabled={busy} onclick={() => act(() => api.install(d.key))} data-testid="action-install">
            <Icon name="download" size={17} /> Installieren
          </button>
        {:else if action === "update"}
          <button class="btn primary large" type="button" disabled={busy} onclick={() => act(() => api.update(d.key))} data-testid="action-update">
            <Icon name="download" size={17} /> Aktualisieren
          </button>
          <button class="btn large" type="button" disabled={busy} onclick={() => act(() => api.launch(d.key))} data-testid="action-play">
            <Icon name="play" size={15} /> Spielen
          </button>
        {:else if action === "play"}
          <button class="btn primary large" type="button" disabled={busy} onclick={() => act(() => api.launch(d.key))} data-testid="action-play">
            <Icon name="play" size={15} /> Spielen
          </button>
        {:else if action === "running"}
          <button class="btn large running" type="button" disabled data-testid="action-running">
            <span class="pulse"></span> {d.stopping ? "Wird beendet …" : "Läuft"}
          </button>
          <button class="btn large stop" type="button" disabled={busy || d.stopping} onclick={() => act(() => api.stop(d.key))} data-testid="action-stop" title="Spiel beenden (es darf vorher noch speichern)">
            <Icon name="stop" size={15} /> Beenden
          </button>
        {:else if action === "login"}
          <button class="btn primary large" type="button" onclick={() => app.navigate({ name: "settings", section: "accounts" })} data-testid="action-login">
            <Icon name="user" size={16} /> Anmelden
          </button>
        {:else if action === "unsupported"}
          <button class="btn large" type="button" disabled data-testid="action-unsupported">Für dein System nicht verfügbar</button>
        {:else if action === "unavailable"}
          <button class="btn large" type="button" disabled data-testid="action-unavailable">Nicht mehr verfügbar</button>
        {/if}

        {#if installed && !job && action !== "running"}
          <div class="secondary">
            <button class="btn quiet" type="button" onclick={() => act(() => api.openInstallDir(d.key))} data-testid="action-open-folder">
              <Icon name="folder" size={16} /> Ordner öffnen
            </button>
            <button class="btn quiet" type="button" disabled={busy || checking} onclick={checkUpdate} data-testid="action-check-update">
              <Icon name="refresh" size={16} /> {checking ? "Suche …" : "Nach Updates suchen"}
            </button>
            <button class="btn quiet" type="button" disabled={busy} onclick={() => act(() => api.verify(d.key))} data-testid="action-verify">
              <Icon name="shield" size={16} /> Dateien prüfen
            </button>
            <button class="btn quiet danger" type="button" disabled={busy} onclick={() => (confirmUninstall = true)} data-testid="action-uninstall">
              <Icon name="trash" size={16} /> Deinstallieren
            </button>
          </div>
        {/if}

        {#if installed && !job}
          <div class="facts muted tabular">
            <span>Version {d.installedVersion}</span>
            <span>{formatPlaytime(d.playtimeSecs)}</span>
          </div>
        {/if}
      </div>

      {#if job}
        <div class="download"><DownloadPanel {job} /></div>
      {/if}

      {#if d.manifestError && !d.needsAuth}
        <p class="notice error-text" data-testid="manifest-error">Spieldaten der Source sind fehlerhaft: {d.manifestError}</p>
      {:else if d.needsAuth}
        <p class="notice muted">Für dieses Spiel ist eine Anmeldung bei „{d.sourceName}“ nötig.</p>
      {/if}

      <div class="tabs" role="tablist" aria-label="Abschnitte">
        <button role="tab" type="button" aria-selected={tab === "about"} class:active={tab === "about"} onclick={() => (tab = "about")} data-testid="tab-about">Über</button>
        <button role="tab" type="button" aria-selected={tab === "gallery"} class:active={tab === "gallery"} onclick={() => (tab = "gallery")} data-testid="tab-gallery" disabled={d.gallery.length === 0}>
          Galerie{#if d.gallery.length}<span class="n">{d.gallery.length}</span>{/if}
        </button>
        <button role="tab" type="button" aria-selected={tab === "changelog"} class:active={tab === "changelog"} onclick={() => (tab = "changelog")} data-testid="tab-changelog">Update-Log</button>
        <button role="tab" type="button" aria-selected={tab === "files"} class:active={tab === "files"} onclick={() => (tab = "files")} data-testid="tab-files">Dateien</button>
      </div>

      <div class="panel" role="tabpanel">
        {#if tab === "about"}
          <div class="about" data-testid="panel-about">
            <div class="about-main">
              {#if d.description}
                <Markdown source={d.description} testid="game-description" />
              {:else}
                <p class="muted">{d.summary ?? "Keine Beschreibung vorhanden."}</p>
              {/if}
            </div>
            <aside class="about-side">
              {#if d.tags.length}
                <div class="tags">
                  {#each d.tags as t (t)}<span class="chip">{t}</span>{/each}
                </div>
              {/if}
              <dl>
                {#if d.targetVersion}<dt>Aktuelle Version</dt><dd class="tabular">{d.targetVersion}</dd>{/if}
                {#if d.installedVersion}<dt>Installiert</dt><dd class="tabular">{d.installedVersion}</dd>{/if}
                {#if d.lastPlayed}<dt>Zuletzt gespielt</dt><dd>{formatDate(d.lastPlayed)}</dd>{/if}
                <dt>Source</dt><dd>{d.sourceName}</dd>
              </dl>
              {#if d.links.length || d.website}
                <div class="links">
                  {#if d.website}
                    <button class="link" type="button" onclick={() => api.openExternal(d.website!)}><Icon name="external" size={14} /> Website</button>
                  {/if}
                  {#each d.links as l (l.url)}
                    <button class="link" type="button" onclick={() => api.openExternal(l.url)}><Icon name="external" size={14} /> {l.label}</button>
                  {/each}
                </div>
              {/if}
            </aside>
          </div>
        {:else if tab === "gallery"}
          <div class="gallery" data-testid="panel-gallery">
            {#each d.gallery as item, i (item.url + i)}
              <button class="shot" type="button" onclick={() => (lightbox = i)} data-testid="gallery-item" aria-label={item.caption ?? `Bild ${i + 1}`}>
                <Media src={item.thumbnail} alt={item.caption ?? ""} />
                {#if item.kind === "video"}<span class="play"><Icon name="play" size={20} /></span>{/if}
              </button>
            {/each}
          </div>
        {:else if tab === "changelog"}
          <div class="changelog" data-testid="panel-changelog">
            {#each d.versions as v (v.version)}
              <section class="version" class:current={v.installed} data-testid="changelog-version" data-version={v.version}>
                <header>
                  <h3 class="tabular">{v.version}</h3>
                  {#if v.title}<span class="vtitle">{v.title}</span>{/if}
                  {#if v.channel !== "stable"}<span class="chip warning">{v.channel}</span>{/if}
                  {#if v.installed}<span class="chip accent" data-testid="changelog-installed">Installiert</span>{/if}
                  {#if v.releasedAt}<span class="date faint">{formatDate(v.releasedAt)}</span>{/if}
                </header>
                {#if v.changelog}
                  <Markdown source={v.changelog} />
                {:else}
                  <p class="faint">Keine Angaben zu dieser Version.</p>
                {/if}
              </section>
            {:else}
              <p class="muted">Keine Versionen bekannt.</p>
            {/each}
          </div>
        {:else if tab === "files"}
          <div class="files" data-testid="panel-files">
            {#if d.files}
              <dl class="file-facts">
                <div><dt>Version</dt><dd class="tabular">{d.files.version}</dd></div>
                <div><dt>Plattform</dt><dd>{platformLabel(d.files.platform)}</dd></div>
                <div><dt>Gesamtgröße</dt><dd class="tabular" data-testid="files-total">{formatBytes(d.files.totalSize)}</dd></div>
                {#if d.files.origin === "target" && d.files.mode === "archive"}
                  <div><dt>Download</dt><dd class="tabular">{formatBytes(d.files.downloadSize)} (Archiv)</dd></div>
                {/if}
                <div class="wide">
                  <dt>Installationsordner</dt>
                  <dd class="path" data-testid="files-install-dir">{d.files.installDir ?? app.settings?.installDir ?? "–"}</dd>
                </div>
              </dl>
              {#if files.length}
                <table>
                  <thead><tr><th>Datei</th><th class="num">Größe</th></tr></thead>
                  <tbody>
                    {#each shownFiles as f (f.path)}
                      <tr data-testid="file-row"><td class="path">{f.path}</td><td class="num tabular">{formatBytes(f.size)}</td></tr>
                    {/each}
                  </tbody>
                </table>
                {#if files.length > shownFiles.length}
                  <button class="btn quiet more" type="button" onclick={() => (showAllFiles = true)}>
                    Alle {files.length} Dateien anzeigen
                  </button>
                {/if}
              {:else}
                <p class="muted">Die Dateiliste ist erst nach der Installation bekannt (Archiv).</p>
              {/if}
            {:else}
              <p class="muted">Für {platformLabel(d.platform)} gibt es keine Dateien.</p>
            {/if}
          </div>
        {/if}
      </div>
    </div>
  </article>

  {#if lightbox !== null}
    <Lightbox items={d.gallery} bind:index={lightbox} onclose={() => (lightbox = null)} />
  {/if}
  {#if confirmUninstall}
    <ConfirmDialog
      title="{d.title} deinstallieren?"
      message="Alle vom Launcher installierten Dateien werden gelöscht. Eigene Dateien im Spielordner (z. B. Spielstände) bleiben erhalten."
      confirmLabel="Deinstallieren"
      danger
      onconfirm={uninstall}
      oncancel={() => (confirmUninstall = false)}
    />
  {/if}
{:else}
  <div class="loading" aria-busy="true"></div>
{/if}

<style>
  .detail {
    position: relative;
  }
  .hero {
    position: absolute;
    inset: 0 0 auto 0;
    height: 380px;
    overflow: hidden;
    -webkit-mask-image: linear-gradient(to bottom, #000 35%, transparent 100%);
    mask-image: linear-gradient(to bottom, #000 35%, transparent 100%);
    opacity: 0.95;
  }
  .content {
    position: relative;
    max-width: 1120px;
    margin: 0 auto;
    padding: 20px 40px 72px;
  }
  .back {
    height: 32px;
    padding: 0 12px;
    background: color-mix(in srgb, var(--bg) 82%, transparent);
    border-color: color-mix(in srgb, var(--border-strong) 70%, transparent);
    backdrop-filter: blur(6px);
  }
  .back-plain {
    margin-bottom: 12px;
  }
  .intro {
    display: flex;
    align-items: flex-end;
    gap: 22px;
    margin-top: 170px;
  }
  .icon {
    flex: none;
    width: 96px;
    height: 96px;
    border-radius: 20px;
    overflow: hidden;
    border: 1px solid var(--border);
    background: var(--bg);
  }
  .intro-text {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .logo {
    max-height: 72px;
    max-width: 420px;
    object-fit: contain;
    object-position: left bottom;
  }
  h1 {
    font-size: 30px;
    letter-spacing: -0.02em;
  }
  .by {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 13px;
  }
  .dot {
    color: var(--text-faint);
  }
  .summary {
    margin-top: 4px;
    color: var(--text-muted);
    max-width: 70ch;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    margin-top: 28px;
  }
  .secondary {
    display: flex;
    gap: 2px;
    margin-left: 6px;
  }
  .facts {
    margin-left: auto;
    display: flex;
    gap: 18px;
    font-size: 13px;
  }
  .running {
    color: var(--success);
    opacity: 1 !important;
  }
  .stop {
    color: var(--danger);
  }
  .pulse {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--success);
  }
  .download {
    margin-top: 20px;
    max-width: 720px;
  }
  .notice {
    margin-top: 16px;
    font-size: 13px;
  }
  .tabs {
    display: flex;
    gap: 4px;
    margin-top: 40px;
    border-bottom: 1px solid var(--border);
  }
  .tabs button {
    position: relative;
    border: 0;
    background: none;
    padding: 10px 12px 12px;
    color: var(--text-muted);
    font-weight: 500;
    cursor: pointer;
    display: inline-flex;
    gap: 6px;
    align-items: center;
  }
  .tabs button:disabled {
    color: var(--text-faint);
    cursor: default;
  }
  .tabs button:hover:not(:disabled) {
    color: var(--text);
  }
  .tabs button.active {
    color: var(--text);
  }
  .tabs button.active::after {
    content: "";
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: -1px;
    height: 2px;
    border-radius: 2px;
    background: var(--accent);
  }
  .n {
    font-size: 12px;
    color: var(--text-faint);
  }
  .panel {
    padding-top: 28px;
  }
  .about {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 260px;
    gap: 48px;
  }
  .about-side {
    display: flex;
    flex-direction: column;
    gap: 20px;
    font-size: 13px;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  dl {
    margin: 0;
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 8px 16px;
  }
  dt {
    color: var(--text-faint);
  }
  dd {
    margin: 0;
  }
  .links {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: 0;
    background: none;
    padding: 0;
    color: var(--accent);
    cursor: pointer;
    text-align: left;
  }
  .link:hover {
    text-decoration: underline;
  }
  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 14px;
  }
  .shot {
    position: relative;
    aspect-ratio: 16 / 9;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
    cursor: zoom-in;
    background: var(--bg-subtle);
    transition: border-color 140ms var(--ease);
  }
  .shot:hover {
    border-color: var(--accent-border);
  }
  .play {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: #fff;
  }
  .changelog {
    display: flex;
    flex-direction: column;
    gap: 36px;
    max-width: 760px;
  }
  .version header {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    margin-bottom: 12px;
  }
  .version h3 {
    font-size: 17px;
  }
  .vtitle {
    font-weight: 500;
  }
  .date {
    margin-left: auto;
    font-size: 13px;
  }
  .version.current {
    padding-left: 16px;
    border-left: 2px solid var(--accent);
  }
  .file-facts {
    display: grid;
    grid-template-columns: repeat(4, auto);
    justify-content: start;
    gap: 16px 40px;
    margin-bottom: 24px;
  }
  .file-facts div {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .file-facts .wide {
    grid-column: 1 / -1;
  }
  .path {
    font-family: var(--mono);
    font-size: 12.5px;
    word-break: break-all;
  }
  table {
    width: 100%;
    max-width: 860px;
    border-collapse: collapse;
    font-size: 13px;
  }
  th {
    text-align: left;
    font-weight: 500;
    color: var(--text-faint);
    padding: 8px 0;
    border-bottom: 1px solid var(--border);
  }
  td {
    padding: 7px 0;
    border-bottom: 1px solid var(--border);
  }
  .num {
    text-align: right;
    white-space: nowrap;
    padding-left: 24px;
  }
  .more {
    margin-top: 12px;
  }
  .page.narrow {
    max-width: 760px;
    margin: 0 auto;
    padding: 32px 40px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 80px 0;
    color: var(--text-faint);
    text-align: center;
  }
  .empty h2 {
    color: var(--text);
    font-size: 17px;
  }
  .loading {
    min-height: 60vh;
  }
</style>
