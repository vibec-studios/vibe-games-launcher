<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { shortHash } from "../lib/format";

  let { value, len = 10 }: { value: string | null; len?: number } = $props();
</script>

{#if value}
  <span class="row nowrap" style:gap="2px" style:flex-wrap="nowrap">
    <code class="muted" title={value}>{shortHash(value, len)}</code>
    <CopyButton text={value} label="SHA-256 kopieren" />
  </span>
{:else}
  <span class="faint">–</span>
{/if}
