<script lang="ts">
  import Icon from "./Icon.svelte";
  import { toasts, dismissToast } from "../lib/toast.svelte";

  const ICON = { success: "check-circle", error: "x-circle", info: "info" } as const;
</script>

<div class="toasts" role="status" aria-live="polite">
  {#each toasts.items as t (t.id)}
    <div class="toast toast-{t.kind}">
      <Icon name={ICON[t.kind]} />
      <span>{t.message}</span>
      <button type="button" onclick={() => dismissToast(t.id)} aria-label="Hinweis schließen">
        <Icon name="x" size={14} />
      </button>
    </div>
  {/each}
</div>
