<script lang="ts">
  import { cubicIn, expoOut } from "svelte/easing";
  import { fade, fly, scale } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";
  import { api, type Theme } from "../lib/api";
  import { platformLabel } from "../lib/format";
  import { app, type SettingsSection } from "../lib/state.svelte";
  import { updater } from "../lib/updater.svelte";
  import AccountPanel from "./settings/AccountPanel.svelte";
  import SourcesSection from "./settings/SourcesSection.svelte";

  // Einstellungen als Popup: links die Bereiche, rechts immer genau einer.
  const SECTIONS: { id: SettingsSection; label: string; icon: string; lead: string }[] = [
    { id: "sources", label: "Sources", icon: "server", lead: "Server, die Spiele anbieten. Jede:r kann eine eigene betreiben." },
    { id: "accounts", label: "Konten", icon: "user", lead: "Anmeldedaten liegen im Schlüsselbund deines Systems und gehen nur an die jeweilige Source." },
    { id: "install", label: "Installation", icon: "download", lead: "Wo und wie Spiele installiert und aktualisiert werden." },
    { id: "appearance", label: "Darstellung", icon: "palette", lead: "Wie der Launcher aussieht." },
    { id: "about", label: "Über", icon: "info", lead: "Version und Launcher-Updates." },
  ];
  const current = $derived(SECTIONS.find((s) => s.id === app.settingsSection) ?? SECTIONS[0]);

  const authSources = $derived(app.sources.filter((s) => s.enabled && s.auth.mode !== "none"));

  let dialog: HTMLDivElement | undefined = $state();
  $effect(() => {
    const prev = document.activeElement;
    dialog?.focus();
    return () => {
      if (prev instanceof HTMLElement) prev.focus();
    };
  });
  let body: HTMLDivElement | undefined = $state();
  $effect(() => {
    void app.settingsSection;
    body?.scrollTo({ top: 0 });
  });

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

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -->
<div
  class="backdrop"
  role="presentation"
  onclick={(e) => e.target === e.currentTarget && app.closeSettings()}
  in:fade|global={{ duration: 260, easing: expoOut }}
  out:fade|global={{ duration: 180, easing: cubicIn }}
>
  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="settings-title"
    tabindex="-1"
    bind:this={dialog}
    onkeydown={(e) => e.key === "Escape" && app.closeSettings()}
    data-testid="settings"
    in:scale|global={{ start: 0.96, duration: 420, easing: expoOut }}
    out:scale|global={{ start: 0.97, duration: 160, easing: cubicIn }}
  >
    <nav class="side" aria-label="Einstellungen">
      <h1 class="eyebrow">Einstellungen</h1>
      {#each SECTIONS as s (s.id)}
        <button type="button" class:active={current.id === s.id} onclick={() => (app.settingsSection = s.id)} data-testid="settings-nav-{s.id}">
          <Icon name={s.icon} size={17} />
          {s.label}
        </button>
      {/each}
      <p class="version faint tabular">Vibe Games {app.info?.version ?? ""}</p>
    </nav>

    <div class="content">
      <header class="head">
        {#key current.id}
          <div in:fly={{ x: -8, duration: 380, easing: expoOut }}>
            <h2 id="settings-title">{current.label}</h2>
            <p class="lead muted">{current.lead}</p>
          </div>
        {/key}
        <button class="btn quiet icon close" type="button" aria-label="Schließen" onclick={() => app.closeSettings()} data-testid="settings-close">
          <Icon name="x" size={18} />
        </button>
      </header>

      <div class="body" bind:this={body}>
        {#key current.id}
        <div in:fly={{ y: 10, duration: 420, easing: expoOut }}>
        {#if current.id === "sources"}
          <section data-testid="settings-section-sources">
            <SourcesSection />
          </section>
        {:else if current.id === "accounts"}
          <section data-testid="settings-section-accounts">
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
        {:else if current.id === "install"}
          <section data-testid="settings-section-install">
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
        {:else if current.id === "appearance"}
          <section data-testid="settings-section-appearance">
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
        {:else}
          <section data-testid="settings-section-about">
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
        {/if}
        </div>
        {/key}
      </div>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: grid;
    place-items: center;
    padding: 48px 32px 32px;
    background: rgba(4, 5, 7, 0.62);
    backdrop-filter: blur(6px);
  }
  .dialog {
    width: min(960px, 100%);
    height: min(680px, 100%);
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    border-radius: 12px;
    overflow: hidden;
    background: var(--bg);
    border: 1px solid var(--border-strong);
    box-shadow: 0 30px 80px -20px rgba(0, 0, 0, 0.7);
    outline: none;
  }
  .side {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 22px 12px 16px;
    background: var(--sidebar);
    border-right: 1px solid var(--border);
  }
  .side h1 {
    color: var(--text-faint);
    padding: 0 10px;
    margin-bottom: 12px;
  }
  .side button {
    display: flex;
    align-items: center;
    gap: 11px;
    text-align: left;
    border: 0;
    background: none;
    padding: 9px 10px;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font-weight: 600;
    font-size: 13.5px;
    cursor: pointer;
    position: relative;
    transition:
      background-color 200ms var(--ease),
      color 200ms var(--ease);
  }
  .side button:hover {
    color: var(--text);
    background: var(--sidebar-hover);
  }
  .side button.active {
    color: var(--text);
    background: var(--sidebar-active);
  }
  .side button.active::before {
    content: "";
    position: absolute;
    left: -12px;
    top: 8px;
    bottom: 8px;
    width: 3px;
    border-radius: 0 3px 3px 0;
    background: var(--accent);
  }
  .side button.active :global(svg) {
    color: var(--accent);
  }
  .version {
    margin-top: auto;
    padding: 0 10px;
    font-size: 12px;
  }
  .content {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    padding: 24px 28px 18px;
    border-bottom: 1px solid var(--border);
  }
  .head h2 {
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.02em;
  }
  .lead {
    margin-top: 4px;
    font-size: 13px;
  }
  .close {
    margin: -6px -10px 0 0;
  }
  .body {
    flex: 1;
    overflow-y: auto;
    padding: 24px 28px 32px;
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
