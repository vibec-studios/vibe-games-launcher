<script lang="ts">
  // Bild mit ruhigem Platzhalter, falls es fehlt oder nicht lädt.
  import Icon from "./Icon.svelte";

  let {
    src,
    alt = "",
    fit = "cover",
    placeholder = "",
  }: { src: string | null | undefined; alt?: string; fit?: "cover" | "contain"; placeholder?: string } = $props();
  let failed = $state(false);
  let loaded = $state(false);
  let img = $state<HTMLImageElement | null>(null);
  // Nur bei echter URL-Änderung zurücksetzen (nicht-reaktiv gemerkt) – sonst bliebe ein
  // bereits geladenes Bild nach einem Neuladen der Daten unsichtbar, weil `load` nicht erneut feuert.
  let last: string | null | undefined = undefined;
  $effect.pre(() => {
    if (src !== last) {
      // (erster Lauf setzt nur die Ausgangswerte)
      last = src;
      failed = false;
      loaded = false;
    }
  });
  $effect(() => {
    // Aus dem Cache sofort fertige Bilder feuern `load` ggf. vor dem Listener.
    if (img?.complete && img.naturalWidth > 0) loaded = true;
  });
</script>

{#if src && !failed}
  <img
    {src}
    {alt}
    class:loaded
    style:object-fit={fit}
    loading="lazy"
    decoding="async"
    draggable="false"
    bind:this={img}
    onload={() => (loaded = true)}
    onerror={() => (failed = true)}
  />
{:else}
  <div class="ph" aria-hidden="true">
    {#if placeholder}
      <span>{placeholder.slice(0, 1).toUpperCase()}</span>
    {:else}
      <Icon name="image" size={22} />
    {/if}
  </div>
{/if}

<style>
  img {
    display: block;
    width: 100%;
    height: 100%;
    opacity: 0;
    transition: opacity 180ms var(--ease);
  }
  img.loaded {
    opacity: 1;
  }
  .ph {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    background: var(--bg-subtle);
    color: var(--text-faint);
  }
  .ph span {
    font-size: 28px;
    font-weight: 600;
    color: var(--text-faint);
  }
</style>
