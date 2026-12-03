<script lang="ts">
  import { untrack } from "svelte";
  import DownloadsMenu from "./components/DownloadsMenu.svelte";
  import Icon from "./components/Icon.svelte";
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

  const NEXT: Record<Theme, Theme> = { system: "light", light: "dark", dark: "system" };
  const THEME_LABEL: Record<Theme, string> = { system: "System", light: "Hell", dark: "Dunkel" };
  const THEME_ICON: Record<Theme, string> = { system: "monitor", light: "sun", dark: "moon" };
</script>

<header class="topbar">
  <button class="brand" type="button" onclick={() => app.navigate({ name: "library" })} aria-label="Vibe Games – Bibliothek">
    <svg width="22" height="22" viewBox="0 0 24 24" aria-hidden="true">
      <rect x="1.5" y="1.5" width="21" height="21" rx="5" fill="var(--accent)" />
      <path d="M7.8 8.4 12 15.9 16.2 8.4" fill="none" stroke="var(--accent-contrast)" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
    <span>Vibe Games</span>
  </button>
  <nav class="nav" aria-label="Hauptnavigation">
    <button type="button" class:active={app.route.name !== "settings"} onclick={() => app.navigate({ name: "library" })} data-testid="nav-library">
      Bibliothek
    </button>
    <button type="button" class:active={app.route.name === "settings"} onclick={() => app.navigate({ name: "settings" })} data-testid="nav-settings">
      Einstellungen
    </button>
  </nav>
  <div class="right">
    {#if updater.status === "available"}
      <button class="chip accent update" type="button" onclick={() => app.navigate({ name: "settings", section: "about" })} data-testid="launcher-update-badge">
        Launcher-Update {updater.version}
      </button>
    {/if}
    <DownloadsMenu />
    <button
      class="btn quiet icon"
      type="button"
      title="Farbschema: {THEME_LABEL[theme]}"
      aria-label="Farbschema wechseln (aktuell {THEME_LABEL[theme]})"
      onclick={() => app.setTheme(NEXT[theme])}
      data-testid="theme-toggle"
      data-theme-setting={theme}
    >
      <Icon name={THEME_ICON[theme]} size={17} />
    </button>
  </div>
</header>

<main>
  {#if app.route.name === "library"}
    <Library />
  {:else if app.route.name === "game"}
    <GameDetail gameKey={app.route.key} />
  {:else}
    <Settings section={app.route.section} />
  {/if}
</main>

<Toasts />

<style>
  .topbar {
    position: sticky;
    top: 0;
    z-index: 30;
    height: var(--topbar);
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    padding: 0 20px;
    background: color-mix(in srgb, var(--bg) 92%, transparent);
    backdrop-filter: saturate(1.2) blur(10px);
    border-bottom: 1px solid var(--border);
  }
  .brand {
    justify-self: start;
    display: inline-flex;
    align-items: center;
    gap: 10px;
    border: 0;
    background: none;
    padding: 4px 6px;
    font-weight: 600;
    font-size: 15px;
    letter-spacing: -0.01em;
    cursor: pointer;
    border-radius: var(--radius-sm);
  }
  .nav {
    display: flex;
    gap: 4px;
  }
  .nav button {
    border: 0;
    background: none;
    height: 34px;
    padding: 0 14px;
    border-radius: var(--radius-sm);
    color: var(--text-muted);
    font-weight: 500;
    cursor: pointer;
    transition: color 120ms var(--ease), background-color 120ms var(--ease);
  }
  .nav button:hover {
    color: var(--text);
  }
  .nav button.active {
    color: var(--text);
    background: var(--bg-subtle);
  }
  .right {
    justify-self: end;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .update {
    cursor: pointer;
    height: 26px;
  }
  main {
    min-height: calc(100vh - var(--topbar));
  }
</style>
