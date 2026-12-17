<script lang="ts">
  // Fensterfüllendes Spielbild hinter Seitenleiste und Inhalt. Neue Bilder werden erst vorgeladen und dann
  // weich überblendet; das neue Bild „setzt sich“ dabei mit einem leichten Zoom.
  import { cubicOut } from "svelte/easing";
  import { fade } from "svelte/transition";
  import { app } from "../lib/state.svelte";

  const key = $derived(app.route.name === "game" ? app.route.key : app.spotlightKey);
  const game = $derived(key ? (app.library.find((g) => g.key === key) ?? null) : null);
  const src = $derived(game ? (game.banner ?? game.cover) : null);

  let layers = $state<{ id: number; src: string }[]>([]);
  let nextId = 0;
  let wanted: string | null = null;

  $effect(() => {
    const target = src;
    wanted = target;
    if (!target) {
      layers = [];
      return;
    }
    if (layers.at(-1)?.src === target) return;
    const img = new Image();
    img.decoding = "async";
    img.src = target;
    const show = () => {
      if (wanted === target) layers = [{ id: ++nextId, src: target }];
    };
    img.decode().then(show, show);
  });
</script>

<div class="backdrop" aria-hidden="true">
  {#each layers as layer (layer.id)}
    <div class="layer" in:fade={{ duration: 900, easing: cubicOut }} out:fade={{ duration: 900, easing: cubicOut }}>
      <img src={layer.src} alt="" draggable="false" />
    </div>
  {/each}
  <div class="shade"></div>
</div>

<style>
  .backdrop {
    position: absolute;
    inset: 0;
    z-index: 0;
    overflow: hidden;
    background: #08090b;
    pointer-events: none;
  }
  .layer {
    position: absolute;
    inset: 0;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    animation: settle 2.6s var(--ease-out) both;
  }
  @keyframes settle {
    from {
      transform: scale(1.07);
      filter: saturate(0.8) brightness(0.85);
    }
    to {
      transform: scale(1);
      filter: none;
    }
  }
  /* Abdunkelung: links für Text, unten für die Leiste, oben für die Fensterknöpfe. */
  .shade {
    position: absolute;
    inset: 0;
    background:
      linear-gradient(90deg, rgba(6, 7, 9, 0.94) 0%, rgba(6, 7, 9, 0.78) 28%, rgba(6, 7, 9, 0.32) 56%, rgba(6, 7, 9, 0) 82%),
      linear-gradient(0deg, rgba(6, 7, 9, 0.96) 0%, rgba(6, 7, 9, 0.7) 28%, rgba(6, 7, 9, 0) 60%),
      linear-gradient(180deg, rgba(6, 7, 9, 0.45) 0%, rgba(6, 7, 9, 0) 14%);
  }
</style>
