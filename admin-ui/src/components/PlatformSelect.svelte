<script lang="ts">
  import { PLATFORMS } from "../lib/platforms";

  let {
    value = $bindable(""),
    id,
    disabled = false,
    placeholder,
  }: { value?: string; id?: string; disabled?: boolean; placeholder?: string } = $props();

  const known = $derived(PLATFORMS.some((p) => p.id === value));
</script>

<select {id} class="select" bind:value {disabled}>
  {#if placeholder}
    <option value="" disabled>{placeholder}</option>
  {/if}
  {#each PLATFORMS as p (p.id)}
    <option value={p.id}>{p.label} · {p.id}</option>
  {/each}
  {#if value && !known}
    <option value={value}>{value}</option>
  {/if}
</select>
