<script lang="ts">
  let {
    value = null,
    status,
    label,
  }: { value?: number | null; status?: "succeeded" | "failed" | null; label?: string } = $props();

  const pct = $derived(value === null ? 0 : Math.round(Math.max(0, Math.min(1, value)) * 1000) / 10);
</script>

<div
  class="progress {status ?? ''}"
  class:indeterminate={value === null && !status}
  role="progressbar"
  aria-label={label ?? "Fortschritt"}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={value === null ? undefined : pct}
>
  <div class="progress-bar" style:width={status ? "100%" : `${pct}%`}></div>
</div>
