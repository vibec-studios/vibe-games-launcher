<script lang="ts">
  import { onDestroy } from "svelte";
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import JobStatusBadge from "../components/JobStatusBadge.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";
  import DateTime from "../components/DateTime.svelte";
  import Pagination from "../components/Pagination.svelte";
  import { api } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { JOB_KIND_LABELS, JOB_PHASE_LABELS, importResult, isJobActive } from "../lib/jobs";
  import { formatBytes, formatPercent } from "../lib/format";
  import { platformLabel } from "../lib/platforms";
  import { href } from "../lib/router.svelte";

  const LIMIT = 50;
  let offset = $state(0);
  let gameId = $state("");

  const jobs = new Resource(() => api.jobs.list(LIMIT, offset, gameId || undefined), false);
  const games = new Resource(async () => (await api.games.list()).items);

  $effect(() => {
    void offset;
    void gameId;
    void jobs.load(true);
  });

  const timer = setInterval(() => {
    if (jobs.data?.items.some(isJobActive)) void jobs.reload();
  }, 1500);
  onDestroy(() => clearInterval(timer));

  function duration(start: string | null, end: string | null): string {
    if (!start || !end) return "";
    const s = Math.max(0, (new Date(end).getTime() - new Date(start).getTime()) / 1000);
    return s < 60 ? `${Math.round(s)} s` : `${Math.floor(s / 60)} Min. ${Math.round(s % 60)} s`;
  }
</script>

<div class="page-header">
  <div>
    <h1>Jobs</h1>
    <p>Hintergrundaufgaben wie Build-Importe und Speicherbereinigungen.</p>
  </div>
  <div class="actions">
    <select
      class="select"
      style:width="auto"
      bind:value={gameId}
      onchange={() => (offset = 0)}
      aria-label="Nach Spiel filtern"
    >
      <option value="">Alle Spiele</option>
      {#each games.data ?? [] as g (g.id)}
        <option value={g.id}>{g.title}</option>
      {/each}
    </select>
    <button type="button" class="btn" onclick={() => jobs.load(true)}><Icon name="refresh" /> Aktualisieren</button>
  </div>
</div>

<section class="card-flush">
  {#if jobs.loading && !jobs.data}
    <Loading />
  {:else if jobs.error && !jobs.data}
    <div style:padding="16px"><ErrorBox error={jobs.error} onretry={() => jobs.load()} /></div>
  {:else if jobs.data && jobs.data.items.length === 0}
    <EmptyState icon="activity" title="Keine Jobs" text="Hier erscheinen Importe, sobald du Builds hinzufügst." />
  {:else if jobs.data}
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Job</th>
            <th>Status</th>
            <th style:min-width="220px">Fortschritt</th>
            <th>Gestartet</th>
          </tr>
        </thead>
        <tbody>
          {#each jobs.data.items as job (job.id)}
            {@const r = importResult(job)}
            <tr>
              <td>
                <strong>{JOB_KIND_LABELS[job.kind] ?? job.kind}</strong>
                {#if job.gameId}
                  <div class="small">
                    <a href={href(`/games/${job.gameId}/versions`)}>{job.gameId}</a>
                    {#if job.version}<span class="mono muted"> {job.version}</span>{/if}
                    {#if r}<span class="muted"> · {platformLabel(r.platform)}</span>{/if}
                  </div>
                {/if}
                <div class="xsmall faint mono">{job.id}</div>
              </td>
              <td><JobStatusBadge status={job.status} /></td>
              <td>
                {#if isJobActive(job)}
                  <div class="stack-sm">
                    <ProgressBar value={job.status === "queued" ? null : job.progress} />
                    <span class="xsmall muted">
                      {job.phase ? (JOB_PHASE_LABELS[job.phase] ?? job.phase) : ""}
                      {job.progress !== null ? ` · ${formatPercent(job.progress)}` : ""}
                      {job.bytesTotal ? ` · ${formatBytes(job.bytesDone)} / ${formatBytes(job.bytesTotal)}` : ""}
                    </span>
                    {#if job.message}<span class="xsmall muted">{job.message}</span>{/if}
                  </div>
                {:else if job.error}
                  <span class="small danger-text">{job.error.message}</span>
                  <div class="xsmall faint mono">{job.error.code}</div>
                {:else if r}
                  <span class="small muted">{r.fileCount} Dateien · {formatBytes(r.size)}</span>
                {:else if job.message}
                  <span class="small muted">{job.message}</span>
                {:else}
                  <span class="faint">–</span>
                {/if}
              </td>
              <td class="small">
                <DateTime value={job.startedAt ?? job.createdAt} relative />
                {#if job.finishedAt}<div class="xsmall faint">Dauer {duration(job.startedAt, job.finishedAt)}</div>{/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <Pagination total={jobs.data.total} limit={LIMIT} bind:offset />
  {/if}
</section>
