<script lang="ts">
  import ProgressBar from "./ProgressBar.svelte";
  import JobStatusBadge from "./JobStatusBadge.svelte";
  import type { Job } from "../lib/api";
  import { JOB_PHASE_LABELS } from "../lib/jobs";
  import { formatBytes } from "../lib/format";

  let { job }: { job: Job } = $props();

  const finished = $derived(job.status === "succeeded" || job.status === "failed");
</script>

<div class="stack-sm">
  <div class="row-between">
    <div class="row">
      <JobStatusBadge status={job.status} />
      {#if job.phase && !finished}
        <span class="small muted">{JOB_PHASE_LABELS[job.phase] ?? job.phase}</span>
      {/if}
    </div>
    <span class="small muted num">
      {#if job.bytesTotal}
        {formatBytes(job.bytesDone)} / {formatBytes(job.bytesTotal)}
      {:else if job.bytesDone}
        {formatBytes(job.bytesDone)}
      {/if}
    </span>
  </div>
  <ProgressBar
    value={job.status === "queued" ? null : job.progress}
    status={job.status === "succeeded" ? "succeeded" : job.status === "failed" ? "failed" : null}
  />
  {#if job.error}
    <p class="small danger-text">{job.error.message}</p>
  {:else if job.message}
    <p class="small muted">{job.message}</p>
  {/if}
</div>
