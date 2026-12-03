<script lang="ts">
  import Markdown from "./Markdown.svelte";

  let {
    value = $bindable(""),
    id,
    rows = 10,
    placeholder = "Markdown wird unterstützt: **fett**, _kursiv_, Listen, Links …",
  }: { value?: string; id?: string; rows?: number; placeholder?: string } = $props();

  type Mode = "edit" | "preview" | "split";
  let mode = $state<Mode>("edit");
</script>

<div class="stack-sm">
  <div class="row-between">
    <div class="segmented" role="group" aria-label="Ansicht">
      <button type="button" aria-pressed={mode === "edit"} onclick={() => (mode = "edit")}>Bearbeiten</button>
      <button type="button" aria-pressed={mode === "preview"} onclick={() => (mode = "preview")}>Vorschau</button>
      <button type="button" aria-pressed={mode === "split"} onclick={() => (mode = "split")}>Nebeneinander</button>
    </div>
    <span class="xsmall faint">Markdown</span>
  </div>
  <div class:grid-2={mode === "split"}>
    {#if mode !== "preview"}
      <textarea {id} class="textarea code" {rows} bind:value {placeholder}></textarea>
    {/if}
    {#if mode !== "edit"}
      <div class="card" style:padding="12px 16px" style:min-height="96px" style:overflow="auto">
        <Markdown source={value} empty="Noch kein Text." />
      </div>
    {/if}
  </div>
</div>
