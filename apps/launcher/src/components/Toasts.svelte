<script lang="ts">
  import { app } from "../lib/state.svelte";
  import Icon from "./Icon.svelte";

  const ICONS = { info: "alert", success: "check", warning: "alert", error: "alert" } as const;
</script>

<div class="toasts" aria-live="polite">
  {#each app.toasts as t (t.id)}
    <div class="toast card level-{t.level}" role="status" data-testid="toast" data-level={t.level}>
      <span class="ic"><Icon name={ICONS[t.level]} size={16} /></span>
      <span class="msg">{t.message}</span>
      <button class="btn quiet icon x" type="button" aria-label="Schließen" onclick={() => app.dismiss(t.id)}>
        <Icon name="x" size={14} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 20px;
    bottom: 20px;
    z-index: 70;
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: min(380px, calc(100vw - 40px));
  }
  .toast {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 8px 10px 14px;
    font-size: 13px;
    animation: rise 160ms var(--ease);
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
  .ic {
    margin-top: 1px;
    color: var(--text-muted);
  }
  .level-success .ic {
    color: var(--success);
  }
  .level-warning .ic {
    color: var(--warning);
  }
  .level-error .ic {
    color: var(--danger);
  }
  .msg {
    flex: 1;
    padding-top: 1px;
  }
  .x {
    width: 24px;
    height: 24px;
  }
</style>
