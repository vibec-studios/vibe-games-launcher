<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    label,
    id,
    hint,
    error,
    optional = false,
    class: className = "",
    children,
  }: {
    label: string;
    id?: string;
    hint?: string;
    error?: string | null;
    optional?: boolean;
    class?: string;
    children: Snippet;
  } = $props();
</script>

<div class="field {className}">
  {#if id}
    <label class="field-label" for={id}>
      {label}
      {#if optional}<span class="optional">(optional)</span>{/if}
    </label>
  {:else}
    <span class="field-label">
      {label}
      {#if optional}<span class="optional">(optional)</span>{/if}
    </span>
  {/if}
  {@render children()}
  {#if error}
    <span class="field-error">{error}</span>
  {:else if hint}
    <span class="hint">{hint}</span>
  {/if}
</div>
