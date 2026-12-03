<script lang="ts">
  import Icon from "./Icon.svelte";

  let {
    tags = $bindable([]),
    id,
    placeholder = "Tag eingeben und Enter drücken",
  }: { tags?: string[]; id?: string; placeholder?: string } = $props();

  let draft = $state("");

  function add() {
    const parts = draft
      .split(",")
      .map((t) => t.trim())
      .filter(Boolean);
    const next = [...tags];
    for (const p of parts) {
      if (!next.some((t) => t.toLowerCase() === p.toLowerCase())) next.push(p);
    }
    tags = next;
    draft = "";
  }

  function remove(i: number) {
    tags = tags.filter((_, j) => j !== i);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Enter" || e.key === ",") {
      e.preventDefault();
      add();
    } else if (e.key === "Backspace" && draft === "" && tags.length) {
      remove(tags.length - 1);
    }
  }
</script>

<div class="stack-sm">
  {#if tags.length}
    <div class="chips">
      {#each tags as tag, i (tag)}
        <span class="chip">
          {tag}
          <button type="button" onclick={() => remove(i)} aria-label="Tag {tag} entfernen">
            <Icon name="x" size={12} />
          </button>
        </span>
      {/each}
    </div>
  {/if}
  <input {id} class="input" bind:value={draft} {placeholder} {onkeydown} onblur={() => draft.trim() && add()} />
</div>
