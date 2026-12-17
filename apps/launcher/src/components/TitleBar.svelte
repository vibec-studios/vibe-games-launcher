<script lang="ts">
  // Eigene Titelleiste (Fenster ohne Systemrahmen): Ziehfläche, Downloads, Launcher-Update, Fensterknöpfe.
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { isTauri } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { updater } from "../lib/updater.svelte";
  import DownloadsMenu from "./DownloadsMenu.svelte";
  import Icon from "./Icon.svelte";

  const win = isTauri ? getCurrentWindow() : null;
  let maximized = $state(false);
  // Sobald der Inhalt gescrollt ist, bekommt die Leiste einen festen Hintergrund (Knöpfe bleiben lesbar).
  let solid = $state(false);
  $effect(() => {
    const el = document.getElementById("main-scroll");
    if (!el) return;
    const onScroll = () => (solid = el.scrollTop > el.clientHeight * 0.55);
    onScroll();
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  });

  $effect(() => {
    if (!win) return;
    const sync = () => win.isMaximized().then((m) => (maximized = m)).catch(() => {});
    sync();
    let unlisten: (() => void) | undefined;
    win.onResized(sync).then((u) => (unlisten = u)).catch(() => {});
    return () => unlisten?.();
  });
</script>

<div class="titlebar" class:solid data-tauri-drag-region>
  <div class="drag" data-tauri-drag-region></div>
  <div class="tools">
    {#if updater.status === "available"}
      <button class="update" type="button" onclick={() => app.openSettings("about")} data-testid="launcher-update-badge">
        <Icon name="download" size={14} /> Launcher-Update {updater.version}
      </button>
    {/if}
    <DownloadsMenu />
  </div>
  {#if win}
    <div class="window" role="group" aria-label="Fenster">
      <button type="button" aria-label="Minimieren" onclick={() => win.minimize()}><Icon name="minimize" size={15} /></button>
      <button type="button" aria-label={maximized ? "Wiederherstellen" : "Maximieren"} onclick={() => win.toggleMaximize()}>
        <Icon name={maximized ? "restore" : "maximize"} size={13} />
      </button>
      <button type="button" class="close" aria-label="Schließen" onclick={() => win.close()}><Icon name="x" size={15} /></button>
    </div>
  {/if}
</div>

<style>
  .titlebar {
    position: absolute;
    inset: 0 0 auto 0;
    height: var(--titlebar);
    z-index: 30;
    display: flex;
    align-items: stretch;
    transition:
      background-color 300ms var(--ease),
      box-shadow 300ms var(--ease);
  }
  .titlebar.solid {
    background: color-mix(in srgb, var(--bg) 88%, transparent);
    backdrop-filter: blur(12px);
    box-shadow: 0 1px 0 var(--border);
  }
  .solid .window button {
    color: var(--text-muted);
  }
  .solid .window button:hover {
    color: var(--text);
  }
  .drag {
    flex: 1;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-right: 8px;
  }
  .tools :global(.trigger) {
    height: 30px;
    color: #f4f6f8;
    background: rgba(14, 16, 20, 0.45);
    backdrop-filter: blur(10px);
  }
  .update {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--accent-border);
    background: color-mix(in srgb, var(--accent) 22%, rgba(14, 16, 20, 0.6));
    color: #f4f6f8;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .window {
    display: flex;
  }
  .window button {
    width: 46px;
    border: 0;
    background: transparent;
    color: rgba(244, 246, 248, 0.82);
    display: grid;
    place-items: center;
    cursor: pointer;
    transition:
      background-color 100ms var(--ease),
      color 100ms var(--ease);
  }
  .window button:hover {
    background: rgba(128, 128, 128, 0.2);
  }
  .window button.close:hover {
    background: #c42b1c;
    color: #fff;
  }
</style>
