<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import DateTime from "../components/DateTime.svelte";
  import { api, type GcResult } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { formatBytes, formatNumber } from "../lib/format";
  import { href } from "../lib/router.svelte";
  import { confirmDialog } from "../lib/confirm.svelte";
  import { toast } from "../lib/toast.svelte";

  const storage = new Resource(() => api.storage.get());

  let running = $state(false);
  let result = $state<GcResult | null>(null);

  const maxGame = $derived(Math.max(1, ...(storage.data?.games ?? []).map((g) => g.bytes)));
  const games = $derived([...(storage.data?.games ?? [])].sort((a, b) => b.bytes - a.bytes));

  async function gc() {
    const s = storage.data;
    const ok = await confirmDialog({
      title: "Speicher bereinigen?",
      message: `Nicht mehr verwendete Dateien und Medien, die älter als ${s?.gcGraceHours ?? 24} Stunden sind, werden endgültig gelöscht. Laufende Uploads und Importe bleiben unberührt.`,
      confirmLabel: "Bereinigen",
    });
    if (!ok) return;
    running = true;
    result = null;
    try {
      result = await api.storage.gc();
      toast.success(`Bereinigt: ${formatBytes(result.freedBytes)} freigegeben.`);
      await storage.reload();
    } catch (err) {
      toast.error(err);
    } finally {
      running = false;
    }
  }
</script>

<div class="page-header">
  <div>
    <h1>Speicher</h1>
    <p>Alle Dateien liegen inhaltsadressiert (SHA-256) im Blob-Speicher – gleiche Dateien nur einmal.</p>
  </div>
  <div class="actions">
    <button type="button" class="btn" onclick={() => storage.load()}><Icon name="refresh" /> Aktualisieren</button>
    <button type="button" class="btn btn-primary" onclick={gc} disabled={running}>
      {#if running}<span class="spinner"></span>{:else}<Icon name="trash" />{/if}
      Speicher bereinigen
    </button>
  </div>
</div>

{#if storage.loading && !storage.data}
  <Loading />
{:else if storage.error && !storage.data}
  <ErrorBox error={storage.error} onretry={() => storage.load()} />
{:else if storage.data}
  {@const s = storage.data}
  <div class="stack-lg">
    {#if result}
      <div class="alert alert-success">
        <Icon name="check-circle" />
        <span>
          Bereinigung abgeschlossen: {formatNumber(result.deletedBlobs)} Dateien und {formatNumber(result.deletedMedia)} Medien
          gelöscht, <strong>{formatBytes(result.freedBytes)}</strong> freigegeben.
        </span>
      </div>
    {/if}

    <div class="grid-4">
      <div class="card stat">
        <span class="stat-label">Blobs gesamt</span>
        <span class="stat-value">{formatBytes(s.blobBytes)}</span>
        <span class="stat-sub">{formatNumber(s.blobCount)} Dateien · {s.backend === "s3" ? "S3" : "lokal"}</span>
      </div>
      <div class="card stat">
        <span class="stat-label">Referenziert</span>
        <span class="stat-value">{formatBytes(s.referencedBytes)}</span>
        <span class="stat-sub">{formatNumber(s.referencedCount)} Dateien in Builds</span>
      </div>
      <div class="card stat">
        <span class="stat-label">Unreferenziert</span>
        <span class="stat-value" class:muted={s.unreferencedBytes === 0}>{formatBytes(s.unreferencedBytes)}</span>
        <span class="stat-sub">{formatNumber(s.unreferencedCount)} Dateien – entfernt die Bereinigung</span>
      </div>
      <div class="card stat">
        <span class="stat-label">Medien &amp; Uploads</span>
        <span class="stat-value">{formatBytes(s.mediaBytes + s.uploads.bytes)}</span>
        <span class="stat-sub">
          {formatNumber(s.mediaCount)} Bilder ({formatBytes(s.mediaBytes)}) · {formatNumber(s.uploads.count)} offene Uploads ({formatBytes(
            s.uploads.bytes,
          )})
        </span>
      </div>
    </div>

    <div class="grid-main-side">
      <section class="card-flush">
        <div class="card-header">
          <div>
            <h3 class="section-title">Je Spiel</h3>
            <p>Gemeinsam genutzte Dateien zählen bei jedem Spiel mit.</p>
          </div>
        </div>
        {#if games.length === 0}
          <p class="muted" style:padding="20px">Noch keine Spiele mit Builds.</p>
        {:else}
          <ul class="list">
            {#each games as g (g.gameId)}
              <li class="stack-sm">
                <div class="row-between">
                  <a href={href(`/games/${g.gameId}/files`)}>{g.title}</a>
                  <span class="small muted num">{formatBytes(g.bytes)} · {formatNumber(g.fileCount)} Dateien</span>
                </div>
                <div class="progress"><div class="progress-bar" style:width="{(g.bytes / maxGame) * 100}%"></div></div>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <section class="card stack">
        <h3 class="section-title">Bereinigung</h3>
        <dl class="kv">
          <dt>Schonfrist</dt>
          <dd>{s.gcGraceHours} Stunden</dd>
          <dt>Zuletzt</dt>
          <dd><DateTime value={s.lastGc?.at} empty="noch nie" /></dd>
          {#if s.lastGc}
            <dt>Ergebnis</dt>
            <dd>
              {formatNumber(s.lastGc.deletedBlobs)} Dateien, {formatNumber(s.lastGc.deletedMedia)} Medien,
              {formatBytes(s.lastGc.freedBytes)}
            </dd>
          {/if}
        </dl>
        <p class="small muted">
          Gelöschte Spiele, Versionen und Builds geben ihren Speicher erst bei der Bereinigung frei.
        </p>
      </section>
    </div>
  </div>
{/if}
