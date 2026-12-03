<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import ChannelBadge from "../components/ChannelBadge.svelte";
  import LinkStatus from "../components/github/LinkStatus.svelte";
  import LinkDialog from "../components/github/LinkDialog.svelte";
  import WebhookInfo from "../components/github/WebhookInfo.svelte";
  import { api, type Game, type GithubLink } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { platformLabel } from "../lib/platforms";
  import { href } from "../lib/router.svelte";
  import { confirmDialog } from "../lib/confirm.svelte";
  import { toast } from "../lib/toast.svelte";

  const links = new Resource(async () => (await api.github.links()).items);
  const games = new Resource(async () => (await api.games.list()).items);

  const titles = $derived(new Map((games.data ?? []).map((g: Game) => [g.id, g.title])));
  const errors = $derived((links.data ?? []).filter((l) => l.lastPollStatus === "error").length);

  let polling = $state<string | null>(null);
  let editOpen = $state(false);
  let editing = $state<GithubLink | null>(null);

  async function poll(l: GithubLink) {
    polling = l.id;
    try {
      const res = await api.github.poll(l.id);
      links.data = (links.data ?? []).map((x) => (x.id === l.id ? res.link : x));
      if (res.jobs.length) toast.success(`${res.jobs.length} Import(e) gestartet – siehe Jobs.`);
      else toast.info(res.link.lastPollStatus === "error" ? "Prüfung fehlgeschlagen." : "Keine neuen Releases gefunden.");
    } catch (err) {
      toast.error(err);
    } finally {
      polling = null;
    }
  }

  async function toggleAuto(l: GithubLink) {
    try {
      const updated = await api.github.updateLink(l.id, { autoImport: !l.autoImport });
      links.data = (links.data ?? []).map((x) => (x.id === l.id ? updated : x));
    } catch (err) {
      toast.error(err);
    }
  }

  async function remove(l: GithubLink) {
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
</script>

<div class="page-header">
  <div>
    <h1>GitHub</h1>
    <p>Alle Verknüpfungen zwischen Spielen und GitHub-Repositories.</p>
  </div>
  <div class="actions">
    <button type="button" class="btn" onclick={() => links.load()}><Icon name="refresh" /> Aktualisieren</button>
  </div>
</div>

<div class="stack-lg">
  {#if errors > 0}
    <div class="alert alert-danger">
      <Icon name="alert" />
      <span>{errors} {errors === 1 ? "Verknüpfung meldet" : "Verknüpfungen melden"} einen Fehler bei der letzten Abfrage.</span>
    </div>
  {/if}

  <section class="card-flush">
    {#if links.loading && !links.data}
      <Loading />
    {:else if links.error && !links.data}
      <div style:padding="16px"><ErrorBox error={links.error} onretry={() => links.load()} /></div>
    {:else if !links.data?.length}
      <EmptyState
        icon="github"
        title="Keine Verknüpfungen"
        text="Verknüpfungen legst du im Spiel unter „GitHub“ an."
      >
        {#snippet actions()}
          <a class="btn" href={href("/games")}>Zu den Spielen</a>
        {/snippet}
      </EmptyState>
    {:else}
      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>Spiel</th>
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
                  <a href={href(`/games/${l.gameId}/github`)}>{titles.get(l.gameId) ?? l.gameId}</a>
                  <div class="xsmall faint mono">{l.gameId}</div>
                </td>
                <td>
                  <a href="https://github.com/{l.repo}" target="_blank" rel="noopener noreferrer" class="mono">{l.repo}</a>
                  <div class="row">
                    <code class="small muted">{l.assetPattern}</code>
                    {#if l.mode === "manifest"}<span class="badge badge-accent" title="Einzeldateien laut manifest.json">Einzeldateien</span>{/if}
                  </div>
                </td>
                <td>
                  <div class="row"><span class="small">{platformLabel(l.platform)}</span><ChannelBadge channel={l.channel} /></div>
                  <div class="xsmall muted">{l.publish ? "veröffentlicht automatisch" : "als Entwurf"}</div>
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
                    <button
                      type="button"
                      class="btn btn-sm btn-ghost btn-icon"
                      onclick={() => {
                        editing = l;
                        editOpen = true;
                      }}
                      aria-label="Bearbeiten"
                      title="Bearbeiten"
                    >
                      <Icon name="pencil" size={14} />
                    </button>
                    <button type="button" class="btn btn-sm btn-danger-ghost btn-icon" onclick={() => remove(l)} aria-label="Löschen" title="Löschen">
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

{#if editing}
  <LinkDialog
    bind:open={editOpen}
    gameId={editing.gameId}
    link={editing}
    onsaved={(l) => {
      links.data = (links.data ?? []).map((x) => (x.id === l.id ? l : x));
      toast.success("Verknüpfung gespeichert.");
    }}
  />
{/if}
