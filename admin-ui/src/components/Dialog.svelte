<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    open = $bindable(false),
    title,
    wide = false,
    dismissable = true,
    onclose,
    children,
    footer,
  }: {
    open?: boolean;
    title: string;
    wide?: boolean;
    /** false: Escape/Schließen gesperrt (z. B. während eines Uploads) */
    dismissable?: boolean;
    onclose?: () => void;
    children: Snippet;
    footer?: Snippet;
  } = $props();

  let el: HTMLDialogElement | undefined = $state();

  $effect(() => {
    if (!el) return;
    if (open && !el.open) el.showModal();
    else if (!open && el.open) el.close();
  });

  // Einziger Schließ-Pfad: das native `close`-Ereignis (Escape, Knopf oder `open = false`).
  function handleClose() {
    if (open) open = false;
    onclose?.();
  }

  function requestClose() {
    el?.close();
  }

  function handleCancel(e: Event) {
    if (!dismissable) e.preventDefault();
  }
</script>

<dialog bind:this={el} class="dialog" class:wide onclose={handleClose} oncancel={handleCancel} aria-label={title}>
  {#if open}
    <div class="dialog-inner">
      <div class="dialog-header">
        <h3>{title}</h3>
        <button
          type="button"
          class="btn btn-ghost btn-icon btn-sm"
          onclick={requestClose}
          disabled={!dismissable}
          aria-label="Schließen"
        >
          <Icon name="x" />
        </button>
      </div>
      <div class="dialog-body">
        {@render children()}
      </div>
      {#if footer}
        <div class="dialog-footer">
          {@render footer()}
        </div>
      {/if}
    </div>
  {/if}
</dialog>
