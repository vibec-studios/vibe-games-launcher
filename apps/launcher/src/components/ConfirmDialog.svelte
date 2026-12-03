<script lang="ts">
  // Einfacher Bestätigungsdialog (Esc = Abbrechen).
  let {
    title,
    message,
    confirmLabel = "Bestätigen",
    danger = false,
    onconfirm,
    oncancel,
  }: {
    title: string;
    message: string;
    confirmLabel?: string;
    danger?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
  } = $props();
  let cancelBtn: HTMLButtonElement | undefined = $state();
  $effect(() => {
    const prev = document.activeElement;
    cancelBtn?.focus();
    return () => {
      if (prev instanceof HTMLElement) prev.focus();
    };
  });
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="backdrop"
  role="alertdialog"
  aria-modal="true"
  aria-labelledby="confirm-title"
  tabindex="-1"
  onkeydown={(e) => e.key === "Escape" && oncancel()}
  data-testid="confirm-dialog"
>
  <div class="box card">
    <h2 id="confirm-title">{title}</h2>
    <p class="muted">{message}</p>
    <div class="actions">
      <button class="btn" type="button" bind:this={cancelBtn} onclick={oncancel} data-testid="confirm-cancel">Abbrechen</button>
      <button class="btn primary" class:danger-fill={danger} type="button" onclick={onconfirm} data-testid="confirm-accept">
        {confirmLabel}
      </button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: grid;
    place-items: center;
    background: rgba(10, 12, 14, 0.4);
    animation: fade 120ms var(--ease);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  .box {
    width: min(440px, calc(100vw - 32px));
    padding: 22px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  h2 {
    font-size: 16px;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 10px;
  }
  .danger-fill {
    background: var(--danger);
    border-color: var(--danger);
    color: #fff;
  }
  .danger-fill:hover:not(:disabled) {
    background: var(--danger);
    border-color: var(--danger);
    filter: brightness(0.94);
  }
</style>
