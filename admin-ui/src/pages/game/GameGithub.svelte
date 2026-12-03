<script lang="ts">
  import { onDestroy } from "svelte";
  import Icon from "../../components/Icon.svelte";
  import Loading from "../../components/Loading.svelte";
  import ErrorBox from "../../components/ErrorBox.svelte";
  import ChannelBadge from "../../components/ChannelBadge.svelte";
  import JobProgress from "../../components/JobProgress.svelte";
  import ReleasePicker from "../../components/build/ReleasePicker.svelte";
  import LaunchDialog from "../../components/build/LaunchDialog.svelte";
  import GithubImportDialog from "../../components/github/GithubImportDialog.svelte";
  import LinkDialog from "../../components/github/LinkDialog.svelte";
  import LinkStatus from "../../components/github/LinkStatus.svelte";
  import WebhookInfo from "../../components/github/WebhookInfo.svelte";
  import { api, type Game, type GithubLink, type Job, type Release, type ReleaseAsset, type Version } from "../../lib/api";
  import type { Resource as ResourceType } from "../../lib/resource.svelte";
  import { Resource } from "../../lib/resource.svelte";
  import { platformLabel } from "../../lib/platforms";
  import { pollJob, isJobActive } from "../../lib/jobs";
  import { confirmDialog } from "../../lib/confirm.svelte";
  import { toast } from "../../lib/toast.svelte";

  let {
    game,
    versions,
    onchanged,
  }: { game: Game; versions: ResourceType<Version[]>; onchanged: () => Promise<void> } = $props();

  const links = new Resource(async () => (await api.github.links(game.id)).items);

  let repo = $state("");
  let picked = $state<{ release: Release; asset: ReleaseAsset } | null>(null);
  let importOpen = $state(false);
  let linkOpen = $state(false);
  let editingLink = $state<GithubLink | null>(null);
  let launchOpen = $state(false);
  let launchBuildId = $state<number | null>(null);
  let polling = $state<string | null>(null);
  let jobs = $state<Job[]>([]);
  const controller = new AbortController();
  onDestroy(() => controller.abort());

  // Repo aus der ersten Verknüpfung vorbelegen.
  $effect(() => {
    if (!repo && links.data?.length) repo = links.data[0].repo;
  });

  function onselect(release: Release, asset: ReleaseAsset) {
    picked = { release, asset };
    importOpen = true;
  }

  function editLaunch(id: number) {
    importOpen = false;
    launchBuildId = id;
    launchOpen = true;
  }

  function newLink() {
    editingLink = null;
    linkOpen = true;
  }

  function editLink(l: GithubLink) {
    editingLink = l;
    linkOpen = true;
  }

  async function toggleAuto(l: GithubLink) {
    try {
      const updated = await api.github.updateLink(l.id, { autoImport: !l.autoImport });
      links.data = (links.data ?? []).map((x) => (x.id === l.id ? updated : x));
    } catch (err) {
      toast.error(err);
    }
  }

  async function removeLink(l: GithubLink) {
    const ok = await confirmDialog({
      title: "Verknüpfung löschen?",
      message: `Die Verknüpfung mit ${l.repo} (${l.assetPattern}) wird entfernt. Bereits importierte Versionen bleiben erhalten.`,
      confirmLabel: "Löschen",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.github.removeLink(l.id);
      links.data = (links.data ?? []).filter((x) => x.id !== l.id);
      toast.success("Verknüpfung gelöscht.");
    } catch (err) {
      toast.error(err);
    }
  }

  async function poll(l: GithubLink) {
    polling = l.id;
    try {
      const res = await api.github.poll(l.id);
      links.data = (links.data ?? []).map((x) => (x.id === l.id ? res.link : x));
      if (res.jobs.length === 0) {
        toast.info(res.link.lastPollStatus === "error" ? "Prüfung fehlgeschlagen." : "Keine neuen Releases gefunden.");
      } else {
        toast.success(`${res.jobs.length} Import(e) gestartet.`);
        jobs = [...res.jobs, ...jobs];
        for (const j of res.jobs) void follow(j);
      }
    } catch (err) {
      toast.error(err);
    } finally {
      polling = null;
    }
  }

  async function follow(job: Job) {
    if (!isJobActive(job)) return;
    try {
      const final = await pollJob(
        job.id,
        (j) => (jobs = jobs.map((x) => (x.id === j.id ? j : x))),
        controller.signal,
      );
      if (final.status === "succeeded") void onchanged();
    } catch {
      /* abgebrochen */
    }
  }
</script>

<div class="stack-lg">
  <section class="card stack">
    <div>
      <h3 class="section-title">Aus einem Release importieren</h3>
      <p class="small muted">
        Wähle eine Datei aus einem GitHub-Release. Der Server lädt sie selbst herunter, prüft die Prüfsumme und legt
        die Version an. Enthält das Release eine <code>manifest.json</code>, werden die Spieldateien einzeln importiert –
        bei Updates nur die geänderten.
      </p>
    </div>
    <ReleasePicker bind:repo selectedAssetId={picked?.asset.id ?? null} {onselect} />
  </section>

  <section class="card-flush">
    <div class="card-header">
      <div>
        <h3 class="section-title">Verknüpfungen</h3>
        <p>Neue Releases passender Repositories automatisch importieren.</p>
      </div>
      <button type="button" class="btn" onclick={newLink}><Icon name="plus" /> Verknüpfung</button>
    </div>

    {#if jobs.length}
      <div class="stack" style:padding="16px 20px" style:border-bottom="1px solid var(--border)">
        {#each jobs as j (j.id)}
          <div class="stack-sm">
            <span class="small"><strong>Import {j.version ?? ""}</strong></span>
            <JobProgress job={j} />
          </div>
        {/each}
      </div>
    {/if}

    {#if links.loading && !links.data}
      <Loading />
    {:else if links.error && !links.data}
      <div style:padding="16px"><ErrorBox error={links.error} onretry={() => links.load()} /></div>
    {:else if !links.data?.length}
      <p class="muted" style:padding="20px">
        Noch keine Verknüpfung. Lege eine an, damit neue Releases (z. B. <code>*-windows.zip</code> oder Einzeldateien
        laut <code>manifest.json</code>) automatisch als Version erscheinen.
      </p>
    {:else}
      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>Repository &amp; Muster</th>
              <th>Ziel</th>
              <th>Auto</th>
              <th>Status</th>
              <th class="actions-cell"><span class="visually-hidden">Aktionen</span></th>
            </tr>
          </thead>
          <tbody>
            {#each links.data as l (l.id)}
              <tr>
                <td>
                  <a href="https://github.com/{l.repo}" target="_blank" rel="noopener noreferrer" class="mono">{l.repo}</a>
                  <div class="row">
                    <code class="small muted">{l.assetPattern}</code>
                    {#if l.mode === "manifest"}<span class="badge badge-accent" title="Einzeldateien laut manifest.json">Einzeldateien</span>{/if}
                  </div>
                </td>
                <td>
                  <div class="row">
                    <span class="small">{platformLabel(l.platform)}</span>
                    <ChannelBadge channel={l.channel} />
                  </div>
                  <div class="xsmall muted">
                    {l.publish ? "veröffentlicht automatisch" : "als Entwurf"}{l.prereleasesAsBeta ? " · Pre-Releases als Beta" : ""}
                  </div>
                </td>
                <td>
                  <label class="switch" title="Automatischer Import">
                    <input type="checkbox" role="switch" checked={l.autoImport} onchange={() => toggleAuto(l)} aria-label="Automatischer Import" />
                  </label>
                </td>
                <td><LinkStatus link={l} /></td>
                <td class="actions-cell">
                  <div class="row">
                    <button type="button" class="btn btn-sm" onclick={() => poll(l)} disabled={polling === l.id}>
                      {#if polling === l.id}<span class="spinner"></span>{:else}<Icon name="refresh" size={14} />{/if}
                      Jetzt prüfen
                    </button>
                    <button type="button" class="btn btn-sm btn-ghost btn-icon" onclick={() => editLink(l)} aria-label="Bearbeiten" title="Bearbeiten">
                      <Icon name="pencil" size={14} />
                    </button>
                    <button type="button" class="btn btn-sm btn-danger-ghost btn-icon" onclick={() => removeLink(l)} aria-label="Löschen" title="Löschen">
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
  </section>

  <WebhookInfo />
</div>

<GithubImportDialog
  bind:open={importOpen}
  gameId={game.id}
  {repo}
  release={picked?.release ?? null}
  asset={picked?.asset ?? null}
  versions={versions.data ?? []}
  onfinished={onchanged}
  oneditlaunch={editLaunch}
/>
<LinkDialog
  bind:open={linkOpen}
  gameId={game.id}
  link={editingLink}
  defaultRepo={repo}
  onsaved={(l) => {
    toast.success(editingLink ? "Verknüpfung gespeichert." : "Verknüpfung angelegt.");
    const others = (links.data ?? []).filter((x) => x.id !== l.id);
    links.data = editingLink ? (links.data ?? []).map((x) => (x.id === l.id ? l : x)) : [...others, l];
  }}
/>
<LaunchDialog bind:open={launchOpen} buildId={launchBuildId} onsaved={() => toast.success("Build gespeichert.")} />
