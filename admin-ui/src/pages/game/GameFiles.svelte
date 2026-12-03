<script lang="ts">
  import Icon from "../../components/Icon.svelte";
  import Loading from "../../components/Loading.svelte";
  import ErrorBox from "../../components/ErrorBox.svelte";
  import EmptyState from "../../components/EmptyState.svelte";
  import FileTree from "../../components/FileTree.svelte";
  import DateTime from "../../components/DateTime.svelte";
  import LaunchDialog from "../../components/build/LaunchDialog.svelte";
  import { api, type Build, type Version } from "../../lib/api";
  import type { Resource } from "../../lib/resource.svelte";
  import { formatBytes, formatNumber } from "../../lib/format";
  import { platformLabel } from "../../lib/platforms";
  import { router } from "../../lib/router.svelte";
  import { confirmDialog } from "../../lib/confirm.svelte";
  import { toast } from "../../lib/toast.svelte";

  let { versions, onchanged }: { versions: Resource<Version[]>; onchanged: () => Promise<void> } = $props();

  const list = $derived(versions.data ?? []);
  const allBuilds = $derived(list.flatMap((v) => v.builds.map((b) => ({ version: v, build: b }))));

  const selectedId = $derived.by(() => {
    const q = Number(router.query.get("build"));
    if (q && allBuilds.some((x) => x.build.id === q)) return q;
    return allBuilds[0]?.build.id ?? null;
  });

  const selected = $derived(allBuilds.find((x) => x.build.id === selectedId) ?? null);

  let detail = $state<Build | null>(null);
  let loading = $state(false);
  let error = $state<unknown>(null);
  let launchOpen = $state(false);

  async function load(id: number) {
    loading = true;
    error = null;
    try {
      const b = await api.builds.get(id);
      if (id === selectedId) detail = b;
    } catch (err) {
      error = err;
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    const id = selectedId;
    detail = null;
    if (id !== null) void load(id);
  });

  function select(e: Event) {
    const id = (e.currentTarget as HTMLSelectElement).value;
    void router.navigate(`${router.path}?build=${id}`, { replace: true });
  }

  async function removeBuild() {
    if (!selected) return;
    const ok = await confirmDialog({
      title: "Build löschen?",
      message: `Der Build für ${platformLabel(selected.build.platform)} in Version ${selected.version.version} wird gelöscht.`,
      confirmLabel: "Löschen",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.builds.remove(selected.build.id);
      toast.success("Build gelöscht.");
      await router.navigate(router.path, { replace: true });
      await onchanged();
    } catch (err) {
      toast.error(err);
    }
  }
</script>

{#if versions.loading && !versions.data}
  <Loading />
{:else if versions.error && !versions.data}
  <ErrorBox error={versions.error} onretry={() => versions.load()} />
{:else if allBuilds.length === 0}
  <div class="card">
    <EmptyState icon="folder" title="Noch keine Builds" text="Sobald eine Version einen Build hat, kannst du hier seine Dateien ansehen." />
  </div>
{:else}
  <div class="stack">
    <div class="row-between" style:align-items="flex-end">
      <div class="field" style:min-width="min(420px, 100%)">
        <label class="field-label" for="gf-build">Build</label>
        <select id="gf-build" class="select" value={String(selectedId)} onchange={select}>
          {#each list.filter((v) => v.builds.length) as v (v.id)}
            <optgroup label="Version {v.version}{v.published ? '' : ' (Entwurf)'}">
              {#each v.builds as b (b.id)}
                <option value={String(b.id)}>{v.version} · {platformLabel(b.platform)} · {formatBytes(b.size)}</option>
              {/each}
            </optgroup>
          {/each}
        </select>
      </div>
      {#if selected}
        <div class="row">
          <button type="button" class="btn" onclick={() => (launchOpen = true)}><Icon name="terminal" /> Startkonfiguration</button>
          <button type="button" class="btn btn-danger-ghost" onclick={removeBuild}><Icon name="trash" /> Build löschen</button>
        </div>
      {/if}
    </div>

    {#if selected}
      <div class="card">
        <dl class="kv">
          <dt>Plattform</dt>
          <dd>{platformLabel(selected.build.platform)} <code class="small faint">{selected.build.platform}</code></dd>
          <dt>Größe</dt>
          <dd>{formatBytes(selected.build.size)} in {formatNumber(selected.build.fileCount)} Dateien</dd>
          <dt>Startdatei</dt>
          <dd>
            {#if selected.build.launch.executable}
              <code>{selected.build.launch.executable}</code>
              {#if selected.build.launch.args.length}<code class="faint"> {selected.build.launch.args.join(" ")}</code>{/if}
            {:else}
              <span class="badge badge-warning">nicht festgelegt</span>
            {/if}
          </dd>
          {#if selected.build.launch.workingDir}
            <dt>Arbeitsverzeichnis</dt>
            <dd><code>{selected.build.launch.workingDir}</code></dd>
          {/if}
          {#if Object.keys(selected.build.launch.env).length}
            <dt>Umgebung</dt>
            <dd>
              {#each Object.entries(selected.build.launch.env) as [k, val] (k)}
                <div><code>{k}={val}</code></div>
              {/each}
            </dd>
          {/if}
          <dt>Herkunft</dt>
          <dd>{selected.build.origin ?? "–"}</dd>
          <dt>Hinzugefügt</dt>
          <dd><DateTime value={selected.build.createdAt} /></dd>
        </dl>
      </div>
    {/if}

    {#if loading && !detail}
      <Loading label="Dateiliste wird geladen …" />
    {:else if error}
      <ErrorBox {error} onretry={() => selectedId !== null && load(selectedId)} />
    {:else if detail}
      <FileTree files={detail.files ?? []} executable={detail.launch.executable} />
    {/if}
  </div>
{/if}

<LaunchDialog
  bind:open={launchOpen}
  buildId={selectedId}
  onsaved={() => {
    toast.success("Build gespeichert.");
    void onchanged();
    if (selectedId !== null) void load(selectedId);
  }}
/>
