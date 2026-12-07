<script lang="ts">
  import Icon from "../../components/Icon.svelte";
  import Loading from "../../components/Loading.svelte";
  import ErrorBox from "../../components/ErrorBox.svelte";
  import EmptyState from "../../components/EmptyState.svelte";
  import ChannelBadge from "../../components/ChannelBadge.svelte";
  import DateTime from "../../components/DateTime.svelte";
  import Markdown from "../../components/Markdown.svelte";
  import VersionDialog from "../../components/build/VersionDialog.svelte";
  import AddBuildDialog from "../../components/build/AddBuildDialog.svelte";
  import UpdateDialog from "../../components/build/UpdateDialog.svelte";
  import LaunchDialog from "../../components/build/LaunchDialog.svelte";
  import { api, type Build, type Game, type Version } from "../../lib/api";
  import type { Resource } from "../../lib/resource.svelte";
  import { formatBytes, formatNumber } from "../../lib/format";
  import { platformLabel } from "../../lib/platforms";
  import { href } from "../../lib/router.svelte";
  import { confirmDialog } from "../../lib/confirm.svelte";
  import { toast } from "../../lib/toast.svelte";

  let {
    game,
    versions,
    onchanged,
  }: { game: Game; versions: Resource<Version[]>; onchanged: () => Promise<void> } = $props();

  let versionDialog = $state(false);
  let updateDialog = $state(false);
  let editing = $state<Version | null>(null);
  let buildDialog = $state(false);
  let buildFor = $state<Version | null>(null);
  let launchDialog = $state(false);
  let launchBuildId = $state<number | null>(null);
  let expandedLog = $state<Record<number, boolean>>({});
  let toggling = $state<number | null>(null);

  const list = $derived(versions.data ?? []);
  const versionNames = $derived(list.map((v) => v.version));

  function newVersion() {
    editing = null;
    versionDialog = true;
  }

  function editVersion(v: Version) {
    editing = v;
    versionDialog = true;
  }

  function addBuild(v: Version) {
    buildFor = v;
    buildDialog = true;
  }

  function editLaunch(id: number) {
    buildDialog = false;
    updateDialog = false;
    launchBuildId = id;
    launchDialog = true;
  }

  async function onVersionSaved(v: Version) {
    toast.success(editing ? `Version ${v.version} gespeichert.` : `Version ${v.version} angelegt.`);
    await onchanged();
  }

  async function togglePublished(v: Version) {
    toggling = v.id;
    try {
      await api.versions.update(game.id, v.version, { published: !v.published });
      toast.success(v.published ? `Version ${v.version} ist jetzt ein Entwurf.` : `Version ${v.version} ist veröffentlicht.`);
      await onchanged();
    } catch (err) {
      toast.error(err);
    } finally {
      toggling = null;
    }
  }

  async function removeVersion(v: Version) {
    const ok = await confirmDialog({
      title: `Version ${v.version} löschen?`,
      message:
        v.builds.length > 0
          ? `Die Version und ihre ${v.builds.length} Build(s) werden gelöscht. Spieler mit dieser Version erhalten das nächste verfügbare Update.`
          : "Die Version wird gelöscht.",
      confirmLabel: "Löschen",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.versions.remove(game.id, v.version);
      toast.success(`Version ${v.version} gelöscht.`);
      await onchanged();
    } catch (err) {
      toast.error(err);
    }
  }

  async function removeBuild(v: Version, b: Build) {
    const ok = await confirmDialog({
      title: "Build löschen?",
      message: `Der Build für ${platformLabel(b.platform)} in Version ${v.version} wird gelöscht.`,
      confirmLabel: "Löschen",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.builds.remove(b.id);
      toast.success("Build gelöscht.");
      await onchanged();
    } catch (err) {
      toast.error(err);
    }
  }
</script>

<div class="stack">
  <div class="row-between">
    <p class="muted">Neueste zuerst. Der Launcher bietet immer die aktuelle Version des gewählten Kanals an.</p>
    <div class="row">
      <button type="button" class="btn" onclick={newVersion}><Icon name="plus" /> Leere Version</button>
      <button type="button" class="btn btn-primary" onclick={() => (updateDialog = true)} data-testid="upload-update">
        <Icon name="upload" /> Update hochladen
      </button>
    </div>
  </div>

  {#if versions.loading && !versions.data}
    <Loading />
  {:else if versions.error && !versions.data}
    <ErrorBox error={versions.error} onretry={() => versions.load()} />
  {:else if list.length === 0}
    <div class="card">
      <EmptyState
        icon="tag"
        title="Noch keine Versionen"
        text="Lade ein ZIP oder die Spieldateien hoch – oder importiere direkt aus einem GitHub-Release."
      >
        {#snippet actions()}
          <button type="button" class="btn btn-primary" onclick={() => (updateDialog = true)}><Icon name="upload" /> Dateien hochladen</button>
          <a class="btn" href={href(`/games/${game.id}/github`)}><Icon name="github" /> Aus GitHub importieren</a>
        {/snippet}
      </EmptyState>
    </div>
  {:else}
    {#each list as v (v.id)}
      <section class="card-flush">
        <div class="card-header" style:align-items="flex-start">
          <div class="stack-sm" style:gap="6px" style:min-width="0">
            <div class="row">
              <h3 class="mono" style:font-size="1.05rem">{v.version}</h3>
              <ChannelBadge channel={v.channel} />
              {#if v.published}
                <span class="badge badge-success"><span class="dot"></span>Veröffentlicht</span>
              {:else}
                <span class="badge"><span class="dot"></span>Entwurf</span>
              {/if}
              {#if v.isLatest}
                <span class="badge badge-accent" title="Effektive latest-Version"><Icon name="star" size={12} /> Aktuell</span>
              {/if}
            </div>
            {#if v.title}<span>{v.title}</span>{/if}
            <span class="small muted">
              {#if v.releasedAt}Datum: <DateTime value={v.releasedAt} />{:else}Angelegt: <DateTime value={v.createdAt} />{/if}
              {#if v.origin} · {v.origin}{/if}
            </span>
          </div>
          <div class="row">
            <button type="button" class="btn btn-sm" onclick={() => addBuild(v)}><Icon name="plus" size={14} /> Build</button>
            <button type="button" class="btn btn-sm" onclick={() => togglePublished(v)} disabled={toggling === v.id}>
              {v.published ? "Zurückziehen" : "Veröffentlichen"}
            </button>
            <button type="button" class="btn btn-sm btn-ghost btn-icon" onclick={() => editVersion(v)} aria-label="Version {v.version} bearbeiten" title="Bearbeiten">
              <Icon name="pencil" size={14} />
            </button>
            <button type="button" class="btn btn-sm btn-danger-ghost btn-icon" onclick={() => removeVersion(v)} aria-label="Version {v.version} löschen" title="Löschen">
              <Icon name="trash" size={14} />
            </button>
          </div>
        </div>

        {#if v.builds.length === 0}
          <div class="row" style:padding="16px 20px">
            <span class="muted small">
              {#if v.prunedAt}
                Dateien automatisch bereinigt (<DateTime value={v.prunedAt} />) – die Version lässt sich nicht mehr installieren.
              {:else}
                Noch kein Build – ohne Build kann die Version nicht installiert werden.
              {/if}
            </span>
            <button type="button" class="link-btn small" onclick={() => addBuild(v)}>Build hinzufügen</button>
          </div>
        {:else}
          <div class="table-wrap">
            <table class="table">
              <thead>
                <tr>
                  <th>Plattform</th>
                  <th class="text-right">Größe</th>
                  <th>Startdatei</th>
                  <th>Hinzugefügt</th>
                  <th class="actions-cell"><span class="visually-hidden">Aktionen</span></th>
                </tr>
              </thead>
              <tbody>
                {#each v.builds as b (b.id)}
                  <tr>
                    <td>
                      <strong>{platformLabel(b.platform)}</strong>
                      <div class="xsmall faint mono">{b.platform}</div>
                    </td>
                    <td class="text-right num nowrap">
                      {formatBytes(b.size)}
                      <div class="xsmall faint">{formatNumber(b.fileCount)} Dateien</div>
                    </td>
                    <td>
                      {#if b.launch.executable}
                        <code class="small">{b.launch.executable}</code>
                        {#if b.launch.args.length}<span class="xsmall faint"> {b.launch.args.join(" ")}</span>{/if}
                      {:else}
                        <span class="badge badge-warning">Fehlt</span>
                      {/if}
                    </td>
                    <td class="small muted">
                      <DateTime value={b.createdAt} relative />
                      {#if b.origin}<div class="xsmall faint truncate" style:max-width="220px" title={b.origin}>{b.origin}</div>{/if}
                    </td>
                    <td class="actions-cell">
                      <div class="row">
                        <button type="button" class="btn btn-sm" onclick={() => editLaunch(b.id)}>
                          <Icon name="terminal" size={14} /> Start
                        </button>
                        <a class="btn btn-sm btn-ghost btn-icon" href={href(`/games/${game.id}/files?build=${b.id}`)} title="Dateien" aria-label="Dateien anzeigen">
                          <Icon name="folder" size={14} />
                        </a>
                        <button type="button" class="btn btn-sm btn-danger-ghost btn-icon" onclick={() => removeBuild(v, b)} title="Build löschen" aria-label="Build löschen">
                          <Icon name="trash" size={14} />
                        </button>
                      </div>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}

        {#if v.changelog}
          <div style:border-top="1px solid var(--border)" style:padding="12px 20px">
            <button type="button" class="link-btn small row" onclick={() => (expandedLog[v.id] = !expandedLog[v.id])} aria-expanded={!!expandedLog[v.id]}>
              <Icon name={expandedLog[v.id] ? "chevron-down" : "chevron-right"} size={14} />
              Update-Log {expandedLog[v.id] ? "ausblenden" : "anzeigen"}
            </button>
            {#if expandedLog[v.id]}
              <div style:margin-top="12px"><Markdown source={v.changelog} /></div>
            {/if}
          </div>
        {/if}
      </section>
    {/each}
  {/if}
</div>

<VersionDialog bind:open={versionDialog} gameId={game.id} version={editing} existing={versionNames} onsaved={onVersionSaved} />
<UpdateDialog bind:open={updateDialog} gameId={game.id} versions={list} onfinished={onchanged} oneditlaunch={editLaunch} />
<AddBuildDialog
  bind:open={buildDialog}
  gameId={game.id}
  version={buildFor}
  onfinished={onchanged}
  oneditlaunch={editLaunch}
/>
<LaunchDialog
  bind:open={launchDialog}
  buildId={launchBuildId}
  onsaved={() => {
    toast.success("Build gespeichert.");
    void onchanged();
  }}
/>
