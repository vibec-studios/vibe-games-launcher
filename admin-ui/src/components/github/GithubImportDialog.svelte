<script lang="ts">
  import { onDestroy } from "svelte";
  import Dialog from "../Dialog.svelte";
  import Field from "../Field.svelte";
  import Icon from "../Icon.svelte";
  import Switch from "../Switch.svelte";
  import PlatformSelect from "../PlatformSelect.svelte";
  import MarkdownEditor from "../MarkdownEditor.svelte";
  import JobProgress from "../JobProgress.svelte";
  import ManifestSummary from "./ManifestSummary.svelte";
  import {
    api,
    errorMessage,
    isAbort,
    type GithubImportMode,
    type Job,
    type ManifestPreview,
    type Release,
    type ReleaseAsset,
    type Version,
  } from "../../lib/api";
  import { pollJob, importResult } from "../../lib/jobs";
  import { formatBytes, fromDateTimeLocal, toDateTimeLocal, VERSION_PATTERN } from "../../lib/format";
  import { platformLabel } from "../../lib/platforms";

  let {
    open = $bindable(false),
    gameId,
    repo,
    release,
    asset,
    versions = [],
    onfinished,
    oneditlaunch,
  }: {
    open?: boolean;
    gameId: string;
    repo: string;
    release: Release | null;
    asset: ReleaseAsset | null;
    versions?: Version[];
    onfinished: () => void;
    oneditlaunch?: (buildId: number) => void;
  } = $props();

  let platform = $state("windows-x86_64");
  let version = $state("");
  let title = $state("");
  let changelog = $state("");
  let channelChoice = $state<"stable" | "beta" | "custom">("stable");
  let customChannel = $state("");
  let releasedAt = $state("");
  let publish = $state(true);
  let replace = $state(false);
  let mode = $state<GithubImportMode>("asset");
  let preview = $state<ManifestPreview | null>(null);
  let manifestImportable = $state(false);
  let platformFromManifest = false;

  let phase = $state<"form" | "starting" | "job" | "done">("form");
  let job = $state<Job | null>(null);
  let error = $state<string | null>(null);
  let controller: AbortController | null = null;
  let changed = false;

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen && release && asset) {
      // Wer die manifest.json (bzw. die empfohlene Zeile) auswählt, importiert Einzeldateien;
      // bei einem anderen Asset bleibt es beim Asset, die Manifest-Variante wird aber angeboten.
      mode = release.manifestAssetId !== null && asset.id === release.manifestAssetId ? "manifest" : "asset";
      preview = null;
      manifestImportable = false;
      platformFromManifest = false;
      platform = asset.platformGuess ?? "windows-x86_64";
      version = release.version;
      title = release.name && release.name !== release.tag ? release.name : "";
      changelog = release.body ?? "";
      channelChoice = release.prerelease ? "beta" : "stable";
      customChannel = "";
      releasedAt = toDateTimeLocal(release.publishedAt);
      publish = true;
      replace = false;
      phase = "form";
      job = null;
      error = null;
      changed = false;
    }
    wasOpen = open;
  });

  // Plattform einmalig aus der manifest.json übernehmen, falls die vermutete dort fehlt.
  $effect(() => {
    if (mode !== "manifest" || !preview || platformFromManifest) return;
    platformFromManifest = true;
    if (!preview.builds.some((b) => b.platform === platform) && preview.builds.length) {
      platform = preview.builds[0].platform;
    }
  });

  const hasManifest = $derived(release?.manifestAssetId != null);
  const pickedIsManifest = $derived(!!asset && asset.id === release?.manifestAssetId);
  const channel = $derived(channelChoice === "custom" ? customChannel.trim() : channelChoice);
  const existing = $derived(versions.find((v) => v.version === version) ?? null);
  const platformTaken = $derived(!!existing?.builds.some((b) => b.platform === platform));
  const versionError = $derived(
    version && !VERSION_PATTERN.test(version) ? "Erlaubt: Buchstaben, Ziffern und . _ + - (max. 64 Zeichen)." : null,
  );
  const canSubmit = $derived(
    !!release &&
      !!asset &&
      !!version &&
      !versionError &&
      !!channel &&
      (!platformTaken || replace) &&
      (mode === "asset" ? !pickedIsManifest : manifestImportable) &&
      phase === "form",
  );

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!canSubmit || !release || !asset) return;
    phase = "starting";
    error = null;
    try {
      const manifest = mode === "manifest" && release.manifestAssetId !== null;
      const res = await api.games.githubImport(gameId, {
        repo,
        ...(manifest
          ? { mode: "manifest" as const, releaseId: release.id, assetId: release.manifestAssetId as number }
          : { mode: "asset" as const, assetId: asset.id }),
        platform,
        version,
        title: title.trim() || null,
        changelog: changelog.trim() ? changelog : null,
        channel,
        releasedAt: fromDateTimeLocal(releasedAt),
        publish,
        replace,
        tag: release.tag,
      });
      changed = true;
      job = res.job;
      phase = "job";
      controller = new AbortController();
      job = await pollJob(res.job.id, (j) => (job = j), controller.signal);
      phase = "done";
    } catch (err) {
      if (isAbort(err)) return;
      error = errorMessage(err);
      phase = job ? "done" : "form";
    }
  }

  function handleClose() {
    controller?.abort();
    controller = null;
    if (changed) onfinished();
  }

  onDestroy(() => controller?.abort());

  const result = $derived(job ? importResult(job) : null);
</script>

<Dialog bind:open title="Aus GitHub importieren" wide dismissable={phase !== "starting"} onclose={handleClose}>
  {#if release && asset}
    <form id="gh-import" class="stack" onsubmit={submit}>
      {#if error}
        <div class="alert alert-danger" role="alert"><Icon name="alert" /><span>{error}</span></div>
      {/if}
      <div class="alert">
        <Icon name="package" />
        <span>
          {#if mode === "manifest"}
            <strong>Einzeldateien laut manifest.json</strong> aus
          {:else}
            <strong class="mono">{asset.name}</strong> ({formatBytes(asset.size)}) aus
          {/if}
          <code>{repo}</code> @ <code>{release.tag}</code>
          {#if release.prerelease}<span class="badge badge-warning">Pre-Release</span>{/if}
        </span>
      </div>

      {#if phase === "form"}
        {#if hasManifest}
          <div class="stack-sm">
            <div class="segmented" role="group" aria-label="Importart">
              <button type="button" aria-pressed={mode === "manifest"} onclick={() => (mode = "manifest")}>
                Einzeldateien laut manifest.json (empfohlen)
              </button>
              {#if !pickedIsManifest}
                <button type="button" aria-pressed={mode === "asset"} onclick={() => (mode = "asset")}>
                  Nur <span class="mono">{asset.name}</span>
                </button>
              {/if}
            </div>
            <span class="xsmall muted">
              {mode === "manifest"
                ? "Jede Datei kommt als eigenes Release-Asset; Dateien, die der Server schon hat, werden nicht erneut geladen."
                : "Das ausgewählte Asset wird geladen (ein ZIP wird entpackt)."}
            </span>
          </div>
          {#if mode === "manifest"}
            <ManifestSummary {repo} {release} {platform} {version} bind:preview bind:importable={manifestImportable} />
          {/if}
        {/if}
        <div class="form-grid">
          <Field
            label="Plattform"
            id="gi-platform"
            hint={mode === "manifest" ? "Muss in der manifest.json vorkommen." : asset.platformGuess ? "Aus dem Dateinamen vermutet." : undefined}
          >
            <PlatformSelect id="gi-platform" bind:value={platform} />
          </Field>
          <Field
            label="Version"
            id="gi-version"
            error={versionError}
            hint={existing ? "Diese Version gibt es schon – der Build wird ihr hinzugefügt." : "Wird neu angelegt."}
          >
            <input id="gi-version" class="input mono" bind:value={version} required maxlength="64" aria-invalid={!!versionError} />
          </Field>
          <Field label="Titel" id="gi-title" optional>
            <input id="gi-title" class="input" bind:value={title} maxlength="200" />
          </Field>
          <Field label="Kanal" id="gi-channel">
            <div class="input-group">
              <select id="gi-channel" class="select" bind:value={channelChoice}>
                <option value="stable">Stabil (stable)</option>
                <option value="beta">Beta (beta)</option>
                <option value="custom">Eigener Kanal …</option>
              </select>
              {#if channelChoice === "custom"}
                <input class="input mono" bind:value={customChannel} placeholder="nightly" aria-label="Eigener Kanal" />
              {/if}
            </div>
          </Field>
          <Field label="Veröffentlichungsdatum" id="gi-date" optional>
            <input id="gi-date" class="input" type="datetime-local" bind:value={releasedAt} />
          </Field>
        </div>
        <Field label="Update-Log" optional>
          <MarkdownEditor id="gi-log" bind:value={changelog} rows={8} />
        </Field>
        <Switch
          bind:checked={publish}
          label="Sofort veröffentlichen"
          description={existing ? "Gilt für die vorhandene Version." : "Sonst wird die Version als Entwurf angelegt."}
        />
        {#if platformTaken}
          <div class="alert alert-warning">
            <Icon name="alert" />
            <div class="stack-sm">
              <span>Version {version} hat schon einen Build für {platformLabel(platform)}.</span>
              <label class="checkbox"><input type="checkbox" bind:checked={replace} /><span>Vorhandenen Build ersetzen</span></label>
            </div>
          </div>
        {/if}
      {:else if phase === "starting"}
        <div class="row muted"><span class="spinner"></span> Import wird gestartet …</div>
      {:else if job}
        <JobProgress {job} />
        {#if phase === "job"}
          <p class="small muted">Der Server lädt die Datei von GitHub und prüft sie. Du kannst den Dialog schließen.</p>
        {:else if job.status === "succeeded"}
          <div class="alert alert-success">
            <Icon name="check-circle" />
            <span>
              Version {result?.version ?? version} für {platformLabel(result?.platform ?? platform)} importiert{#if result?.downloadedFiles !== undefined}:
                {result.downloadedFiles} {result.downloadedFiles === 1 ? "Datei" : "Dateien"} geladen ({formatBytes(result.downloadedBytes ?? 0)}),
                {result.reusedFiles ?? 0} wiederverwendet{/if}.
            </span>
          </div>
        {/if}
      {/if}
    </form>
  {/if}
  {#snippet footer()}
    {#if phase === "form"}
      <button type="button" class="btn" onclick={() => (open = false)}>Abbrechen</button>
      <button type="submit" form="gh-import" class="btn btn-primary" disabled={!canSubmit}><Icon name="download" /> Importieren</button>
    {:else if phase === "job"}
      <button type="button" class="btn" onclick={() => (open = false)}>Im Hintergrund weiterlaufen lassen</button>
    {:else if phase === "done"}
      {#if result && oneditlaunch}
        <button type="button" class="btn" onclick={() => oneditlaunch?.(result.buildId)}><Icon name="terminal" /> Startkonfiguration prüfen</button>
      {/if}
      <button type="button" class="btn btn-primary" onclick={() => (open = false)}>Fertig</button>
    {/if}
  {/snippet}
</Dialog>
