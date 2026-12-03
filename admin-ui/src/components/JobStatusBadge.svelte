<script lang="ts">
  import type { JobStatus } from "../lib/api";
  import { JOB_STATUS_LABELS } from "../lib/jobs";

  let { status }: { status: JobStatus } = $props();

  const cls = $derived(
    {
      queued: "",
      running: "badge-info",
      succeeded: "badge-success",
      failed: "badge-danger",
    }[status] ?? "",
  );
</script>

<span class="badge {cls}"><span class="dot"></span>{JOB_STATUS_LABELS[status] ?? status}</span>
