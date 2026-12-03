<script lang="ts">
  import GameTile from "../components/GameTile.svelte";
  import Icon from "../components/Icon.svelte";
  import { filterGames, sortGames, type LibraryFilter } from "../lib/filter";
  import { app } from "../lib/state.svelte";

  let filter = $state<LibraryFilter>("all");
  let query = $state("");

  const games = $derived(
    sortGames(app.library.map((g) => ({ ...g, job: app.jobFor(g.key) ?? g.job }))),
  );
  const visible = $derived(filterGames(games, filter, query));
  const enabledSources = $derived(app.sources.filter((s) => s.enabled));
  const unreachable = $derived(enabledSources.filter((s) => s.status === "error" || s.status === "offline" || s.status === "incompatible"));
  const allOffline = $derived(enabledSources.length > 0 && unreachable.length === enabledSources.length);
  const loadingSources = $derived(enabledSources.some((s) => s.status === "loading"));
</script>

<section class="page" data-testid="library">
  <header class="head">
    <div class="title-row">
      <h1>Bibliothek</h1>
      <span class="faint tabular count">{games.length}</span>
    </div>
    <div class="controls">
      <div class="segmented" role="radiogroup" aria-label="Filter">
        <button
          type="button"
          role="radio"
          aria-checked={filter === "all"}
          class:active={filter === "all"}
          onclick={() => (filter = "all")}
          data-testid="library-filter-all">Alle</button
        >
        <button
          type="button"
          role="radio"
          aria-checked={filter === "installed"}
          class:active={filter === "installed"}
          onclick={() => (filter = "installed")}
          data-testid="library-filter-installed">Installiert</button
        >
      </div>
      <label class="search">
        <Icon name="search" size={16} />
        <span class="sr-only">Suchen</span>
        <input
          type="search"
          placeholder="Suchen"
          bind:value={query}
          spellcheck="false"
          autocomplete="off"
          data-testid="library-search"
        />
      </label>
      <button
        class="btn quiet icon"
        type="button"
        title="Aktualisieren"
        aria-label="Bibliothek aktualisieren"
        disabled={app.refreshing}
        onclick={() => app.refresh()}
        data-testid="library-refresh"
      >
        <span class:spin={app.refreshing}><Icon name="refresh" size={17} /></span>
      </button>
    </div>
  </header>

  {#if unreachable.length > 0 && games.length > 0}
    <div class="notice" data-testid="library-offline-banner">
      <Icon name="wifiOff" size={16} />
      <span>
        {#if allOffline}
          Keine Verbindung zu deinen Sources – du siehst den zuletzt geladenen Stand.
        {:else}
          {unreachable.map((s) => s.name).join(", ")} {unreachable.length === 1 ? "ist" : "sind"} gerade nicht erreichbar.
        {/if}
      </span>
    </div>
  {/if}

  {#if app.loading}
    <div class="grid" aria-busy="true">
      {#each Array(6) as _, i (i)}
        <div class="skeleton"><div class="sk-art"></div><div class="sk-line"></div><div class="sk-line short"></div></div>
      {/each}
    </div>
  {:else if app.loadError}
    <div class="empty" data-testid="library-error">
      <Icon name="alert" size={26} />
      <h2>Die Bibliothek konnte nicht geladen werden</h2>
      <p class="muted">{app.loadError}</p>
      <button class="btn" type="button" onclick={() => app.refresh()}>Erneut versuchen</button>
    </div>
  {:else if games.length === 0}
    {#if enabledSources.length === 0}
      <div class="empty" data-testid="library-empty">
        <Icon name="grid" size={26} />
        <h2>Noch keine Source eingerichtet</h2>
        <p class="muted">Füge in den Einstellungen eine Source hinzu, um Spiele zu sehen.</p>
        <button class="btn primary" type="button" onclick={() => app.navigate({ name: "settings", section: "sources" })}>
          Source hinzufügen
        </button>
      </div>
    {:else if loadingSources}
      <div class="grid" aria-busy="true">
        {#each Array(3) as _, i (i)}
          <div class="skeleton"><div class="sk-art"></div><div class="sk-line"></div></div>
        {/each}
      </div>
    {:else if allOffline}
      <div class="empty" data-testid="library-offline">
        <Icon name="wifiOff" size={26} />
        <h2>Keine Verbindung</h2>
        <p class="muted">
          {unreachable[0]?.error ?? "Deine Sources sind gerade nicht erreichbar."} Prüfe deine Internetverbindung.
        </p>
        <button class="btn" type="button" disabled={app.refreshing} onclick={() => app.refresh()} data-testid="library-retry">
          Erneut versuchen
        </button>
      </div>
    {:else}
      <div class="empty" data-testid="library-empty">
        <Icon name="grid" size={26} />
        <h2>Hier gibt es noch keine Spiele</h2>
        <p class="muted">Deine Sources bieten im Moment keine Spiele an.</p>
      </div>
    {/if}
  {:else if visible.length === 0}
    <div class="empty small" data-testid="library-no-results">
      {#if query}
        <p class="muted">Keine Treffer für „{query}“.</p>
      {:else}
        <p class="muted">Du hast noch keine Spiele installiert.</p>
        <button class="btn" type="button" onclick={() => (filter = "all")}>Alle Spiele anzeigen</button>
      {/if}
    </div>
  {:else}
    <div class="grid" data-testid="library-grid">
      {#each visible as game (game.key)}
        <GameTile {game} />
      {/each}
    </div>
  {/if}
</section>

<style>
  .page {
    max-width: 1320px;
    margin: 0 auto;
    padding: 32px 40px 64px;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    margin-bottom: 28px;
    flex-wrap: wrap;
  }
  .title-row {
    display: flex;
    align-items: baseline;
    gap: 10px;
  }
  h1 {
    font-size: 24px;
  }
  .count {
    font-size: 14px;
  }
  .controls {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .segmented {
    display: inline-flex;
    padding: 3px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
  }
  .segmented button {
    border: 0;
    background: none;
    height: 28px;
    padding: 0 12px;
    border-radius: 5px;
    color: var(--text-muted);
    font-weight: 500;
    cursor: pointer;
  }
  .segmented button.active {
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 0 0 1px var(--border);
  }
  .search {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 12px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--text-faint);
    width: 240px;
  }
  .search:focus-within {
    border-color: var(--accent);
  }
  .search input {
    border: 0;
    outline: none;
    background: none;
    flex: 1;
    min-width: 0;
    color: var(--text);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(232px, 1fr));
    gap: 28px 22px;
  }
  .notice {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    margin-bottom: 24px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    color: var(--text-muted);
    font-size: 13px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: 10px;
    padding: 96px 24px;
    color: var(--text-faint);
  }
  .empty.small {
    padding: 64px 24px;
  }
  .empty h2 {
    font-size: 17px;
    color: var(--text);
    margin-top: 6px;
  }
  .empty p {
    max-width: 46ch;
  }
  .empty .btn {
    margin-top: 10px;
  }
  .skeleton {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .sk-art {
    aspect-ratio: 16 / 9;
    border-radius: var(--radius);
    background: var(--bg-subtle);
    border: 1px solid var(--border);
  }
  .sk-line {
    height: 12px;
    width: 70%;
    border-radius: 6px;
    background: var(--bg-subtle);
  }
  .sk-line.short {
    width: 40%;
  }
  .spin {
    display: inline-flex;
    animation: spin 900ms linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
