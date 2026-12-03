<script lang="ts">
  import { onDestroy } from "svelte";
  import Dialog from "../Dialog.svelte";
  import Field from "../Field.svelte";
  import Icon from "../Icon.svelte";
  import ProgressBar from "../ProgressBar.svelte";
  import JobProgress from "../JobProgress.svelte";
  import PlatformSelect from "../PlatformSelect.svelte";
  import ReleasePicker from "./ReleasePicker.svelte";
  import ManifestSummary from "../github/ManifestSummary.svelte";
  import {
    api,
    errorMessage,
    isAbort,
    type BuildSource,
    type GithubImportMode,
    type Job,
    type Release,
    type ReleaseAsset,
    type Version,
  } from "../../lib/api";
  import { ChunkedUpload, type UploadProgress } from "../../lib/upload";
  import { pollJob, importResult } from "../../lib/jobs";
  import { formatBytes, formatEta, formatPercent, isHttpUrl } from "../../lib/format";
  import { platformLabel, PLATFORMS } from "../../lib/platforms";
  import { session } from "../../lib/session.svelte";

  let {
    open = $bindable(false),
    gameId,
    version,
    defaultRepo = "",
    onfinished,
    oneditlaunch,
  }: {
    open?: boolean;
    gameId: string;
    version: Version | null;
    defaultRepo?: string;
    /** nach Abschluss/Schließen – Liste neu laden */
    onfinished: () => void;
    /** Startkonfiguration des neuen Builds bearbeiten */
    oneditlaunch: (buildId: number) => void;
  } = $props();

  type Phase = "form" | "uploading" | "paused" | "starting" | "job" | "done";

  let source = $state<"upload" | "url" | "github">("upload");
  let platform = $state("windows-x86_64");
  let format = $state<"auto" | "zip" | "file">("auto");
  let replace = $state(false);
  let file = $state<File | null>(null);
  let url = $state("");
  let repo = $state("");
  let picked = $state<{ release: Release; asset: ReleaseAsset } | null>(null);
  let ghMode = $state<GithubImportMode>("asset");
  let manifestImportable = $state(false);

  let phase = $state<Phase>("form");
  let progress = $state<UploadProgress | null>(null);
  let job = $state<Job | null>(null);
  let error = $state<string | null>(null);
  let over = $state(false);
  let picker: HTMLInputElement | undefined = $state();

  let uploader: ChunkedUpload | null = null;
  /** abgeschlossener Upload, der noch keinem Build zugeordnet wurde (z. B. nach 409) */
  let completedUploadId = $state<string | null>(null);
  let pollController: AbortController | null = null;
  let changed = false;

  const limits = $derived(session.meta?.limits);
  const existingPlatforms = $derived(version?.builds.map((b) => b.platform) ?? []);
  const platformTaken = $derived(existingPlatforms.includes(platform));
  const busy = $derived(phase === "uploading" || phase === "starting");

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) reset();
    wasOpen = open;
  });

  function reset() {
    source = "upload";
    platform = PLATFORMS.find((p) => !existingPlatforms.includes(p.id))?.id ?? "windows-x86_64";
    format = "auto";
    replace = false;
    file = null;
    url = "";
    repo = defaultRepo;
    picked = null;
    ghMode = "asset";
    manifestImportable = false;
    phase = "form";
    progress = null;
    job = null;
    error = null;
    uploader = null;
    completedUploadId = null;
    changed = false;
  }

  function chooseFile(f: File | undefined | null) {
    if (!f) return;
    error = null;
    if (limits && f.size > limits.maxUploadBytes) {
      error = `Die Datei ist zu groß (${formatBytes(f.size)}). Erlaubt sind höchstens ${formatBytes(limits.maxUploadBytes)}.`;
      return;
    }
    if (f.size === 0) {
      error = "Die Datei ist leer.";
      return;
    }
    file = f;
    completedUploadId = null;
    uploader = null;
  }

  function onpick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    chooseFile(input.files?.[0]);
    input.value = "";
  }

  function ondrop(e: DragEvent) {
    e.preventDefault();
    over = false;
    chooseFile(e.dataTransfer?.files?.[0]);
  }

  function onAssetSelected(release: Release, asset: ReleaseAsset) {
    picked = { release, asset };
    ghMode = release.manifestAssetId !== null && asset.id === release.manifestAssetId ? "manifest" : "asset";
    if (asset.platformGuess) platform = asset.platformGuess;
  }

  const pickedHasManifest = $derived(picked?.release.manifestAssetId != null);
  const pickedIsManifest = $derived(!!picked && picked.asset.id === picked.release.manifestAssetId);

  const canStart = $derived(
    !!version &&
      !!platform &&
      (!platformTaken || replace) &&
      (source === "upload"
        ? !!file
        : source === "url"
          ? isHttpUrl(url.trim()) && url.trim().startsWith("https://")
          : !!picked && (ghMode === "manifest" ? manifestImportable : !pickedIsManifest)),
  );

  async function start(e: SubmitEvent) {
    e.preventDefault();
    if (!canStart || !version) return;
    error = null;
    if (source === "upload") {
      if (completedUploadId) await startBuild({ type: "upload", uploadId: completedUploadId });
      else await runUpload();
    } else if (source === "url") {
      await startBuild({ type: "url", url: url.trim() });
    } else if (picked) {
      const rel = picked.release;
      if (ghMode === "manifest" && rel.manifestAssetId !== null) {
        await startBuild({ type: "githubManifest", repo: repo.trim(), releaseId: rel.id, manifestAssetId: rel.manifestAssetId });
      } else {
        await startBuild({ type: "github", repo: repo.trim(), assetId: picked.asset.id });
      }
    }
  }

  async function runUpload() {
    if (!file) return;
    uploader ??= new ChunkedUpload(file, "build", limits?.chunkBytes ?? 32 * 1024 * 1024, (p) => (progress = p));
    phase = "uploading";
    error = null;
    try {
      const up = await uploader.run();
      completedUploadId = up.id;
      await startBuild({ type: "upload", uploadId: up.id });
    } catch (err) {
      phase = "paused";
      error = isAbort(err) ? "Der Upload wurde angehalten." : errorMessage(err);
    }
  }

  function pauseUpload() {
    uploader?.cancel();
  }

  async function discardUpload() {
    await uploader?.discard();
    uploader = null;
    progress = null;
    phase = "form";
    error = null;
  }

  async function startBuild(src: BuildSource) {
    if (!version) return;
    phase = "starting";
    try {
      const res = await api.versions.addBuild(gameId, version.version, {
        platform,
        source: src,
        format,
        launch: null,
        replace,
      });
      changed = true;
      completedUploadId = null;
      job = res.job;
      phase = "job";
      pollController = new AbortController();
      job = await pollJob(res.job.id, (j) => (job = j), pollController.signal);
      phase = "done";
    } catch (err) {
      if (isAbort(err)) return;
      if (phase === "job") {
        phase = "done";
        error = errorMessage(err);
      } else {
        phase = "form";
        error = errorMessage(err);
      }
    }
  }

  function close() {
    open = false;
  }

  function retry() {
    // Ein bereits verwendeter Upload wird nicht wiederverwendet.
    uploader = null;
    completedUploadId = null;
    progress = null;
    job = null;
    error = null;
    phase = "form";
  }

  function handleClose() {
    pollController?.abort();
    pollController = null;
    if (uploader && phase !== "done" && phase !== "job") void uploader.discard();
    uploader = null;
    if (changed) onfinished();
  }

  onDestroy(() => {
    pollController?.abort();
    uploader?.cancel();
  });

  const result = $derived(job ? importResult(job) : null);
  const uploadPct = $derived(progress && progress.total ? progress.uploaded / progress.total : 0);
  const eta = $derived(progress && progress.rate > 0 ? formatEta((progress.total - progress.uploaded) / progress.rate) : "");
</script>

<Dialog
  bind:open
  title={version ? `Build hinzufügen – Version ${version.version}` : "Build hinzufügen"}
  wide
  dismissable={!busy}
  onclose={handleClose}
>
  <form id="build-form" class="stack" onsubmit={start}>
    {#if error}
      <div class="alert alert-danger" role="alert"><Icon name="alert" /><span>{error}</span></div>
    {/if}

    {#if phase === "form"}
      <div class="segmented" role="group" aria-label="Quelle">
        <button type="button" aria-pressed={source === "upload"} onclick={() => (source = "upload")}>Datei hochladen</button>
        <button type="button" aria-pressed={source === "url"} onclick={() => (source = "url")}>Von URL</button>
        <button type="button" aria-pressed={source === "github"} onclick={() => (source = "github")}>GitHub-Release</button>
      </div>

      {#if source === "upload"}
        <div
          class="drop-zone"
          class:over
          role="button"
          tabindex="0"
          aria-label="Datei auswählen"
          onclick={() => picker?.click()}
          onkeydown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), picker?.click())}
          ondragover={(e) => {
            e.preventDefault();
            over = true;
          }}
          ondragleave={() => (over = false)}
          {ondrop}
        >
          <Icon name="upload" size={22} />
          {#if file}
            <strong style:color="var(--text)">{file.name}</strong>
            <span class="small">{formatBytes(file.size)} · zum Ändern klicken</span>
          {:else}
            <span>ZIP-Archiv oder einzelne Datei hierher ziehen oder <span class="link-btn">auswählen</span></span>
            {#if limits}<span class="xsmall faint">bis {formatBytes(limits.maxUploadBytes)}</span>{/if}
          {/if}
          <input bind:this={picker} type="file" onchange={onpick} />
        </div>
        {#if completedUploadId}
          <p class="small muted"><Icon name="check" size={12} /> Die Datei ist bereits hochgeladen – sie wird nicht erneut übertragen.</p>
        {/if}
      {:else if source === "url"}
        <Field label="HTTPS-URL" id="ab-url" hint="Der Server lädt die Datei selbst herunter (ZIP oder Einzeldatei).">
          <input id="ab-url" class="input mono" type="url" bind:value={url} placeholder="https://example.org/spiel-windows.zip" />
        </Field>
      {:else}
        <ReleasePicker bind:repo selectedAssetId={picked?.asset.id ?? null} onselect={onAssetSelected} />
        {#if picked && pickedHasManifest}
          <div class="segmented" role="group" aria-label="Importart">
            <button type="button" aria-pressed={ghMode === "manifest"} onclick={() => (ghMode = "manifest")}>
              Einzeldateien laut manifest.json (empfohlen)
            </button>
            {#if !pickedIsManifest}
              <button type="button" aria-pressed={ghMode === "asset"} onclick={() => (ghMode = "asset")}>
                Nur <span class="mono">{picked.asset.name}</span>
              </button>
            {/if}
          </div>
          {#if ghMode === "manifest"}
            <ManifestSummary
              repo={repo.trim()}
              release={picked.release}
              {platform}
              version={version?.version ?? ""}
              bind:importable={manifestImportable}
            />
          {/if}
        {/if}
      {/if}

      <div class="form-grid">
        <Field label="Plattform" id="ab-platform">
          <PlatformSelect id="ab-platform" bind:value={platform} />
        </Field>
        {#if !(source === "github" && ghMode === "manifest" && pickedHasManifest)}
          <Field label="Format" id="ab-format">
            <select id="ab-format" class="select" bind:value={format}>
              <option value="auto">Automatisch erkennen</option>
              <option value="zip">ZIP-Archiv entpacken</option>
              <option value="file">Einzeldatei (nicht entpacken)</option>
            </select>
          </Field>
        {/if}
      </div>

      {#if platformTaken}
        <div class="alert alert-warning">
          <Icon name="alert" />
          <div class="stack-sm">
            <span>Für {platformLabel(platform)} gibt es in dieser Version schon einen Build.</span>
            <label class="checkbox">
              <input type="checkbox" bind:checked={replace} />
              <span>Vorhandenen Build ersetzen</span>
            </label>
          </div>
        </div>
      {/if}
    {:else if phase === "uploading" || phase === "paused"}
      <div class="stack">
        <div class="row-between">
          <strong class="truncate">{file?.name}</strong>
          <span class="small muted num">{formatPercent(uploadPct)}</span>
        </div>
        <ProgressBar value={progress ? uploadPct : null} status={phase === "paused" ? "failed" : null} label="Upload" />
        <div class="row-between small muted num">
          <span>
            {formatBytes(progress?.uploaded ?? 0)} von {formatBytes(file?.size ?? 0)}
            {#if progress && progress.rate > 0 && phase === "uploading"} · {formatBytes(progress.rate)}/s{/if}
          </span>
          <span>{phase === "uploading" ? eta : ""}</span>
        </div>
        {#if progress}
          <p class="xsmall faint num">
            Prüfsumme (SHA-256): {formatPercent(progress.total ? progress.hashed / progress.total : 0)} berechnet
            {#if progress.phase === "finishing"} · Upload wird abgeschlossen …{/if}
          </p>
        {/if}
      </div>
    {:else if phase === "starting"}
      <div class="row muted"><span class="spinner"></span> Import wird gestartet …</div>
    {:else if job}
      <JobProgress {job} />
      {#if phase === "job"}
        <p class="small muted">Du kannst den Dialog schließen – der Import läuft auf dem Server weiter (siehe „Jobs“).</p>
      {:else if job.status === "succeeded"}
        <div class="alert alert-success">
          <Icon name="check-circle" />
          <span>
            Build für <strong>{platformLabel(result?.platform ?? platform)}</strong> importiert{#if result}:
              {result.fileCount} Dateien, {formatBytes(result.size)}{/if}.
            Prüfe am besten noch die Startdatei.
          </span>
        </div>
      {/if}
    {/if}
  </form>

  {#snippet footer()}
    {#if phase === "form"}
      <button type="button" class="btn" onclick={close}>Abbrechen</button>
      <button type="submit" form="build-form" class="btn btn-primary" disabled={!canStart}>
        <Icon name={source === "upload" && !completedUploadId ? "upload" : "download"} />
        {source === "upload" && !completedUploadId ? "Hochladen & importieren" : "Importieren"}
      </button>
    {:else if phase === "uploading"}
      <button type="button" class="btn" onclick={pauseUpload}>Anhalten</button>
    {:else if phase === "paused"}
      <button type="button" class="btn btn-danger-ghost" onclick={discardUpload}>Verwerfen</button>
      <button type="button" class="btn btn-primary" onclick={runUpload}><Icon name="refresh" /> Fortsetzen</button>
    {:else if phase === "job"}
      <button type="button" class="btn" onclick={close}>Im Hintergrund weiterlaufen lassen</button>
    {:else if phase === "done"}
      {#if result}
        <button type="button" class="btn" onclick={() => oneditlaunch(result.buildId)}>
          <Icon name="terminal" /> Startkonfiguration prüfen
        </button>
      {/if}
      {#if job?.status === "failed"}
        <button type="button" class="btn" onclick={retry}>Erneut versuchen</button>
      {/if}
      <button type="button" class="btn btn-primary" onclick={close}>Fertig</button>
    {/if}
  {/snippet}
</Dialog>
