<script lang="ts">
  import Icon from "./Icon.svelte";

  let {
    items = $bindable([]),
    placeholder = "",
    addLabel = "Hinzufügen",
    mono = false,
  }: { items?: string[]; placeholder?: string; addLabel?: string; mono?: boolean } = $props();

  function move(i: number, d: number) {
    const j = i + d;
    if (j < 0 || j >= items.length) return;
    const next = [...items];
    [next[i], next[j]] = [next[j], next[i]];
    items = next;
  }
</script>

<div class="stack-sm">
  {#each items as _, i (i)}
    <div class="input-group">
      <input class="input" class:code={mono} bind:value={items[i]} {placeholder} aria-label="Eintrag {i + 1}" />
      <button type="button" class="btn btn-ghost btn-icon" onclick={() => move(i, -1)} disabled={i === 0} aria-label="Nach oben">
        <Icon name="chevron-up" />
      </button>
      <button
        type="button"
        class="btn btn-ghost btn-icon"
        onclick={() => move(i, 1)}
        disabled={i === items.length - 1}
        aria-label="Nach unten"
      >
        <Icon name="chevron-down" />
      </button>
      <button
        type="button"
        class="btn btn-danger-ghost btn-icon"
        onclick={() => (items = items.filter((__, j) => j !== i))}
        aria-label="Entfernen"
      >
        <Icon name="trash" />
      </button>
    </div>
  {/each}
  <div>
    <button type="button" class="btn btn-sm" onclick={() => (items = [...items, ""])}>
      <Icon name="plus" size={14} />
      {addLabel}
    </button>
  </div>
</div>
