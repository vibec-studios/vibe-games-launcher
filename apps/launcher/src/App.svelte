<script lang="ts">
  import { untrack } from "svelte";
  import { expoOut } from "svelte/easing";
  import { fade } from "svelte/transition";
  import Backdrop from "./components/Backdrop.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import TitleBar from "./components/TitleBar.svelte";
  import Toasts from "./components/Toasts.svelte";
  import type { Theme } from "./lib/api";
  import { app } from "./lib/state.svelte";
  import { applyTheme } from "./lib/theme";
  import { updater } from "./lib/updater.svelte";
  import GameDetail from "./views/GameDetail.svelte";
  import Library from "./views/Library.svelte";
  import Settings from "./views/Settings.svelte";

  const theme = $derived<Theme>(app.settings?.theme ?? "system");
  $effect(() => applyTheme(theme));

  // Einmalig nach dem Laden der App-Infos nach Launcher-Updates suchen. `untrack`, weil `check()` den
  // Updater-Status liest und ändert – sonst würde der Effekt sich selbst endlos neu auslösen.
  let selfUpdateChecked = false;
  $effect(() => {
    if (app.info?.selfUpdateCheck && !selfUpdateChecked) {
      selfUpdateChecked = true;
      untrack(() => updater.check(true));
    }
  });
</script>

<div class="shell">
  <Backdrop />
  <Sidebar />
  <div class="main">
    <TitleBar />
    <main id="main-scroll">
      {#key app.route.name === "game" ? app.route.key : "library"}
        <div class="view" in:fade|global={{ duration: 380, easing: expoOut }}>
          {#if app.route.name === "library"}
            <Library />
          {:else}
            <GameDetail gameKey={app.route.key} />
          {/if}
        </div>
      {/key}
    </main>
  </div>
</div>

{#if app.settingsOpen}
  <Settings />
{/if}

<Toasts />

<style>
  .shell {
    position: relative;
    display: flex;
    height: 100%;
    background: #08090b;
  }
  .main {
    position: relative;
    z-index: 1;
    flex: 1;
    min-width: 0;
    height: 100%;
  }
  main {
    height: 100%;
    overflow-y: auto;
    overflow-x: hidden;
  }
  .view {
    min-height: 100%;
    display: flex;
    flex-direction: column;
  }
</style>
