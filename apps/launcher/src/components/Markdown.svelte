<script lang="ts">
  // Sicheres Markdown; Links öffnen im System-Browser.
  import { api } from "../lib/api";
  import { isSafeLink, renderMarkdown } from "../lib/markdown";

  let { source, testid }: { source: string | null | undefined; testid?: string } = $props();
  const html = $derived(renderMarkdown(source));

  function onclick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest("a");
    if (!a) return;
    e.preventDefault();
    const href = a.getAttribute("href");
    if (isSafeLink(href)) api.openExternal(href!).catch(() => {});
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="prose" data-testid={testid} {onclick}>
  <!-- Mit DOMPurify bereinigt, ohne Roh-HTML -->
  {@html html}
</div>
