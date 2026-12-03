<script lang="ts">
  import Dialog from "../Dialog.svelte";
  import Field from "../Field.svelte";
  import Icon from "../Icon.svelte";
  import Switch from "../Switch.svelte";
  import PlatformSelect from "../PlatformSelect.svelte";
  import { api, errorMessage, type GithubImportMode, type GithubLink } from "../../lib/api";
  import { normalizeRepo, REPO_PATTERN } from "../../lib/format";

  let {
    open = $bindable(false),
    gameId,
    link = null,
    defaultRepo = "",
    onsaved,
  }: {
    open?: boolean;
    gameId: string;
    /** null = neue Verknüpfung */
    link?: GithubLink | null;
    defaultRepo?: string;
    onsaved: (l: GithubLink) => void;
  } = $props();

  let repo = $state("");
  let assetPattern = $state("");
  let platform = $state("windows-x86_64");
  let channelChoice = $state<"stable" | "beta" | "custom">("stable");
  let customChannel = $state("");
  let autoImport = $state(true);
  let prereleasesAsBeta = $state(false);
  let publish = $state(true);
  let mode = $state<GithubImportMode>("asset");
  let saving = $state(false);
  let error = $state<string | null>(null);

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      repo = link?.repo ?? defaultRepo;
      assetPattern = link?.assetPattern ?? "";
      platform = link?.platform ?? "windows-x86_64";
      const ch = link?.channel ?? "stable";
      channelChoice = ch === "stable" || ch === "beta" ? ch : "custom";
      customChannel = channelChoice === "custom" ? ch : "";
      autoImport = link?.autoImport ?? true;
      prereleasesAsBeta = link?.prereleasesAsBeta ?? false;
      publish = link?.publish ?? true;
      mode = link?.mode ?? "asset";
      error = null;
    }
    wasOpen = open;
  });

  const normalized = $derived(normalizeRepo(repo));
  const repoError = $derived(repo && !REPO_PATTERN.test(normalized) ? "Format: owner/name" : null);
  const channel = $derived(channelChoice === "custom" ? customChannel.trim() : channelChoice);
  function setMode(m: GithubImportMode) {
    mode = m;
    // Im Manifest-Modus wählt das Muster die manifest.json aus.
    if (m === "manifest" && (!assetPattern.trim() || /\.zip$/i.test(assetPattern.trim()))) assetPattern = "manifest.json";
    if (m === "asset" && assetPattern.trim().toLowerCase() === "manifest.json") assetPattern = "";
  }

  const canSave = $derived(!!repo && !repoError && !!assetPattern.trim() && !!platform && !!channel && !saving);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!canSave) return;
    saving = true;
    error = null;
    const body = {
      repo: normalized,
      assetPattern: assetPattern.trim(),
      platform,
      channel,
      autoImport,
      prereleasesAsBeta,
      publish,
      mode,
    };
    try {
      const saved = link ? await api.github.updateLink(link.id, body) : await api.github.createLink({ gameId, ...body });
      onsaved(saved);
      open = false;
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title={link ? "Verknüpfung bearbeiten" : "Neue GitHub-Verknüpfung"}>
  <form id="gh-link" class="stack" onsubmit={submit}>
    {#if error}
      <div class="alert alert-danger"><Icon name="alert" /><span>{error}</span></div>
    {/if}
    <Field label="Repository" id="gl-repo" error={repoError}>
      <input id="gl-repo" class="input mono" bind:value={repo} placeholder="owner/name" spellcheck="false" required />
    </Field>
    <div class="field">
      <span class="field-label">Importart</span>
      <div class="segmented" role="group" aria-label="Importart">
        <button type="button" aria-pressed={mode === "manifest"} onclick={() => setMode("manifest")}>
          Einzeldateien laut manifest.json
        </button>
        <button type="button" aria-pressed={mode === "asset"} onclick={() => setMode("asset")}>Ein Asset (ZIP/Datei)</button>
      </div>
      <span class="hint">
        {mode === "manifest"
          ? "Das Release enthält jede Spieldatei als eigenes Asset plus eine manifest.json. Bei Updates lädt der Server nur geänderte Dateien."
          : "Ein Asset pro Release wird geladen; ein ZIP wird entpackt."}
      </span>
    </div>
    <Field
      label={mode === "manifest" ? "Name der manifest.json" : "Asset-Muster"}
      id="gl-pattern"
      hint={mode === "manifest"
        ? "Muster für das Manifest-Asset, normalerweise manifest.json."
        : "Dateiname des Release-Assets; * steht für beliebig viele Zeichen, ? für genau eines. Beispiel: *-windows.zip"}
    >
      <input
        id="gl-pattern"
        class="input mono"
        bind:value={assetPattern}
        placeholder={mode === "manifest" ? "manifest.json" : "*-windows.zip"}
        spellcheck="false"
        required
      />
    </Field>
    <div class="form-grid">
      <Field label="Plattform" id="gl-platform">
        <PlatformSelect id="gl-platform" bind:value={platform} />
      </Field>
      <Field label="Kanal" id="gl-channel">
        <div class="input-group">
          <select id="gl-channel" class="select" bind:value={channelChoice}>
            <option value="stable">Stabil</option>
            <option value="beta">Beta</option>
            <option value="custom">Eigener …</option>
          </select>
          {#if channelChoice === "custom"}
            <input class="input mono" bind:value={customChannel} aria-label="Eigener Kanal" placeholder="nightly" />
          {/if}
        </div>
      </Field>
    </div>
    <Switch bind:checked={autoImport} label="Automatisch importieren" description="Neue Releases werden regelmäßig abgefragt (und per Webhook gemeldet)." />
    <Switch bind:checked={prereleasesAsBeta} label="Pre-Releases als Beta importieren" description="Sonst werden Pre-Releases übersprungen." />
    <Switch bind:checked={publish} label="Automatisch veröffentlichen" description="Sonst landen importierte Versionen als Entwurf." />
  </form>
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => (open = false)}>Abbrechen</button>
    <button type="submit" form="gh-link" class="btn btn-primary" disabled={!canSave}>
      {#if saving}<span class="spinner"></span>{/if}
      {link ? "Speichern" : "Anlegen"}
    </button>
  {/snippet}
</Dialog>
