<script lang="ts">
  import Dialog from "./Dialog.svelte";
  import { confirmState, settleConfirm } from "../lib/confirm.svelte";

  let typed = $state("");
  let open = $state(false);

  $effect(() => {
    if (confirmState.current) {
      typed = "";
      open = true;
    } else {
      open = false;
    }
  });

  const current = $derived(confirmState.current);
  const canConfirm = $derived(!current?.requireText || typed.trim() === current.requireText);

  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (canConfirm) settleConfirm(true);
  }
</script>

<Dialog bind:open title={current?.title ?? ""} onclose={() => settleConfirm(false)}>
  {#if current}
    <form id="confirm-form" class="stack" onsubmit={submit}>
      {#if current.message}
        <p class="muted">{current.message}</p>
      {/if}
      {#if current.requireText}
        <div class="field">
          <label class="field-label" for="confirm-text">
            Zur Bestätigung <code>{current.requireText}</code> eingeben
          </label>
          <!-- svelte-ignore a11y_autofocus -->
          <input id="confirm-text" class="input" bind:value={typed} autocomplete="off" autofocus />
        </div>
      {/if}
    </form>
  {/if}
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => settleConfirm(false)}>{current?.cancelLabel ?? "Abbrechen"}</button>
    <button
      type="submit"
      form="confirm-form"
      class="btn {current?.danger ? 'btn-danger' : 'btn-primary'}"
      disabled={!canConfirm}
    >
      {current?.confirmLabel ?? "Bestätigen"}
    </button>
  {/snippet}
</Dialog>
