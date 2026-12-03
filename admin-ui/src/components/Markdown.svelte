<script lang="ts">
  import { renderMarkdown } from "../lib/markdown";

  let { source, empty = "Nichts zum Anzeigen." }: { source: string | null | undefined; empty?: string } = $props();

  const html = $derived(renderMarkdown(source));
</script>

{#if html}
  <div class="prose">{@html html}</div>
{:else}
  <p class="faint">{empty}</p>
{/if}
