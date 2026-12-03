<script lang="ts">
  import Icon from "../Icon.svelte";
  import { api, errorMessage, isAbort, type ManifestPreview, type Release } from "../../lib/api";
  import { formatBytes } from "../../lib/format";
  import { platformLabel } from "../../lib/platforms";

  /**
   * Liest die manifest.json eines Releases über den Server und zeigt, was ein Import für die gewählte
   * Plattform bedeutet: Dateien, Größe, Startdatei und wie viel tatsächlich neu geladen werden muss.
   */
  let {
    repo,
    release,
    platform,
    version = "",
    preview = $bindable(null),
    importable = $bindable(false),
  }: {
    repo: string;
    release: Release;
    platform: string;
    /** Version, unter der importiert wird (Abgleich mit manifest.version) */
    version?: string;
    preview?: ManifestPreview | null;
    /** true, wenn der Import für diese Plattform voraussichtlich klappt */
    importable?: boolean;
  } = $props();

  let loading = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    const r = repo;
    const id = release.id;
    const assetId = release.manifestAssetId ?? undefined;
    const controller = new AbortController();
    loading = true;
    error = null;
    preview = null;
    api.github
      .manifest(r, id, assetId, controller.signal)
      .then((p) => (preview = p))
      .catch((err) => {
        if (!isAbort(err)) error = errorMessage(err);
      })
      .finally(() => {
        if (!controller.signal.aborted) loading = false;
      });
    return () => controller.abort();
  });

  const build = $derived(preview?.builds.find((b) => b.platform === platform) ?? null);
  const manifestVersion = $derived(preview?.version?.trim().replace(/^v(?=\d)/i, "") || null);
  const versionMismatch = $derived(!!manifestVersion && !!version && manifestVersion !== version);

  $effect(() => {
    importable = !!build && build.missing.length === 0 && build.mismatched.length === 0 && !versionMismatch;
  });
</script>

<div class="stack-sm">
  {#if loading}
    <div class="row muted small"><span class="spinner"></span> manifest.json wird gelesen …</div>
  {:else if error}
    <div class="alert alert-danger" role="alert"><Icon name="alert" /><span>manifest.json: {error}</span></div>
  {:else if preview}
    {#if build}
      <div class="alert alert-info">
        <Icon name="file" />
        <div class="stack-sm">
          <span>
            <strong>{build.fileCount} {build.fileCount === 1 ? "Datei" : "Dateien"}</strong> · {formatBytes(build.size)} ·
            Startdatei <code>{build.executable}</code>
          </span>
          <span class="small muted">
            Neu zu laden: {build.downloadFiles}
            {build.downloadFiles === 1 ? "Datei" : "Dateien"} ({formatBytes(build.downloadBytes)}){#if build.reusedFiles > 0}
              · {build.reusedFiles} schon auf dem Server (gleicher SHA-256){/if}
          </span>
          {#if preview.engine || preview.title}
            <span class="xsmall faint">{[preview.title, preview.engine].filter(Boolean).join(" · ")}</span>
          {/if}
        </div>
      </div>
      {#if build.missing.length}
        <div class="alert alert-danger">
          <Icon name="alert" />
          <span>
            Im Release fehlt das Asset für:
            {#each build.missing as p, i (p)}{i > 0 ? ", " : ""}<code>{p}</code>{/each}
          </span>
        </div>
      {/if}
      {#if build.mismatched.length}
        <div class="alert alert-danger">
          <Icon name="alert" />
          <span>
            Größe oder Prüfsumme der Assets passt nicht zur manifest.json:
            {#each build.mismatched as p, i (p)}{i > 0 ? ", " : ""}<code>{p}</code>{/each}
          </span>
        </div>
      {/if}
      {#if versionMismatch}
        <div class="alert alert-warning">
          <Icon name="alert" />
          <span>Die manifest.json nennt Version <code>{manifestVersion}</code>, importiert wird <code>{version}</code>.</span>
        </div>
      {/if}
    {:else}
      <div class="alert alert-warning">
        <Icon name="alert" />
        <span>
          Die manifest.json enthält keinen Build für {platformLabel(platform)}. Vorhanden:
          {preview.builds.map((b) => platformLabel(b.platform)).join(", ")}.
        </span>
      </div>
    {/if}
  {/if}
</div>
