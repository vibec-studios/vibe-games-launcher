<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";
  import { api, type Theme } from "../lib/api";
  import { platformLabel } from "../lib/format";
  import { app } from "../lib/state.svelte";
  import { updater } from "../lib/updater.svelte";
  import AccountPanel from "./settings/AccountPanel.svelte";
  import SourcesSection from "./settings/SourcesSection.svelte";

  let { section }: { section?: string } = $props();

  const SECTIONS = [
    { id: "sources", label: "Sources" },
    { id: "accounts", label: "Konten" },
    { id: "install", label: "Installation" },
    { id: "appearance", label: "Darstellung" },
    { id: "about", label: "Über" },
  ];
  let activeSection = $state("sources");

  const authSources = $derived(app.sources.filter((s) => s.enabled && s.auth.mode !== "none"));

  $effect(() => {
    if (section) {
      requestAnimationFrame(() => jump(section));
    }
  });

  function jump(id: string) {
    activeSection = id;
    document.getElementById(`settings-${id}`)?.scrollIntoView({ block: "start" });
  }

  async function patch(p: Parameters<typeof api.updateSettings>[0]) {
    const s = await app.run(() => api.updateSettings(p));
    if (s) app.settings = s;
  }

  async function chooseDir() {
    const s = await app.run(() => api.chooseInstallDir());
    if (s) app.settings = s;
  }

  async function resetDir() {
    const s = await app.run(() => api.resetInstallDir());
    if (s) app.settings = s;
  }

  const THEMES: { id: Theme; label: string; icon: string }[] = [
    { id: "system", label: "System", icon: "monitor" },
    { id: "light", label: "Hell", icon: "sun" },
    { id: "dark", label: "Dunkel", icon: "moon" },
  ];
</script>

<div class="page" data-testid="settings">
  <nav class="side" aria-label="Einstellungen">
    <h1>Einstellungen</h1>
    {#each SECTIONS as s (s.id)}
      <button type="button" class:active={activeSection === s.id} onclick={() => jump(s.id)} data-testid="settings-nav-{s.id}">{s.label}</button>
    {/each}
  </nav>

  <div class="sections">
    <section id="settings-sources" data-testid="settings-section-sources">
      <h2>Sources</h2>
      <p class="lead muted">Sources sind Server, die Spiele anbieten. Jede:r kann eine eigene betreiben.</p>
      <SourcesSection />
    </section>

    <section id="settings-accounts" data-testid="settings-section-accounts">
      <h2>Konten</h2>
      <p class="lead muted">Anmeldedaten werden im Schlüsselbund deines Systems gespeichert und nur an die jeweilige Source gesendet.</p>
      {#if authSources.length}
        <div class="stack">
          {#each authSources as s (s.key)}
            <AccountPanel source={s} />
          {/each}
        </div>
      {:else}
        <p class="muted empty">Keine deiner Sources verlangt eine Anmeldung.</p>
      {/if}
    </section>

    <section id="settings-install" data-testid="settings-section-install">
      <h2>Installation</h2>
      {#if app.settings}
        <div class="rows card">
          <div class="row">
            <div class="label">
              <span>Installationsordner</span>
              <small class="faint">Gilt für neue Installationen.</small>
              <code class="path" data-testid="install-dir-path">{app.settings.installDir}</code>
            </div>
            <div class="controls">
              {#if !app.settings.installDirIsDefault}
                <button class="btn quiet" type="button" onclick={resetDir} data-testid="install-dir-reset">Standard</button>
              {/if}
              <button class="btn" type="button" onclick={chooseDir} data-testid="install-dir-choose">
                <Icon name="folder" size={15} /> Ändern …
              </button>
            </div>
          </div>
          <div class="row">
            <div class="label">
              <span>Kanal</span>
              <small class="faint">Beta-Versionen sind neuer, aber weniger getestet.</small>
            </div>
            <div class="segmented" role="radiogroup" aria-label="Kanal">
              <button type="button" role="radio" aria-checked={app.settings.channel === "stable"} class:active={app.settings.channel === "stable"} onclick={() => patch({ channel: "stable" })} data-testid="setting-channel-stable">Stabil</button>
              <button type="button" role="radio" aria-checked={app.settings.channel === "beta"} class:active={app.settings.channel === "beta"} onclick={() => patch({ channel: "beta" })} data-testid="setting-channel-beta">Beta</button>
            </div>
          </div>
          <div class="row">
            <div class="label">
              <span id="auto-update-label">Spiele automatisch aktualisieren</span>
              <small class="faint">Updates werden beim Start und alle 30 Minuten gesucht.</small>
            </div>
            <button
              type="button"
              role="switch"
              class="switch"
              aria-checked={app.settings.autoUpdate}
              aria-labelledby="auto-update-label"
              onclick={() => patch({ autoUpdate: !app.settings!.autoUpdate })}
              data-testid="setting-auto-update"
            >
              <span class="knob"></span>
            </button>
          </div>
        </div>
      {/if}
    </section>

    <section id="settings-appearance" data-testid="settings-section-appearance">
      <h2>Darstellung</h2>
      <div class="rows card">
        <div class="row">
          <div class="label"><span>Farbschema</span></div>
          <div class="segmented" role="radiogroup" aria-label="Farbschema">
            {#each THEMES as t (t.id)}
              <button type="button" role="radio" aria-checked={app.settings?.theme === t.id} class:active={app.settings?.theme === t.id} onclick={() => app.setTheme(t.id)} data-testid="setting-theme-{t.id}">
                <Icon name={t.icon} size={14} />
                {t.label}
              </button>
            {/each}
          </div>
        </div>
      </div>
    </section>

    <section id="settings-about" data-testid="settings-section-about">
      <h2>Über</h2>
      <div class="rows card">
        <div class="row">
          <div class="label">
            <span>Vibe Games <span class="tabular" data-testid="launcher-version">{app.info?.version ?? ""}</span></span>
            <small class="faint">{platformLabel(app.info?.platform ?? "")} · Daten in <code>{app.info?.dataDir}</code></small>
          </div>
          <div class="controls">
            {#if updater.status === "available"}
              <button class="btn primary" type="button" onclick={() => updater.install()} data-testid="launcher-install-update">
                Version {updater.version} installieren
              </button>
            {:else}
              <button class="btn" type="button" disabled={updater.status === "checking" || updater.status === "downloading"} onclick={() => updater.check()} data-testid="launcher-check-update">
                {updater.status === "checking" ? "Suche …" : "Nach Updates suchen"}
              </button>
            {/if}
          </div>
        </div>
        {#if updater.status === "current" || updater.status === "error" || updater.status === "downloading"}
          <div class="row status" data-testid="launcher-update-status">
            {#if updater.status === "current"}
              <span class="muted"><Icon name="check" size={14} /> Du hast die neueste Version.</span>
            {:else if updater.status === "error"}
              <span class="error-text">Update-Prüfung fehlgeschlagen: {updater.error}</span>
            {:else}
              <div class="dl"><span class="muted">Update wird geladen …</span><ProgressBar value={updater.progress} /></div>
            {/if}
          </div>
        {/if}
      </div>
      <p class="legal faint">© Vibe Craft Studios · Open Source unter der Apache-2.0-Lizenz</p>
    </section>
  </div>
</div>

<style>
  .page {
    max-width: 1080px;
    margin: 0 auto;
    padding: 32px 40px 96px;
    display: grid;
    grid-template-columns: 190px minmax(0, 1fr);
    gap: 56px;
  }
  .side {
    position: sticky;
    top: calc(var(--topbar) + 32px);
    align-self: start;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .side h1 {
    font-size: 20px;
    margin-bottom: 16px;
  }
  .side button {
    text-align: left;
    border: 0;
    background: none;
    padding: 7px 10px;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font-weight: 500;
    cursor: pointer;
  }
  .side button:hover {
    color: var(--text);
    background: var(--surface-hover);
  }
  .side button.active {
    color: var(--text);
    background: var(--bg-subtle);
  }
  .sections {
    display: flex;
    flex-direction: column;
    gap: 56px;
    padding-top: 4px;
  }
  section {
    scroll-margin-top: calc(var(--topbar) + 24px);
  }
  h2 {
    font-size: 17px;
    margin-bottom: 4px;
  }
  .lead {
    margin-bottom: 18px;
    font-size: 13px;
  }
  section > .rows,
  section > .empty {
    margin-top: 16px;
  }
  .stack {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .rows {
    display: flex;
    flex-direction: column;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    padding: 16px 18px;
  }
  .row + .row {
    border-top: 1px solid var(--border);
  }
  .label {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .label > span {
    font-weight: 500;
  }
  small {
    font-size: 12.5px;
  }
  .path,
  code {
    font-family: var(--mono);
    font-size: 12px;
    word-break: break-all;
  }
  .path {
    margin-top: 6px;
    color: var(--text-muted);
  }
  .controls {
    display: flex;
    gap: 6px;
    flex: none;
  }
  .segmented {
    display: inline-flex;
    padding: 3px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
    flex: none;
  }
  .segmented button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: 0;
    background: none;
    height: 28px;
    padding: 0 12px;
    border-radius: 5px;
    color: var(--text-muted);
    font-weight: 500;
    cursor: pointer;
  }
  .segmented button.active {
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 0 0 1px var(--border);
  }
  .switch {
    flex: none;
    width: 40px;
    height: 24px;
    border-radius: 999px;
    border: 1px solid var(--border-strong);
    background: var(--border);
    padding: 2px;
    cursor: pointer;
    transition: background-color 140ms var(--ease);
  }
  .switch .knob {
    display: block;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: #fff;
    border: 1px solid var(--border-strong);
    transition: transform 140ms var(--ease);
  }
  .switch[aria-checked="true"] {
    background: var(--accent);
    border-color: var(--accent);
  }
  .switch[aria-checked="true"] .knob {
    transform: translateX(16px);
    border-color: transparent;
  }
  .status span {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
  }
  .dl {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .legal {
    margin-top: 16px;
    font-size: 12.5px;
  }
</style>
