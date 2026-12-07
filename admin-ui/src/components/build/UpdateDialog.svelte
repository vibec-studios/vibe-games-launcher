<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import Dialog from "../Dialog.svelte";
  import Field from "../Field.svelte";
  import Icon from "../Icon.svelte";
  import Switch from "../Switch.svelte";
  import ProgressBar from "../ProgressBar.svelte";
  import JobProgress from "../JobProgress.svelte";
  import PlatformSelect from "../PlatformSelect.svelte";
  import MarkdownEditor from "../MarkdownEditor.svelte";
  import { api, errorMessage, isAbort, type Job, type Version } from "../../lib/api";
  import { UploadQueue, type UploadProgress } from "../../lib/upload";
  import { fromDrop, fromInput, nextVersion, targetPaths, type PickedFile } from "../../lib/updateFiles";
  import { pollJob, importResult } from "../../lib/jobs";
  import { formatBytes, formatEta, formatNumber, formatPercent, VERSION_PATTERN } from "../../lib/format";
  import { platformLabel } from "../../lib/platforms";
  import { session } from "../../lib/session.svelte";

  /** Update in einem Schritt: Dateien hochladen, Version anlegen, veröffentlichen. */
  let {
    open = $bindable(false),
    gameId,
    versions,
    onfinished,
    oneditlaunch,
  }: {
    open?: boolean;
    gameId: string;
    versions: Version[];
    onfinished: () => void;
    oneditlaunch: (buildId: number) => void;
  } = $props();

  type Phase = "form" | "uploading" | "paused" | "starting" | "job" | "done";

  /** So viele Dateien zeigt die Liste; der Rest wird nur gezählt. */
  const MAX_ROWS = 100;

  let picked = $state.raw<PickedFile[]>([]);
  let paths = $state<string[]>([]);
  let mode = $state<"full" | "patch">("full");
  let version = $state("");
  let platform = $state("windows-x86_64");
  let channel = $state("stable");
  let baseId = $state<number | null>(null);
  let baseFiles = $state.raw<string[] | null>(null);
  let changelog = $state("");
  let publish = $state(true);

  let phase = $state<Phase>("form");
  let progress = $state.raw<UploadProgress | null>(null);
  let job = $state.raw<Job | null>(null);
  let error = $state<string | null>(null);
  let over = $state(false);
  let reading = $state(false);
  let filePicker: HTMLInputElement | undefined = $state();
  let folderPicker: HTMLInputElement | undefined = $state();

  let queue: UploadQueue | null = null;
  let pollController: AbortController | null = null;
  let changed = false;

  const limits = $derived(session.meta?.limits);
  const names = $derived(versions.map((v) => v.version));
  /** Builds der gewählten Plattform, neueste Version zuerst */
  const bases = $derived(
    versions.flatMap((v) => v.builds.filter((b) => b.platform === platform).map((b) => ({ id: b.id, version: v }))),
  );
  const base = $derived(bases.find((b) => b.id === baseId) ?? null);
  const isZip = $derived(picked.length === 1 && /\.zip$/i.test(picked[0].file.name));
  const totalSize = $derived(picked.reduce((n, p) => n + p.file.size, 0));
  const channels = $derived([...new Set(["stable", "beta", channel])]);

  const known = $derived(new Set((baseFiles ?? []).map((p) => p.toLowerCase())));
  const replaced = $derived(paths.filter((p) => known.has(p.trim().toLowerCase())).length);

  const versionError = $derived(
    version && !VERSION_PATTERN.test(version)
      ? "Erlaubt: Buchstaben, Ziffern und . _ + - (max. 64 Zeichen)"
      : phase === "form" && names.includes(version)
        ? "Diese Version gibt es bereits."
        : null,
  );
  const pathError = $derived.by(() => {
    if (isZip) return null;
    const seen = new Set<string>();
    for (const raw of paths) {
      const p = raw.trim().toLowerCase();
      if (!p) return "Jede Datei braucht einen Pfad im Spielordner.";
      if (seen.has(p)) return `„${raw}“ kommt doppelt vor.`;
      seen.add(p);
    }
    return null;
  });
  const canStart = $derived(
    picked.length > 0 &&
      !reading &&
      !!version &&
      !versionError &&
      !pathError &&
      (mode === "full" || (baseId !== null && (isZip || baseFiles !== null))),
  );

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) untrack(reset);
    wasOpen = open;
  });

  function reset() {
    const current = versions.find((v) => v.isLatest && v.builds.length) ?? versions.find((v) => v.builds.length);
    picked = [];
    paths = [];
    mode = "full";
    version = nextVersion(current?.version ?? versions[0]?.version, names);
    platform = current?.builds[0]?.platform ?? "windows-x86_64";
    channel = current?.channel ?? "stable";
    baseId = current?.builds[0]?.id ?? null;
    changelog = "";
    publish = true;
    phase = "form";
    progress = null;
    job = null;
    error = null;
    queue = null;
    changed = false;
  }

  // Passt der Ausgangs-Build nicht (mehr) zur Plattform, den neuesten passenden nehmen.
  $effect(() => {
    if (!open || bases.some((b) => b.id === baseId)) return;
    baseId = bases[0]?.id ?? null;
    if (baseId === null) untrack(() => setMode("full"));
  });

  // Dateiliste der Vorversion laden: Sie bestimmt, wohin einzelne Dateien gehören.
  $effect(() => {
    const id = baseId;
    baseFiles = null;
    if (!open || id === null) return;
    let stale = false;
    api.builds.get(id).then(
      (b) => {
        if (stale) return;
        baseFiles = (b.files ?? []).map((f) => f.path);
        place();
      },
      (err) => {
        if (!stale) error = errorMessage(err);
      },
    );
    return () => (stale = true);
  });

  function place() {
    paths = targetPaths(picked, mode === "patch" ? (baseFiles ?? []) : null);
  }

  function setMode(m: "full" | "patch") {
    mode = m;
    place();
  }

  function choose(list: PickedFile[]) {
    if (list.length === 0) return;
    error = null;
    const max = limits?.maxUploadBytes;
    const tooBig = max ? list.find((p) => p.file.size > max) : undefined;
    if (max && tooBig) {
      error = `${tooBig.file.name} ist zu groß (${formatBytes(tooBig.file.size)}). Erlaubt sind höchstens ${formatBytes(max)} pro Datei.`;
      return;
    }
    void queue?.discard();
    queue = null;
    progress = null;
    picked = list;
    // Ein ZIP oder ein Ordner ist meist das ganze Spiel, lose Dateien sind meist nur die geänderten.
    const loose = !isZip && list.every((p) => !p.path.includes("/"));
    setMode(loose && bases.length > 0 ? "patch" : "full");
  }

  function onpick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    if (input.files) choose(fromInput(input.files));
    input.value = "";
  }

  async function ondrop(e: DragEvent) {
    e.preventDefault();
    over = false;
    if (!e.dataTransfer) return;
    reading = true;
    try {
      choose(await fromDrop(e.dataTransfer));
    } catch (err) {
      error = `Die Dateien konnten nicht gelesen werden: ${errorMessage(err)}`;
    } finally {
      reading = false;
    }
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (phase === "form" && canStart) void run();
  }

  async function run() {
    const q = (queue ??= new UploadQueue(
      picked.map((p) => p.file),
      limits?.chunkBytes ?? 32 * 1024 * 1024,
      (p) => (progress = p),
    ));
    phase = "uploading";
    error = null;
    let ids: string[];
    try {
      ids = await q.run();
    } catch (err) {
      phase = "paused";
      error = isAbort(err) ? "Der Upload ist angehalten." : errorMessage(err);
      return;
    }
    phase = "starting";
    try {
      const res = await api.versions.addBuild(gameId, version, {
        platform,
        source: isZip
          ? { type: "upload", uploadId: ids[0] }
          : { type: "uploads", files: ids.map((uploadId, i) => ({ uploadId, path: paths[i].trim().replaceAll("\\", "/") })) },
        format: isZip ? "zip" : "file",
        ...(mode === "patch" && baseId !== null ? { baseBuildId: baseId } : {}),
        createVersion: {
          changelog: changelog.trim() ? changelog : null,
          channel,
          releasedAt: new Date().toISOString(),
          publish,
        },
      });
      changed = true;
      job = res.job;
      phase = "job";
      pollController = new AbortController();
      job = await pollJob(res.job.id, (j) => (job = j), pollController.signal);
      phase = "done";
      changed = false;
      onfinished();
    } catch (err) {
      if (isAbort(err)) return;
      error = errorMessage(err);
      phase = job ? "done" : "form";
    }
  }

  async function discardUpload() {
    const q = queue;
    queue = null;
    progress = null;
    phase = "form";
    error = null;
    await q?.discard();
  }

  /** Nach einem fehlgeschlagenen Import: Die hochgeladenen Dateien liegen noch auf dem Server. */
  function retry() {
    job = null;
    error = null;
    phase = "form";
  }

  function handleClose() {
    pollController?.abort();
    pollController = null;
    const inUse = phase === "job" || phase === "starting" || (phase === "done" && job?.status !== "failed");
    if (!inUse) void queue?.discard();
    queue = null;
    if (changed) onfinished();
  }

  onDestroy(() => {
    pollController?.abort();
    queue?.cancel();
  });

  const result = $derived(job ? importResult(job) : null);
  const pct = $derived(progress && progress.total ? progress.uploaded / progress.total : 0);
  const eta = $derived(progress && progress.rate > 0 ? formatEta((progress.total - progress.uploaded) / progress.rate) : "");
  const fileWord = (n: number) => `${formatNumber(n)} ${n === 1 ? "Datei" : "Dateien"}`;
</script>

<Dialog bind:open title="Update hochladen" wide dismissable={phase !== "uploading" && phase !== "starting"} onclose={handleClose}>
  <form id="update-form" class="stack" onsubmit={submit}>
    {#if error}
      <div class="alert alert-danger" role="alert"><Icon name="alert" /><span>{error}</span></div>
    {/if}

    {#if phase === "form"}
      <div
        class="drop-zone"
        class:over
        role="group"
        aria-label="Dateien für das Update"
        ondragover={(e) => {
          e.preventDefault();
          over = true;
        }}
        ondragleave={() => (over = false)}
        {ondrop}
      >
        <Icon name="upload" size={22} />
        {#if reading}
          <span>Dateien werden gelesen …</span>
        {:else if picked.length === 1}
          <strong style:color="var(--text)">{picked[0].file.name}</strong>
          <span class="small">{formatBytes(totalSize)}{isZip ? " · wird auf dem Server entpackt" : ""}</span>
        {:else if picked.length > 1}
          <strong style:color="var(--text)">{fileWord(picked.length)}</strong>
          <span class="small">{formatBytes(totalSize)}</span>
        {:else}
          <span>ZIP, einzelne Dateien oder einen Ordner hierher ziehen</span>
        {/if}
        <div class="row">
          <button type="button" class="btn btn-sm" onclick={() => filePicker?.click()}>
            <Icon name="file" size={14} /> ZIP oder Dateien wählen
          </button>
          <button type="button" class="btn btn-sm" onclick={() => folderPicker?.click()}>
            <Icon name="folder" size={14} /> Ordner wählen
          </button>
        </div>
        <input bind:this={filePicker} type="file" multiple onchange={onpick} data-testid="update-files" />
        <input bind:this={folderPicker} type="file" webkitdirectory onchange={onpick} data-testid="update-folder" />
      </div>

      {#if picked.length > 0}
        {#if bases.length > 0}
          <div class="stack-sm">
            <div class="segmented" role="group" aria-label="Umfang">
              <button type="button" aria-pressed={mode === "full"} onclick={() => setMode("full")}>Ganzes Spiel</button>
              <button type="button" aria-pressed={mode === "patch"} onclick={() => setMode("patch")}>Nur geänderte Dateien</button>
            </div>
            <p class="small muted" data-testid="update-summary">
              {#if mode === "full"}
                Die neue Version besteht nur aus {isZip ? "dem Inhalt des ZIPs" : "diesen Dateien"}.
              {:else if isZip}
                Dateien aus dem ZIP ersetzen gleichnamige in {base?.version.version} oder kommen dazu. Alles andere bleibt.
              {:else if baseFiles}
                {formatNumber(replaced)} ersetzt, {formatNumber(paths.length - replaced)} neu,
                {formatNumber(baseFiles.length - replaced)} unverändert aus {base?.version.version}.
              {:else}
                Dateiliste von {base?.version.version} wird geladen …
              {/if}
            </p>
          </div>
        {/if}

        {#if !isZip}
          <div class="file-list">
            {#each picked.slice(0, MAX_ROWS) as p, i (p)}
              <div class="file-row">
                <input class="input mono" bind:value={paths[i]} aria-label="Pfad von {p.file.name} im Spielordner" spellcheck="false" />
                <span class="small muted num nowrap">{formatBytes(p.file.size)}</span>
                {#if mode === "patch" && baseFiles}
                  {#if known.has((paths[i] ?? "").trim().toLowerCase())}
                    <span class="badge">ersetzt</span>
                  {:else}
                    <span class="badge badge-accent">neu</span>
                  {/if}
                {/if}
              </div>
            {/each}
          </div>
          {#if picked.length > MAX_ROWS}
            <p class="small muted">… und {fileWord(picked.length - MAX_ROWS)} mehr.</p>
          {/if}
          {#if pathError}<p class="small" style:color="var(--danger)">{pathError}</p>{/if}
        {/if}
      {/if}

      <div class="form-grid">
        <Field label="Neue Version" id="ud-version" error={versionError}>
          <input
            id="ud-version"
            class="input mono"
            bind:value={version}
            required
            maxlength="64"
            placeholder="1.0.1"
            aria-invalid={!!versionError}
            spellcheck="false"
          />
        </Field>
        <Field label="Plattform" id="ud-platform">
          <PlatformSelect id="ud-platform" bind:value={platform} />
        </Field>
        <Field label="Kanal" id="ud-channel" hint="Beta sehen nur Leute im Beta-Kanal.">
          <select id="ud-channel" class="select" bind:value={channel}>
            {#each channels as c (c)}
              <option value={c}>{c === "stable" ? "Stabil" : c === "beta" ? "Beta" : c}</option>
            {/each}
          </select>
        </Field>
        {#if mode === "patch"}
          <Field label="Übrige Dateien aus" id="ud-base">
            <select id="ud-base" class="select" bind:value={baseId}>
              {#each bases as b (b.id)}
                <option value={b.id}>{b.version.version}{b.version.isLatest ? " (aktuell)" : ""}</option>
              {/each}
            </select>
          </Field>
        {/if}
      </div>
      <Field label="Update-Log" optional>
        <MarkdownEditor id="ud-changelog" bind:value={changelog} rows={5} placeholder={"- Neu: …\n- Behoben: …"} />
      </Field>
      <Switch
        bind:checked={publish}
        label="Sofort veröffentlichen"
        description="Sonst bleibt die Version ein Entwurf, den du später veröffentlichst."
      />
    {:else if phase === "uploading" || phase === "paused"}
      <div class="stack">
        <div class="row-between">
          <strong class="truncate">{picked.length === 1 ? picked[0].file.name : fileWord(picked.length)}</strong>
          <span class="small muted num">{formatPercent(pct)}</span>
        </div>
        <ProgressBar value={progress ? pct : null} status={phase === "paused" ? "failed" : null} label="Upload" />
        <div class="row-between small muted num">
          <span>
            {formatBytes(progress?.uploaded ?? 0)} von {formatBytes(totalSize)}
            {#if progress && progress.rate > 0 && phase === "uploading"} · {formatBytes(progress.rate)}/s{/if}
          </span>
          <span>{phase === "uploading" ? eta : ""}</span>
        </div>
      </div>
    {:else if phase === "starting"}
      <div class="row muted"><span class="spinner"></span> Import wird gestartet …</div>
    {:else if job}
      <JobProgress {job} />
      {#if phase === "job"}
        <p class="small muted">Du kannst den Dialog schließen – der Import läuft auf dem Server weiter (siehe „Jobs“).</p>
      {:else if job.status === "succeeded"}
        <div class="alert alert-success" data-testid="update-done">
          <Icon name="check-circle" />
          <span>
            Version <strong>{version}</strong> für {platformLabel(platform)} ist
            {publish ? "veröffentlicht" : "als Entwurf gespeichert"}{#if result}: {fileWord(result.fileCount)}, {formatBytes(result.size)}{/if}.
          </span>
        </div>
      {/if}
    {/if}
  </form>

  {#snippet footer()}
    {#if phase === "form"}
      <button type="button" class="btn" onclick={() => (open = false)}>Abbrechen</button>
      <button type="submit" form="update-form" class="btn btn-primary" disabled={!canStart} data-testid="update-start">
        <Icon name="upload" />
        {publish ? "Hochladen & veröffentlichen" : "Hochladen"}
      </button>
    {:else if phase === "uploading"}
      <button type="button" class="btn" onclick={() => queue?.cancel()}>Anhalten</button>
    {:else if phase === "paused"}
      <button type="button" class="btn btn-danger-ghost" onclick={discardUpload}>Verwerfen</button>
      <button type="button" class="btn btn-primary" onclick={run}><Icon name="refresh" /> Fortsetzen</button>
    {:else if phase === "job"}
      <button type="button" class="btn" onclick={() => (open = false)}>Im Hintergrund weiterlaufen lassen</button>
    {:else if phase === "done"}
      {#if result}
        <button type="button" class="btn" onclick={() => oneditlaunch(result.buildId)}>
          <Icon name="terminal" /> Startkonfiguration prüfen
        </button>
      {/if}
      {#if job?.status === "failed"}
        <button type="button" class="btn" onclick={retry}>Erneut versuchen</button>
      {/if}
      <button type="button" class="btn btn-primary" onclick={() => (open = false)}>Fertig</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .drop-zone {
    cursor: default;
  }
  .file-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 240px;
    overflow-y: auto;
  }
  .file-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .file-row .input {
    flex: 1;
    min-width: 0;
  }
</style>
