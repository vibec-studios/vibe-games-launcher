<script lang="ts">
  import ConfirmDialog from "../../components/ConfirmDialog.svelte";
  import Icon from "../../components/Icon.svelte";
  import Media from "../../components/Media.svelte";
  import { api, errorMessage, type SourceInfo, type SourcePreview } from "../../lib/api";
  import { app } from "../../lib/state.svelte";

  let url = $state("");
  let preview = $state<SourcePreview | null>(null);
  let previewError = $state<string | null>(null);
  let checking = $state(false);
  let adding = $state(false);
  let removing = $state<SourceInfo | null>(null);

  const STATUS: Record<string, { text: string; tone: string }> = {
    ok: { text: "Verbunden", tone: "" },
    loading: { text: "Lädt …", tone: "" },
    offline: { text: "Offline", tone: "warning" },
    error: { text: "Nicht erreichbar", tone: "danger" },
    incompatible: { text: "Neuerer Launcher nötig", tone: "danger" },
    disabled: { text: "Deaktiviert", tone: "" },
  };
  const AUTH: Record<string, string> = {
    none: "Öffentlich",
    account: "Mit Konto",
    key: "Mit Zugangsschlüssel",
  };

  const hasDisabledDefault = $derived(app.sources.some((s) => s.isDefault && !s.enabled));

  async function check(e?: Event) {
    e?.preventDefault();
    if (!url.trim()) return;
    checking = true;
    preview = null;
    previewError = null;
    try {
      preview = await api.previewSource(url.trim());
    } catch (err) {
      previewError = errorMessage(err);
    } finally {
      checking = false;
    }
  }

  async function add() {
    if (!preview) return;
    adding = true;
    const ok = await app.run(() => api.addSource(preview!.url), `„${preview.name}“ wurde hinzugefügt`);
    adding = false;
    if (ok) {
      url = "";
      preview = null;
      await app.loadSources();
    }
  }

  async function remove(s: SourceInfo) {
    removing = null;
    await app.run(() => api.removeSource(s.key), s.isDefault ? `„${s.name}“ wurde deaktiviert` : `„${s.name}“ wurde entfernt`);
    await app.loadSources();
  }
</script>

<div class="list">
  {#each app.sources as s (s.key)}
    <div class="source card" class:disabled={!s.enabled} data-testid="source-item" data-source-url={s.url} data-status={s.status}>
      <div class="sicon"><Media src={s.icon} alt="" placeholder={s.name} /></div>
      <div class="info">
        <div class="name-row">
          <span class="name">{s.name}</span>
          {#if s.isDefault}<span class="chip">Standard</span>{/if}
          {#if STATUS[s.status]?.tone || s.status === "disabled"}
            <span class="chip {STATUS[s.status].tone}" data-testid="source-status">{STATUS[s.status].text}</span>
          {/if}
        </div>
        <div class="url faint">{s.url}</div>
        {#if s.enabled && s.status !== "error" && s.status !== "incompatible"}
          <div class="sub muted">
            {s.gameCount} {s.gameCount === 1 ? "Spiel" : "Spiele"} · {AUTH[s.auth.mode]}
            {#if s.account} · angemeldet als {s.account.username}{/if}
          </div>
        {/if}
        {#if s.error && s.enabled}<div class="error-text">{s.error}</div>{/if}
      </div>
      <div class="actions">
        {#if s.enabled}
          <button class="btn quiet icon" type="button" title="Neu laden" aria-label="Neu laden" onclick={() => app.run(() => api.refreshSource(s.key))} data-testid="source-refresh">
            <Icon name="refresh" size={16} />
          </button>
        {/if}
        {#if s.isDefault}
          {#if s.enabled}
            <button class="btn quiet" type="button" onclick={() => (removing = s)} data-testid="source-disable">Deaktivieren</button>
          {:else}
            <button class="btn" type="button" onclick={() => app.run(() => api.setSourceEnabled(s.key, true))} data-testid="source-enable">Aktivieren</button>
          {/if}
        {:else}
          <button class="btn quiet danger" type="button" onclick={() => (removing = s)} data-testid="source-remove">Entfernen</button>
        {/if}
      </div>
    </div>
  {:else}
    <p class="muted">Keine Sources eingerichtet.</p>
  {/each}
</div>

{#if hasDisabledDefault}
  <button class="btn quiet restore" type="button" onclick={() => app.run(() => api.restoreDefaultSources(), "Standard-Sources wiederhergestellt")} data-testid="sources-restore-defaults">
    <Icon name="refresh" size={15} /> Standard-Sources wiederherstellen
  </button>
{/if}

<form class="add" onsubmit={check} data-testid="source-add-form">
  <label class="field grow">
    <span>Source hinzufügen</span>
    <input
      class="input"
      type="text"
      inputmode="url"
      placeholder="https://beispiel.de"
      bind:value={url}
      oninput={() => {
        preview = null;
        previewError = null;
      }}
      spellcheck="false"
      autocomplete="off"
      data-testid="source-add-input"
    />
  </label>
  <button class="btn" type="submit" disabled={checking || !url.trim()} data-testid="source-add-check">
    {checking ? "Prüfe …" : "Prüfen"}
  </button>
</form>

{#if previewError}
  <p class="error-text" data-testid="source-add-error">{previewError}</p>
{/if}

{#if preview}
  <div class="preview card" data-testid="source-preview">
    <div>
      <div class="name">{preview.name}</div>
      <div class="url faint">{preview.url}</div>
      {#if preview.description}<p class="muted desc">{preview.description}</p>{/if}
      <div class="sub muted">
        {preview.gameCount} {preview.gameCount === 1 ? "Spiel" : "Spiele"} · {AUTH[preview.authMode]}
        {#if preview.games.length}: {preview.games.join(", ")}{preview.gameCount > preview.games.length ? " …" : ""}{/if}
      </div>
    </div>
    <button class="btn primary" type="button" disabled={adding} onclick={add} data-testid="source-add-confirm">
      <Icon name="plus" size={16} /> Hinzufügen
    </button>
  </div>
{/if}

{#if removing}
  {@const r = removing}
  <ConfirmDialog
    title={r.isDefault ? `„${r.name}“ deaktivieren?` : `„${r.name}“ entfernen?`}
    message={r.isDefault
      ? "Die Spiele dieser Source verschwinden aus der Bibliothek. Installierte Spiele bleiben erhalten. Du kannst die Source jederzeit wieder aktivieren."
      : "Die Spiele dieser Source verschwinden aus der Bibliothek, gespeicherte Anmeldedaten werden gelöscht. Installierte Spiele bleiben erhalten."}
    confirmLabel={r.isDefault ? "Deaktivieren" : "Entfernen"}
    danger={!r.isDefault}
    onconfirm={() => remove(r)}
    oncancel={() => (removing = null)}
  />
{/if}

<style>
  .list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .source {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px 14px 14px 16px;
  }
  .source.disabled .info,
  .source.disabled .sicon {
    opacity: 0.6;
  }
  .sicon {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 9px;
    overflow: hidden;
    border: 1px solid var(--border);
  }
  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .name-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .name {
    font-weight: 600;
  }
  .url {
    font-size: 12.5px;
    word-break: break-all;
  }
  .sub {
    font-size: 12.5px;
  }
  .actions {
    display: flex;
    gap: 4px;
    align-items: center;
  }
  .restore {
    margin-top: 10px;
  }
  .add {
    display: flex;
    align-items: flex-end;
    gap: 8px;
    margin-top: 24px;
  }
  .grow {
    flex: 1;
  }
  .add .btn {
    height: 38px;
  }
  .error-text {
    margin-top: 8px;
  }
  .preview {
    margin-top: 12px;
    padding: 16px;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    border-color: var(--accent-border);
  }
  .desc {
    margin-top: 6px;
  }
</style>
