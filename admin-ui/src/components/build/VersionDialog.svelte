<script lang="ts">
  import Dialog from "../Dialog.svelte";
  import Field from "../Field.svelte";
  import Icon from "../Icon.svelte";
  import Switch from "../Switch.svelte";
  import MarkdownEditor from "../MarkdownEditor.svelte";
  import { api, errorMessage, type Version } from "../../lib/api";
  import { VERSION_PATTERN, toDateTimeLocal, fromDateTimeLocal } from "../../lib/format";

  let {
    open = $bindable(false),
    gameId,
    version = null,
    existing = [],
    onsaved,
  }: {
    open?: boolean;
    gameId: string;
    /** null = neue Version anlegen */
    version?: Version | null;
    existing?: string[];
    onsaved: (v: Version) => void;
  } = $props();

  let name = $state("");
  let title = $state("");
  let channelChoice = $state<"stable" | "beta" | "custom">("stable");
  let customChannel = $state("");
  let releasedAt = $state("");
  let changelog = $state("");
  let published = $state(false);
  let saving = $state(false);
  let error = $state<string | null>(null);

  // Formular beim Öffnen befüllen.
  let lastOpen = false;
  $effect(() => {
    if (open && !lastOpen) {
      const v = version;
      name = v?.version ?? "";
      title = v?.title ?? "";
      const ch = v?.channel ?? "stable";
      channelChoice = ch === "stable" || ch === "beta" ? ch : "custom";
      customChannel = channelChoice === "custom" ? ch : "";
      releasedAt = toDateTimeLocal(v?.releasedAt ?? (v ? null : new Date().toISOString()));
      changelog = v?.changelog ?? "";
      published = v?.published ?? false;
      error = null;
    }
    lastOpen = open;
  });

  const channel = $derived(channelChoice === "custom" ? customChannel.trim() : channelChoice);
  const nameError = $derived(
    name && !VERSION_PATTERN.test(name)
      ? "Erlaubt: Buchstaben, Ziffern und . _ + - (max. 64 Zeichen), z. B. 1.2.0 oder 0.3.0-beta.1"
      : name && name !== version?.version && existing.includes(name)
        ? "Diese Version gibt es bereits."
        : null,
  );
  const channelError = $derived(
    channelChoice === "custom" && !/^[a-z0-9][a-z0-9._-]{0,31}$/.test(customChannel.trim())
      ? "Kleinbuchstaben, Ziffern, . _ - (max. 32 Zeichen)."
      : null,
  );

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!name || nameError || channelError) return;
    saving = true;
    error = null;
    const body = {
      title: title.trim() || null,
      channel,
      changelog: changelog.trim() ? changelog : null,
      releasedAt: fromDateTimeLocal(releasedAt),
      published,
    };
    try {
      const saved = version
        ? await api.versions.update(gameId, version.version, { ...body, ...(name !== version.version ? { version: name } : {}) })
        : await api.versions.create(gameId, { version: name, ...body });
      onsaved(saved);
      open = false;
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title={version ? `Version ${version.version} bearbeiten` : "Neue Version"} wide>
  <form id="version-form" class="stack" onsubmit={submit}>
    {#if error}
      <div class="alert alert-danger"><Icon name="alert" /><span>{error}</span></div>
    {/if}
    <div class="form-grid">
      <Field label="Version" id="vd-version" error={nameError} hint="Empfohlen: SemVer ohne „v“, z. B. 1.4.0">
        <input
          id="vd-version"
          class="input mono"
          bind:value={name}
          required
          maxlength="64"
          placeholder="1.0.0"
          aria-invalid={!!nameError}
          spellcheck="false"
        />
      </Field>
      <Field label="Titel" id="vd-title" optional>
        <input id="vd-title" class="input" bind:value={title} maxlength="200" placeholder="z. B. Das große Winter-Update" />
      </Field>
      <Field label="Kanal" id="vd-channel" error={channelError} hint="Stabil: für alle. Beta: nur für Leute im Beta-Kanal.">
        <div class="input-group">
          <select id="vd-channel" class="select" bind:value={channelChoice}>
            <option value="stable">Stabil (stable)</option>
            <option value="beta">Beta (beta)</option>
            <option value="custom">Eigener Kanal …</option>
          </select>
          {#if channelChoice === "custom"}
            <input class="input mono" bind:value={customChannel} placeholder="z. B. nightly" aria-label="Eigener Kanal" />
          {/if}
        </div>
      </Field>
      <Field label="Veröffentlichungsdatum" id="vd-date" optional hint="Bestimmt die Reihenfolge der Versionen.">
        <div class="input-group">
          <input id="vd-date" class="input" type="datetime-local" bind:value={releasedAt} />
          <button type="button" class="btn" onclick={() => (releasedAt = toDateTimeLocal(new Date().toISOString()))}>Jetzt</button>
        </div>
      </Field>
    </div>
    <Field label="Update-Log" optional>
      <MarkdownEditor id="vd-changelog" bind:value={changelog} rows={10} placeholder={"## Neu\n- …\n\n## Behoben\n- …"} />
    </Field>
    <Switch
      bind:checked={published}
      label="Veröffentlicht"
      description="Nur veröffentlichte Versionen sehen Spielerinnen und Spieler im Launcher."
    />
  </form>
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => (open = false)}>Abbrechen</button>
    <button type="submit" form="version-form" class="btn btn-primary" disabled={saving || !name || !!nameError || !!channelError}>
      {#if saving}<span class="spinner"></span>{/if}
      {version ? "Speichern" : "Anlegen"}
    </button>
  {/snippet}
</Dialog>
