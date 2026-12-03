<script lang="ts">
  import Icon from "../Icon.svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import DateTime from "../DateTime.svelte";
  import { api, type Release, type ReleaseAsset } from "../../lib/api";
  import { formatBytes, normalizeRepo, REPO_PATTERN } from "../../lib/format";
  import { platformLabel } from "../../lib/platforms";
  import { session } from "../../lib/session.svelte";

  let {
    repo = $bindable(""),
    selectedAssetId = null,
    onselect,
  }: {
    repo?: string;
    selectedAssetId?: number | null;
    onselect: (release: Release, asset: ReleaseAsset) => void;
  } = $props();

  let releases = $state<Release[] | null>(null);
  let loading = $state(false);
  let error = $state<unknown>(null);
  let loadedRepo = $state("");
  let expanded = $state<Record<number, boolean>>({});

  const normalized = $derived(normalizeRepo(repo));
  const valid = $derived(REPO_PATTERN.test(normalized));
  const tokenConfigured = $derived(session.meta?.features.github.tokenConfigured ?? false);

  async function load(e?: Event) {
    e?.preventDefault();
    if (!valid) return;
    repo = normalized;
    loading = true;
    error = null;
    try {
      releases = (await api.github.releases(normalized)).items;
      loadedRepo = normalized;
      expanded = releases.length ? { [releases[0].id]: true } : {};
    } catch (err) {
      error = err;
      releases = null;
    } finally {
      loading = false;
    }
  }

  /** Spieldateien ohne die manifest.json (die steht als eigene, empfohlene Zeile oben). */
  function otherAssets(rel: Release): ReleaseAsset[] {
    return rel.assets.filter((a) => a.id !== rel.manifestAssetId);
  }

  function manifestAsset(rel: Release): ReleaseAsset | null {
    return rel.assets.find((a) => a.id === rel.manifestAssetId) ?? null;
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Enter") void load(e);
  }
</script>

<div class="stack">
  {#if !tokenConfigured}
    <div class="alert alert-info">
      <Icon name="info" />
      <span>
        Auf dem Server ist kein <code>GITHUB_TOKEN</code> gesetzt: Es gehen nur öffentliche Repositories, und GitHub
        begrenzt die Zahl der Abfragen (60 pro Stunde).
      </span>
    </div>
  {/if}
  <div class="field">
    <label class="field-label" for="rp-repo">Repository</label>
    <div class="input-group">
      <input
        id="rp-repo"
        class="input mono"
        bind:value={repo}
        placeholder="owner/name"
        spellcheck="false"
        autocomplete="off"
        {onkeydown}
      />
      <button type="button" class="btn" onclick={load} disabled={!valid || loading}>
        {#if loading}<span class="spinner"></span>{:else}<Icon name="refresh" />{/if}
        Releases laden
      </button>
    </div>
    <span class="hint">Format <code>owner/name</code> – eine GitHub-Adresse wird automatisch umgewandelt.</span>
  </div>

  {#if error}
    <ErrorBox {error} onretry={() => load()} />
  {:else if releases && releases.length === 0}
    <p class="muted">In <code>{loadedRepo}</code> gibt es keine Releases.</p>
  {:else if releases}
    <div class="stack-sm">
      {#each releases as rel (rel.id)}
        <div class="card-flush">
          <button
            type="button"
            class="row-between"
            style:width="100%"
            style:padding="12px 16px"
            style:border="0"
            style:background="transparent"
            style:color="inherit"
            style:font="inherit"
            style:cursor="pointer"
            style:text-align="left"
            aria-expanded={!!expanded[rel.id]}
            onclick={() => (expanded[rel.id] = !expanded[rel.id])}
          >
            <span class="row">
              <Icon name={expanded[rel.id] ? "chevron-down" : "chevron-right"} />
              <strong>{rel.name || rel.tag}</strong>
              <code class="small muted">{rel.tag}</code>
              {#if rel.prerelease}<span class="badge badge-warning">Pre-Release</span>{/if}
              {#if rel.draft}<span class="badge">Entwurf</span>{/if}
              {#if rel.manifestAssetId !== null}<span class="badge badge-accent" title="Release enthält eine manifest.json">manifest.json</span>{/if}
            </span>
            <span class="small muted">
              <DateTime value={rel.publishedAt} dateOnly /> · {rel.assets.length}
              {rel.assets.length === 1 ? "Datei" : "Dateien"}
            </span>
          </button>
          {#if expanded[rel.id]}
            {#if rel.assets.length === 0}
              <p class="small muted" style:padding="0 16px 12px">Dieses Release hat keine Dateien.</p>
            {:else}
              <ul class="list" style:border-top="1px solid var(--border)">
                {#if manifestAsset(rel)}
                  {@const manifest = manifestAsset(rel) as ReleaseAsset}
                  <li
                    class="row-between"
                    style:padding="10px 16px"
                    style:background={selectedAssetId === manifest.id ? "var(--accent-soft)" : undefined}
                  >
                    <span class="row" style:min-width="0">
                      <Icon name="file" />
                      <span class="stack-sm" style:gap="2px">
                        <strong class="small">Einzeldateien laut manifest.json (empfohlen)</strong>
                        <span class="xsmall muted">
                          Jede Spieldatei ist ein eigenes Asset – bei Updates lädt der Server nur geänderte Dateien.
                        </span>
                      </span>
                    </span>
                    <button
                      type="button"
                      class="btn btn-sm {selectedAssetId === manifest.id ? 'btn-primary' : ''}"
                      onclick={() => onselect(rel, manifest)}
                    >
                      {#if selectedAssetId === manifest.id}<Icon name="check" size={14} /> Ausgewählt{:else}Auswählen{/if}
                    </button>
                  </li>
                {/if}
                {#each otherAssets(rel) as asset (asset.id)}
                  <li
                    class="row-between"
                    style:padding="10px 16px"
                    style:background={selectedAssetId === asset.id ? "var(--accent-soft)" : undefined}
                  >
                    <span class="row" style:min-width="0">
                      <Icon name="package" />
                      <span class="truncate mono small">{asset.name}</span>
                      <span class="xsmall muted nowrap">{formatBytes(asset.size)}</span>
                      {#if asset.platformGuess}
                        <span class="badge badge-accent" title="Vermutete Plattform">{platformLabel(asset.platformGuess)}</span>
                      {/if}
                      {#if asset.digest}
                        <span class="badge" title="GitHub liefert eine Prüfsumme ({asset.digest})"><Icon name="shield" size={12} /> Prüfsumme</span>
                      {/if}
                    </span>
                    <button
                      type="button"
                      class="btn btn-sm {selectedAssetId === asset.id ? 'btn-primary' : ''}"
                      onclick={() => onselect(rel, asset)}
                    >
                      {#if selectedAssetId === asset.id}<Icon name="check" size={14} /> Ausgewählt{:else}Auswählen{/if}
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
            <div class="small" style:padding="0 16px 12px">
              <a href={rel.htmlUrl} target="_blank" rel="noopener noreferrer">Auf GitHub ansehen <Icon name="external" size={12} /></a>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>
