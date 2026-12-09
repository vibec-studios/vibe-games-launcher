<script lang="ts">
  import { onDestroy } from "svelte";
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import JobStatusBadge from "../components/JobStatusBadge.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";
  import DateTime from "../components/DateTime.svelte";
  import { api } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { formatBytes, formatNumber, plural } from "../lib/format";
  import { href } from "../lib/router.svelte";
  import { session } from "../lib/session.svelte";
  import { JOB_KIND_LABELS, isJobActive } from "../lib/jobs";

  const overview = new Resource(() => api.overview());

  // Solange Jobs laufen, regelmäßig aktualisieren.
  const timer = setInterval(() => {
    if (overview.data?.recentJobs.some(isJobActive)) void overview.reload();
  }, 2000);
  onDestroy(() => clearInterval(timer));

  const gh = $derived(session.meta?.features.github);
</script>

<div class="page-header">
  <div>
    <h1>Übersicht</h1>
    <p>{session.meta?.sourceName ?? ""}{session.meta?.publicUrl ? ` · ${session.meta.publicUrl}` : ""}</p>
  </div>
  <div class="actions">
    <a class="btn" href={href("/games")}><Icon name="gamepad" /> Spiele verwalten</a>
  </div>
</div>

{#if overview.loading && !overview.data}
  <Loading />
{:else if overview.error && !overview.data}
  <ErrorBox error={overview.error} onretry={() => overview.load()} />
{:else if overview.data}
  {@const o = overview.data}
  <div class="stack-lg">
    {#if o.earlyAccess?.pending}
      <div class="alert alert-info">
        <Icon name="ticket" />
        <span class="grow">
          {o.earlyAccess.pending === 1 ? "1 offene Anfrage" : `${formatNumber(o.earlyAccess.pending)} offene Anfragen`} für Early Access.
        </span>
        <a class="btn btn-sm" href={href("/early-access")}>Ansehen</a>
      </div>
    {/if}
    <div class="grid-4">
      <a class="card stat" href={href("/games")} style:color="inherit" style:text-decoration="none">
        <span class="stat-label">Spiele</span>
        <span class="stat-value">{formatNumber(o.games.total)}</span>
        <span class="stat-sub">
          {formatNumber(o.games.public)} öffentlich · {formatNumber(o.games.hidden)} versteckt · {formatNumber(
            o.games.draft,
          )} Entwurf{#if o.games.earlyAccess}&nbsp;· {formatNumber(o.games.earlyAccess)} Early Access{/if}
        </span>
      </a>
      <div class="card stat">
        <span class="stat-label">Versionen</span>
        <span class="stat-value">{formatNumber(o.versions)}</span>
        <span class="stat-sub">{plural(o.builds, "Build", "Builds")}</span>
      </div>
      <a class="card stat" href={href("/storage")} style:color="inherit" style:text-decoration="none">
        <span class="stat-label">Speicher</span>
        <span class="stat-value">{formatBytes(o.storage.blobBytes)}</span>
        <span class="stat-sub">{formatNumber(o.storage.blobCount)} Dateien (Blobs)</span>
      </a>
      <a class="card stat" href={href("/github")} style:color="inherit" style:text-decoration="none">
        <span class="stat-label">GitHub</span>
        <span class="stat-value">{formatNumber(o.github.links)}</span>
        <span class="stat-sub">
          {formatNumber(o.github.autoLinks)} mit Auto-Import
        </span>
      </a>
    </div>

    <div class="grid-main-side">
      <section class="card-flush">
        <div class="card-header">
          <div>
            <h3 class="section-title">Letzte Jobs</h3>
            <p>Importe und Speicherbereinigungen</p>
          </div>
          <a class="btn btn-sm btn-ghost" href={href("/jobs")}>Alle Jobs <Icon name="chevron-right" size={14} /></a>
        </div>
        {#if o.recentJobs.length === 0}
          <p class="muted" style:padding="24px">Noch keine Jobs. Sobald du einen Build hochlädst, erscheint er hier.</p>
        {:else}
          <ul class="list">
            {#each o.recentJobs as job (job.id)}
              <li class="stack-sm">
                <div class="row-between">
                  <div class="row">
                    <strong>{JOB_KIND_LABELS[job.kind] ?? job.kind}</strong>
                    {#if job.gameId}
                      <a class="small" href={href(`/games/${job.gameId}/versions`)}>
                        {job.gameId}{job.version ? ` ${job.version}` : ""}
                      </a>
                    {/if}
                  </div>
                  <div class="row">
                    <span class="small muted"><DateTime value={job.createdAt} relative /></span>
                    <JobStatusBadge status={job.status} />
                  </div>
                </div>
                {#if isJobActive(job)}
                  <ProgressBar value={job.progress} />
                {/if}
                {#if job.error}
                  <p class="small danger-text">{job.error.message}</p>
                {:else if job.message && isJobActive(job)}
                  <p class="small muted">{job.message}</p>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <section class="card stack">
        <h3 class="section-title">GitHub-Status</h3>
        <dl class="kv">
          <dt>Token</dt>
          <dd>
            {#if gh?.tokenConfigured}
              <span class="badge badge-success"><span class="dot"></span>Hinterlegt</span>
            {:else}
              <span class="badge badge-warning"><span class="dot"></span>Nicht gesetzt</span>
            {/if}
          </dd>
          <dt>Webhook</dt>
          <dd>
            {#if gh?.webhookConfigured}
              <span class="badge badge-success"><span class="dot"></span>Eingerichtet</span>
            {:else}
              <span class="badge"><span class="dot"></span>Nicht eingerichtet</span>
            {/if}
          </dd>
          <dt>Abfrage</dt>
          <dd>alle {gh?.pollMinutes ?? "–"} Minuten</dd>
          <dt>Verknüpfungen</dt>
          <dd>{formatNumber(o.github.links)} ({formatNumber(o.github.autoLinks)} automatisch)</dd>
          <dt>Letzte Abfrage</dt>
          <dd><DateTime value={o.github.lastPollAt} relative empty="noch nie" /></dd>
        </dl>
        {#if !gh?.tokenConfigured}
          <p class="small muted">
            Ohne Token sind nur öffentliche Repositories möglich, und GitHub begrenzt die Zahl der Abfragen.
          </p>
        {/if}
      </section>
    </div>
  </div>
{/if}
