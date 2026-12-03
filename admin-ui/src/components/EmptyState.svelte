<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    icon = "package",
    title,
    text,
    actions,
  }: { icon?: string; title: string; text?: string; actions?: Snippet } = $props();
</script>

<div class="empty">
  <div class="empty-icon"><Icon name={icon} size={20} /></div>
  <h3>{title}</h3>
  {#if text}<p>{text}</p>{/if}
  {#if actions}
    <div class="actions row">{@render actions()}</div>
  {/if}
</div>
