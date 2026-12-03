<script lang="ts">
  import Icon from "./Icon.svelte";

  let { text, label = "Kopieren", showLabel = false }: { text: string; label?: string; showLabel?: boolean } = $props();
  let copied = $state(false);

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // Fallback für ältere Browser / unsichere Kontexte
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      document.execCommand("copy");
      ta.remove();
    }
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }
</script>

<button
  type="button"
  class="btn btn-ghost btn-sm"
  class:btn-icon={!showLabel}
  onclick={copy}
  title={copied ? "Kopiert" : label}
  aria-label={label}
>
  <Icon name={copied ? "check" : "copy"} size={14} />
  {#if showLabel}<span>{copied ? "Kopiert" : label}</span>{/if}
</button>
