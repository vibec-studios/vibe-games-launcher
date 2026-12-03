<script lang="ts">
  let {
    value,
    label = "Fortschritt",
    paused = false,
    testid = "progress",
    thin = false,
  }: { value: number; label?: string; paused?: boolean; testid?: string; thin?: boolean } = $props();
  const v = $derived(Math.max(0, Math.min(100, value || 0)));
</script>

<div
  class="bar"
  class:paused
  class:thin
  role="progressbar"
  aria-label={label}
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={Math.round(v)}
  data-testid={testid}
>
  <div class="fill" style:width="{v}%"></div>
</div>

<style>
  .bar {
    height: 6px;
    border-radius: 999px;
    background: var(--border);
    overflow: hidden;
  }
  .bar.thin {
    height: 4px;
  }
  .fill {
    height: 100%;
    background: var(--accent);
    border-radius: inherit;
    transition: width 200ms linear;
  }
  .paused .fill {
    background: var(--text-faint);
  }
</style>
