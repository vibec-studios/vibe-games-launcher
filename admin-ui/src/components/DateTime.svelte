<script lang="ts">
  import { formatDateTime, formatRelative, formatDate } from "../lib/format";

  let {
    value,
    relative = false,
    dateOnly = false,
    empty = "–",
  }: { value: string | null | undefined; relative?: boolean; dateOnly?: boolean; empty?: string } = $props();
</script>

{#if value}
  <time datetime={value} title={formatDateTime(value)} class="nowrap">
    {relative ? formatRelative(value) : dateOnly ? formatDate(value) : formatDateTime(value)}
  </time>
{:else}
  <span class="faint">{empty}</span>
{/if}
