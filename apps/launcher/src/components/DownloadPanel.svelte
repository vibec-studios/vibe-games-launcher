<script lang="ts">
  import { api, type Job } from "../lib/api";
  import { formatBytes, formatEta, formatSpeed, percent } from "../lib/format";
  import { app } from "../lib/state.svelte";
  import { PHASE_LABEL } from "../lib/status";
  import Icon from "./Icon.svelte";
  import ProgressBar from "./ProgressBar.svelte";

  let { job, compact = false }: { job: Job; compact?: boolean } = $props();
  const p = $derived(percent(job.progress.done, job.progress.total));
  const isBytes = $derived(job.phase === "downloading" || job.phase === "verifying");
  const kindLabel = $derived(job.kind === "repair" ? "Reparatur" : job.kind === "update" ? "Update" : "Installation");
  const headline = $derived(
    job.state === "running"
      ? PHASE_LABEL[job.phase]
      : job.state === "paused"
        ? "Pausiert"
        : job.state === "queued"
          ? "In der Warteschlange"
          : "Fehlgeschlagen",
  );
</script>

<div class="panel" class:compact data-testid="download-panel" data-state={job.state} data-phase={job.phase}>
  <div class="head">
    <div class="what">
      <span class="headline" data-testid="download-status">{headline}</span>
      <span class="faint">{kindLabel}{job.version ? ` · ${job.version}` : ""}</span>
    </div>
    <span class="pct tabular" data-testid="download-percent">{Math.floor(p)} %</span>
  </div>
  <ProgressBar value={p} paused={job.state !== "running"} testid="download-progress" label="Download-Fortschritt" />
  <div class="foot">
    <div class="stats tabular muted">
      {#if job.state === "failed"}
        <span class="error-text" data-testid="download-error">{job.error}</span>
      {:else if isBytes && job.progress.total > 0}
        <span>{formatBytes(job.progress.done)} von {formatBytes(job.progress.total)}</span>
        {#if job.state === "running"}
          <span data-testid="download-speed">{formatSpeed(job.progress.speed)}</span>
          <span data-testid="download-eta">noch {formatEta(job.progress.eta)}</span>
        {/if}
      {:else if job.progress.filesTotal > 0}
        <span>{job.progress.filesDone} von {job.progress.filesTotal} Dateien</span>
      {/if}
    </div>
    <div class="actions">
      {#if job.state === "running"}
        <button class="btn" type="button" onclick={() => app.run(() => api.pause(job.key))} data-testid="download-pause">
          <Icon name="pause" size={15} /> Pausieren
        </button>
      {:else}
        <button class="btn" type="button" onclick={() => app.run(() => api.resume(job.key))} data-testid="download-resume">
          <Icon name={job.state === "failed" ? "refresh" : "play"} size={15} />
          {job.state === "failed" ? "Erneut versuchen" : job.state === "queued" ? "Jetzt starten" : "Fortsetzen"}
        </button>
      {/if}
      <button class="btn quiet" type="button" onclick={() => app.run(() => api.cancel(job.key))} data-testid="download-cancel">
        Abbrechen
      </button>
    </div>
  </div>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 16px 18px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .panel.compact {
    padding: 12px 14px;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 12px;
  }
  .what {
    display: flex;
    gap: 10px;
    align-items: baseline;
    min-width: 0;
  }
  .headline {
    font-weight: 600;
  }
  .what .faint {
    font-size: 12.5px;
  }
  .pct {
    font-weight: 600;
    color: var(--text-muted);
  }
  .foot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .stats {
    display: flex;
    gap: 16px;
    font-size: 12.5px;
    min-width: 0;
  }
  .actions {
    display: flex;
    gap: 6px;
  }
  .actions .btn {
    height: 32px;
  }
</style>
