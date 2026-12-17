<script lang="ts">
  import { tick } from "svelte";
  import { expoOut } from "svelte/easing";
  import { fade, fly } from "svelte/transition";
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

  // Gleitender Unterstrich unter dem aktiven Tab.
  let tabsEl: HTMLDivElement | undefined = $state();
  let ink = $state<{ x: number; w: number } | null>(null);
  $effect(() => {
    void tab;
    void detail;
    tick().then(() => {
      const el = tabsEl?.querySelector<HTMLElement>("[aria-selected='true']");
      ink = el ? { x: el.offsetLeft + 12, w: el.offsetWidth - 24 } : null;
    });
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
      <Icon name="back" size={16} /> Startseite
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
    <header class="hero">
      <div class="hero-content">
        <div class="intro">
          <div class="intro-text">
            <div class="by" in:fly|global={{ y: 12, duration: 700, easing: expoOut }}>
              <span class="icon"><Media src={d.icon} alt="" placeholder={d.title} /></span>
              {#if d.developer}<span>{d.developer}</span><span class="dot">·</span>{/if}
              <span>{d.sourceName}</span>
              {#if d.earlyAccess}
                <span class="ea" title="Nur für freigeschaltete Konten sichtbar" data-testid="game-early-access">Early Access</span>
              {/if}
            </div>
            <div class="title-wrap" in:fly|global={{ y: 26, duration: 900, delay: 50, easing: expoOut }}>
              {#if d.logo}
                <img class="logo" src={d.logo} alt={d.title} />
                <h1 class="sr-only" data-testid="game-title">{d.title}</h1>
              {:else}
                <h1 class="display-title" data-testid="game-title">{d.title}</h1>
              {/if}
            </div>
            {#if d.summary}<p class="summary" in:fly|global={{ y: 18, duration: 900, delay: 120, easing: expoOut }}>{d.summary}</p>{/if}
          </div>
        </div>

        <div class="actions" in:fly|global={{ y: 14, duration: 900, delay: 190, easing: expoOut }}>
          {#if action === "install"}
            <button class="btn primary play" type="button" disabled={busy} onclick={() => act(() => api.install(d.key))} data-testid="action-install">
              <Icon name="download" size={18} /> Installieren
            </button>
          {:else if action === "update"}
            <button class="btn primary play" type="button" disabled={busy} onclick={() => act(() => api.update(d.key))} data-testid="action-update">
              <Icon name="download" size={18} /> Aktualisieren
            </button>
            <button class="btn glass play" type="button" disabled={busy} onclick={() => act(() => api.launch(d.key))} data-testid="action-play">
              <Icon name="play" size={16} /> Spielen
            </button>
          {:else if action === "play"}
            <button class="btn primary play" type="button" disabled={busy} onclick={() => act(() => api.launch(d.key))} data-testid="action-play">
              <Icon name="play" size={16} /> Spielen
            </button>
          {:else if action === "running"}
            <button class="btn glass play running" type="button" disabled data-testid="action-running">
              <span class="pulse"></span> {d.stopping ? "Wird beendet …" : "Läuft"}
            </button>
            <button class="btn glass play stop" type="button" disabled={busy || d.stopping} onclick={() => act(() => api.stop(d.key))} data-testid="action-stop" title="Spiel beenden (es darf vorher noch speichern)">
              <Icon name="stop" size={15} /> Beenden
            </button>
          {:else if action === "login"}
            <button class="btn primary play" type="button" onclick={() => app.openSettings("accounts")} data-testid="action-login">
              <Icon name="user" size={17} /> Anmelden
            </button>
          {:else if action === "unsupported"}
            <button class="btn glass play" type="button" disabled data-testid="action-unsupported">Für dein System nicht verfügbar</button>
          {:else if action === "unavailable"}
            <button class="btn glass play" type="button" disabled data-testid="action-unavailable">Nicht mehr verfügbar</button>
          {/if}

          {#if installed && !job && action !== "running"}
            <div class="secondary">
              <button class="btn glass icon" type="button" title="Ordner öffnen" aria-label="Ordner öffnen" onclick={() => act(() => api.openInstallDir(d.key))} data-testid="action-open-folder">
                <Icon name="folder" size={18} />
              </button>
              <button class="btn glass icon" type="button" title={checking ? "Suche …" : "Nach Updates suchen"} aria-label="Nach Updates suchen" disabled={busy || checking} onclick={checkUpdate} data-testid="action-check-update">
                <span class:spin={checking}><Icon name="refresh" size={18} /></span>
              </button>
              <button class="btn glass icon" type="button" title="Dateien prüfen" aria-label="Dateien prüfen" disabled={busy} onclick={() => act(() => api.verify(d.key))} data-testid="action-verify">
                <Icon name="shield" size={18} />
              </button>
              <button class="btn glass icon danger" type="button" title="Deinstallieren" aria-label="Deinstallieren" disabled={busy} onclick={() => (confirmUninstall = true)} data-testid="action-uninstall">
                <Icon name="trash" size={18} />
              </button>
            </div>
          {/if}

          {#if installed && !job}
            <dl class="facts tabular">
              <div><dt>Version</dt><dd>{d.installedVersion}</dd></div>
              <div><dt>Spielzeit</dt><dd>{formatPlaytime(d.playtimeSecs)}</dd></div>
            </dl>
          {/if}
        </div>
      </div>
    </header>

    <div class="sheet" in:fly|global={{ y: 40, duration: 1000, delay: 160, easing: expoOut }}>
    <div class="content">
      {#if job}
        <div class="download"><DownloadPanel {job} /></div>
      {/if}

      {#if d.manifestError && !d.needsAuth}
        <p class="notice error-text" data-testid="manifest-error">Spieldaten der Source sind fehlerhaft: {d.manifestError}</p>
      {:else if d.needsAuth}
        <p class="notice muted">Für dieses Spiel ist eine Anmeldung bei „{d.sourceName}“ nötig.</p>
      {/if}

      <div class="tabs" role="tablist" aria-label="Abschnitte" bind:this={tabsEl}>
        {#if ink}<span class="ink" style:transform="translateX({ink.x}px)" style:width="{ink.w}px" aria-hidden="true"></span>{/if}
        <button role="tab" type="button" aria-selected={tab === "about"} class:active={tab === "about"} onclick={() => (tab = "about")} data-testid="tab-about">Über</button>
        <button role="tab" type="button" aria-selected={tab === "gallery"} class:active={tab === "gallery"} onclick={() => (tab = "gallery")} data-testid="tab-gallery" disabled={d.gallery.length === 0}>
          Galerie{#if d.gallery.length}<span class="n">{d.gallery.length}</span>{/if}
        </button>
        <button role="tab" type="button" aria-selected={tab === "changelog"} class:active={tab === "changelog"} onclick={() => (tab = "changelog")} data-testid="tab-changelog">Update-Log</button>
        <button role="tab" type="button" aria-selected={tab === "files"} class:active={tab === "files"} onclick={() => (tab = "files")} data-testid="tab-files">Dateien</button>
      </div>

      {#key tab}
      <div class="panel" role="tabpanel" in:fade={{ duration: 260, easing: expoOut }}>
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
                {#if item.kind === "video"}<span class="vplay"><Icon name="play" size={20} /></span>{/if}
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
      {/key}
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
    position: relative;
    min-height: clamp(440px, 74vh, 760px);
    display: flex;
    align-items: flex-end;
    color: var(--on-art);
  }
  .hero-content {
    width: 100%;
    padding: calc(var(--titlebar) + 40px) 64px 44px;
    display: flex;
    flex-direction: column;
    gap: 28px;
  }
  .intro-text {
    min-width: 0;
    max-width: 680px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .logo {
    max-height: 120px;
    max-width: 460px;
    object-fit: contain;
    object-position: left bottom;
    filter: drop-shadow(0 6px 24px rgba(0, 0, 0, 0.45));
  }
  h1 {
    font-size: clamp(56px, 7vw, 100px);
    text-shadow: 0 6px 40px rgba(0, 0, 0, 0.35);
  }
  .by {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    font-size: 12.5px;
    font-weight: 500;
    letter-spacing: 0.02em;
    color: var(--on-art-muted);
  }
  .icon {
    width: 26px;
    height: 26px;
    flex: none;
    border-radius: 6px;
    overflow: hidden;
    box-shadow: 0 0 0 1px rgba(255, 255, 255, 0.18);
  }
  .icon :global(.ph span) {
    font-size: 12px;
  }
  .dot {
    color: rgba(244, 246, 248, 0.4);
  }
  .ea {
    margin-left: 4px;
    padding: 2px 7px;
    border: 1px solid var(--accent);
    border-radius: 3px;
    color: var(--accent);
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .summary {
    color: var(--on-art-muted);
    font-size: 15.5px;
    line-height: 1.55;
    max-width: 54ch;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .secondary {
    display: flex;
    gap: 8px;
    margin-left: 6px;
  }
  .secondary .btn {
    width: 56px;
    height: 56px;
    border-radius: 4px;
  }
  .secondary .danger:hover:not(:disabled) {
    color: #ff8a80;
  }
  .facts {
    margin: 0 0 0 auto;
    display: flex;
    gap: 28px;
  }
  .facts div {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .facts dt {
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--on-art-faint);
  }
  .facts dd {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }
  .running {
    opacity: 1 !important;
  }
  .stop {
    color: #ff8a80;
  }
  .pulse {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: #4cc38a;
    box-shadow: 0 0 0 4px rgba(76, 195, 138, 0.25);
  }
  .spin {
    display: inline-flex;
    animation: spin 900ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  /* Inhaltsbereich, der beim Scrollen über das Spielbild gleitet. */
  .sheet {
    position: relative;
    min-height: 60vh;
    background: color-mix(in srgb, var(--bg) 94%, transparent);
    backdrop-filter: blur(30px) saturate(1.2);
    border-top: 1px solid color-mix(in srgb, var(--border-strong) 70%, transparent);
  }
  .content {
    position: relative;
    max-width: 1320px;
    padding: 8px 64px 72px;
  }
  .download {
    margin-bottom: 8px;
    max-width: 720px;
  }
  .notice {
    margin-top: 16px;
    font-size: 13px;
  }
  .tabs {
    position: relative;
    display: flex;
    gap: 4px;
    margin-top: 8px;
    border-bottom: 1px solid var(--border);
  }
  .ink {
    position: absolute;
    left: 0;
    bottom: -1px;
    height: 2px;
    border-radius: 2px;
    background: var(--accent);
    transition:
      transform 450ms var(--ease-out),
      width 450ms var(--ease-out);
  }
  .tabs button {
    position: relative;
    border: 0;
    background: none;
    padding: 16px 12px 15px;
    color: var(--text-muted);
    font-weight: 500;
    font-size: 14px;
    transition: color 200ms var(--ease);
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
  .vplay {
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
    padding: calc(var(--titlebar) + 28px) 40px 32px;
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
