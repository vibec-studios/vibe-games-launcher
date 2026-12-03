<script lang="ts">
  // Galerie-Lightbox: Esc schließt, ←/→ blättern, Fokus bleibt im Dialog.
  import type { GalleryItem } from "../lib/api";
  import Icon from "./Icon.svelte";

  let { items, index = $bindable(), onclose }: { items: GalleryItem[]; index: number; onclose: () => void } = $props();
  const item = $derived(items[index]);
  let dialog: HTMLDivElement | undefined = $state();
  // Beim Öffnen fokussiertes Element merken (einmalig, nicht reaktiv) und beim Schließen zurückgeben.
  const opener = document.activeElement;

  $effect(() => {
    dialog?.focus();
    return () => {
      if (opener instanceof HTMLElement) opener.focus();
    };
  });

  function step(d: number) {
    index = (index + d + items.length) % items.length;
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      step(1);
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      step(-1);
    } else if (e.key === "Tab") {
      // Fokus im Dialog halten
      const f = dialog?.querySelectorAll<HTMLElement>("button");
      if (!f || f.length === 0) return;
      const first = f[0];
      const last = f[f.length - 1];
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  }
</script>

<div
  class="backdrop"
  role="dialog"
  aria-modal="true"
  aria-label="Galerie"
  tabindex="-1"
  bind:this={dialog}
  {onkeydown}
  data-testid="lightbox"
>
  <button class="close btn quiet icon" type="button" onclick={onclose} aria-label="Schließen" data-testid="lightbox-close">
    <Icon name="x" size={20} />
  </button>
  {#if items.length > 1}
    <button class="nav prev btn quiet icon" type="button" onclick={() => step(-1)} aria-label="Vorheriges Bild" data-testid="lightbox-prev">
      <Icon name="left" size={22} />
    </button>
    <button class="nav next btn quiet icon" type="button" onclick={() => step(1)} aria-label="Nächstes Bild" data-testid="lightbox-next">
      <Icon name="right" size={22} />
    </button>
  {/if}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="stage" onclick={(e) => e.target === e.currentTarget && onclose()}>
    {#if item}
      {#key index}
        {#if item.kind === "video"}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video src={item.url} controls autoplay></video>
        {:else}
          <img src={item.url} alt={item.caption ?? ""} />
        {/if}
      {/key}
    {/if}
  </div>
  <div class="caption">
    {#if item?.caption}<span>{item.caption}</span>{/if}
    <span class="faint tabular" data-testid="lightbox-counter">{index + 1} / {items.length}</span>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    background: rgba(8, 10, 12, 0.92);
    color: #fff;
    display: grid;
    grid-template-rows: 1fr auto;
    outline: none;
    animation: fade 140ms var(--ease);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  .stage {
    display: grid;
    place-items: center;
    padding: 56px 72px 8px;
    min-height: 0;
  }
  img,
  video {
    max-width: 100%;
    max-height: calc(100vh - 120px);
    border-radius: var(--radius);
    object-fit: contain;
  }
  .caption {
    display: flex;
    justify-content: center;
    gap: 16px;
    padding: 12px 24px 20px;
    font-size: 13px;
    color: rgba(255, 255, 255, 0.85);
  }
  .faint {
    color: rgba(255, 255, 255, 0.5);
  }
  .btn.quiet {
    color: rgba(255, 255, 255, 0.8);
  }
  .btn.quiet:hover {
    background: rgba(255, 255, 255, 0.1);
    color: #fff;
  }
  .close {
    position: absolute;
    top: 14px;
    right: 14px;
  }
  .nav {
    position: absolute;
    top: 50%;
    transform: translateY(-50%);
    width: 44px;
    height: 44px;
  }
  .prev {
    left: 14px;
  }
  .next {
    right: 14px;
  }
</style>
