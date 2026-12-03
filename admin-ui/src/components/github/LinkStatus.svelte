<script lang="ts">
  import DateTime from "../DateTime.svelte";
  import type { GithubLink } from "../../lib/api";

  let { link }: { link: GithubLink } = $props();

  const STATUS = {
    ok: { label: "OK", cls: "badge-success" },
    not_modified: { label: "Unverändert", cls: "badge-success" },
    error: { label: "Fehler", cls: "badge-danger" },
  } as const;
</script>

<div class="stack-sm" style:gap="2px">
  <div class="row">
    {#if link.lastPollStatus}
      <span class="badge {STATUS[link.lastPollStatus].cls}"><span class="dot"></span>{STATUS[link.lastPollStatus].label}</span>
    {:else}
      <span class="badge"><span class="dot"></span>Noch nicht geprüft</span>
    {/if}
    {#if link.lastPollAt}<span class="xsmall muted"><DateTime value={link.lastPollAt} relative /></span>{/if}
  </div>
  {#if link.lastImportedTag}
    <span class="xsmall muted">Zuletzt importiert: <code>{link.lastImportedTag}</code></span>
  {/if}
  {#if link.lastError}
    <span class="xsmall danger-text">{link.lastError}</span>
  {/if}
</div>
