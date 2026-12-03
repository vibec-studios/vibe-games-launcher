<script lang="ts" module>
  export interface Pair {
    key: string;
    value: string;
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";

  let {
    pairs = $bindable([]),
    keyPlaceholder = "Name",
    valuePlaceholder = "Wert",
    addLabel = "Hinzufügen",
    mono = false,
  }: {
    pairs?: Pair[];
    keyPlaceholder?: string;
    valuePlaceholder?: string;
    addLabel?: string;
    mono?: boolean;
  } = $props();
</script>

<div class="stack-sm">
  {#each pairs as pair, i (i)}
    <div class="input-group">
      <input
        class="input"
        class:code={mono}
        style:flex="0 1 38%"
        bind:value={pair.key}
        placeholder={keyPlaceholder}
        aria-label="{keyPlaceholder} {i + 1}"
      />
      <input
        class="input"
        class:code={mono}
        bind:value={pair.value}
        placeholder={valuePlaceholder}
        aria-label="{valuePlaceholder} {i + 1}"
      />
      <button
        type="button"
        class="btn btn-danger-ghost btn-icon"
        onclick={() => (pairs = pairs.filter((_, j) => j !== i))}
        aria-label="Entfernen"
      >
        <Icon name="trash" />
      </button>
    </div>
  {/each}
  <div>
    <button type="button" class="btn btn-sm" onclick={() => (pairs = [...pairs, { key: "", value: "" }])}>
      <Icon name="plus" size={14} />
      {addLabel}
    </button>
  </div>
</div>
