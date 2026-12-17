<script lang="ts">
  // Startseite: ein Spiel groß im Rampenlicht (wechselt automatisch), darunter alle Spiele als Leiste.
  import { expoOut } from "svelte/easing";
  import { fly } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import Media from "../components/Media.svelte";
  import { api } from "../lib/api";
  import { sortGames } from "../lib/filter";
  import { app } from "../lib/state.svelte";
  import { loginMissing, primaryAction, tileStatus } from "../lib/status";

  const ROTATE_MS = 9000;

  const games = $derived(sortGames(app.library.map((g) => ({ ...g, job: app.jobFor(g.key) ?? g.job }))));
  const enabledSources = $derived(app.sources.filter((s) => s.enabled));
  const unreachable = $derived(enabledSources.filter((s) => s.status === "error" || s.status === "offline" || s.status === "incompatible"));
  const allOffline = $derived(enabledSources.length > 0 && unreachable.length === enabledSources.length);
  const loadingSources = $derived(enabledSources.some((s) => s.status === "loading"));

  // Startauswahl: laufendes Spiel, sonst zuletzt gespieltes, sonst das erste mit Bild.
  $effect(() => {
    if (games.length === 0) return;
    if (app.spotlightKey && games.some((g) => g.key === app.spotlightKey)) return;
    const pick =
      games.find((g) => g.running) ??
      [...games].filter((g) => g.lastPlayed).sort((a, b) => b.lastPlayed!.localeCompare(a.lastPlayed!))[0] ??
      games.find((g) => g.banner || g.cover) ??
      games[0];
    app.spotlightKey = pick.key;
  });

  const spot = $derived(games.find((g) => g.key === app.spotlightKey) ?? null);
  const spotJob = $derived(spot ? (app.jobFor(spot.key) ?? spot.job) : null);
  const spotNeedsLogin = $derived(spot ? loginMissing(app.sources.find((s) => s.key === spot.sourceKey)) : false);
  const action = $derived(spot ? primaryAction(spot, spotJob, spotNeedsLogin) : null);
  const loginSource = $derived(spot && spotNeedsLogin ? app.sources.find((s) => s.key === spot.sourceKey) : null);

  let hovering = $state(false);
  let busy = $state(false);
  const rotating = $derived(games.length > 1);

  function select(key: string) {
    app.spotlightKey = key;
  }
  function next() {
    if (!spot || games.length < 2) return;
    const i = games.findIndex((g) => g.key === spot.key);
    app.spotlightKey = games[(i + 1) % games.length].key;
  }
  async function act(fn: () => Promise<unknown>) {
    busy = true;
    await app.run(fn);
    busy = false;
  }
  const open = (key: string) => app.navigate({ name: "game", key });

  function cardState(g: (typeof games)[number]) {
    const needsLogin = loginMissing(app.sources.find((s) => s.key === g.sourceKey));
    const a = primaryAction(g, g.job, needsLogin);
    if (a === "login" || a === "install") return g.earlyAccess ? "Early Access" : null;
    return tileStatus(g, g.job, needsLogin)?.text ?? null;
  }
</script>

<section class="home" data-testid="library">
  {#if app.loading || (games.length === 0 && loadingSources)}
    <div class="stage">
      <div class="copy skeleton" aria-busy="true">
        <span class="sk sk-title"></span>
        <span class="sk sk-line"></span>
        <span class="sk sk-btn"></span>
      </div>
    </div>
  {:else if app.loadError}
    <div class="center" data-testid="library-error">
      <h2 class="display-title">Bibliothek nicht geladen</h2>
      <p>{app.loadError}</p>
      <button class="btn glass" type="button" onclick={() => app.refresh()}>Erneut versuchen</button>
    </div>
  {:else if games.length === 0}
    <div class="center" data-testid={allOffline ? "library-offline" : "library-empty"}>
      {#if enabledSources.length === 0}
        <h2 class="display-title">Noch keine Source</h2>
        <p>Füge eine Source hinzu, um Spiele zu sehen.</p>
        <button class="btn primary" type="button" onclick={() => app.openSettings("sources")}>Source hinzufügen</button>
      {:else if allOffline}
        <h2 class="display-title">Keine Verbindung</h2>
        <p>{unreachable[0]?.error ?? "Deine Sources sind gerade nicht erreichbar."}</p>
        <button class="btn glass" type="button" disabled={app.refreshing} onclick={() => app.refresh()} data-testid="library-retry">Erneut versuchen</button>
      {:else}
        <h2 class="display-title">Noch keine Spiele</h2>
        <p>Deine Sources bieten im Moment keine Spiele an.</p>
      {/if}
    </div>
  {:else if spot}
    <div class="stage">
      {#key spot.key}
        <div class="copy" data-testid="library-featured" data-game-key={spot.key}>
          <p class="kicker" in:fly|global={{ y: 12, duration: 700, easing: expoOut }}>
            <span>{spot.sourceName}</span>
            {#each spot.tags.slice(0, 3) as t (t)}<span class="sep">/</span><span>{t}</span>{/each}
            {#if spot.earlyAccess}<span class="ea">Early Access</span>{/if}
          </p>
          <h1 class="display-title" in:fly|global={{ y: 26, duration: 900, delay: 50, easing: expoOut }}>{spot.title}</h1>
          {#if spot.summary}
            <p class="summary" in:fly|global={{ y: 18, duration: 900, delay: 120, easing: expoOut }}>{spot.summary}</p>
          {/if}
          <div class="actions" in:fly|global={{ y: 14, duration: 900, delay: 190, easing: expoOut }}>
            {#if action === "play"}
              <button class="btn primary play" type="button" disabled={busy} onclick={() => act(() => api.launch(spot.key))} data-testid="featured-play">
                <Icon name="play" size={17} /> Spielen
              </button>
            {:else if action === "update"}
              <button class="btn primary play" type="button" disabled={busy} onclick={() => act(() => api.update(spot.key))} data-testid="featured-update">
                Aktualisieren
              </button>
            {:else if action === "install"}
              <button class="btn primary play" type="button" disabled={busy} onclick={() => act(() => api.install(spot.key))} data-testid="featured-install">
                Installieren
              </button>
            {:else if action === "login"}
              <button class="btn primary play" type="button" onclick={() => app.openSettings("accounts")} data-testid="featured-login">
                Anmelden
              </button>
            {:else if action === "running"}
              <button class="btn glass play" type="button" disabled><span class="pulse"></span> Läuft</button>
            {/if}
            <button class="btn glass more" type="button" onclick={() => open(spot.key)} data-testid="featured-details">
              Zur Spielseite <Icon name="right" size={16} stroke={2} />
            </button>
          </div>
          {#if loginSource}
            <p class="hint" in:fly|global={{ y: 10, duration: 900, delay: 240, easing: expoOut }} data-testid="library-login-notice">
              Zum Herunterladen brauchst du ein Konto bei {loginSource.name}.
            </p>
          {:else if unreachable.length > 0}
            <p class="hint" data-testid="library-offline-banner">
              <Icon name="wifiOff" size={14} />
              {unreachable.map((s) => s.name).join(", ")} gerade nicht erreichbar – du siehst den letzten Stand.
            </p>
          {/if}
        </div>
      {/key}
    </div>

    <div class="shelf">
      <div class="shelf-head">
        <span class="eyebrow">Bibliothek</span>
        <span class="count tabular">{games.length}</span>
        <button class="refresh" type="button" title="Aktualisieren" aria-label="Bibliothek aktualisieren" disabled={app.refreshing} onclick={() => app.refresh()} data-testid="library-refresh">
          <span class:spin={app.refreshing}><Icon name="refresh" size={15} /></span>
        </button>
      </div>
      <div
        class="cards"
        role="list"
        onmouseenter={() => (hovering = true)}
        onmouseleave={() => (hovering = false)}
        data-testid="library-grid"
      >
        {#each games as g, i (g.key)}
          {@const active = g.key === spot.key}
          {@const st = cardState(g)}
          <div role="listitem" class="card-wrap" in:fly|global={{ y: 24, duration: 800, delay: 120 + i * 55, easing: expoOut }}>
            <button
              type="button"
              class="card"
              class:active
              onclick={() => (active ? open(g.key) : select(g.key))}
              title={active ? "Spielseite öffnen" : g.title}
              data-testid="game-tile"
              data-game-key={g.key}
              data-game-id={g.gameId}
            >
              <span class="img"><Media src={g.cover ?? g.banner} alt="" placeholder={g.title} /></span>
              <span class="track" aria-hidden="true">
                {#if active && rotating}
                  {#key spot.key}
                    <span class="fill" class:paused={hovering} style:animation-duration="{ROTATE_MS}ms" onanimationend={next}></span>
                  {/key}
                {:else if active}
                  <span class="fill full"></span>
                {/if}
              </span>
              <span class="name">{g.title}</span>
              {#if st}<span class="state" data-testid="game-tile-status">{st}</span>{/if}
            </button>
          </div>
        {/each}
      </div>
    </div>
  {/if}
</section>

<style>
  .home {
    flex: 1;
    display: flex;
    flex-direction: column;
    color: var(--on-art);
  }
  .stage {
    flex: 1;
    min-height: 360px;
    display: flex;
    align-items: flex-end;
    padding: calc(var(--titlebar) + 32px) 64px 36px;
  }
  .copy {
    max-width: 640px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .kicker {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    font-weight: 500;
    letter-spacing: 0.02em;
    color: var(--on-art-muted);
  }
  .sep {
    color: var(--on-art-faint);
  }
  .ea {
    margin-left: 4px;
    padding: 2px 7px;
    border: 1px solid var(--accent);
    border-radius: 3px;
    color: var(--accent);
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  h1 {
    font-size: clamp(56px, 7.2vw, 104px);
    text-shadow: 0 6px 40px rgba(0, 0, 0, 0.35);
  }
  .summary {
    max-width: 52ch;
    font-size: 15.5px;
    line-height: 1.55;
    color: var(--on-art-muted);
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 10px;
  }
  .more {
    height: 56px;
    padding: 0 22px;
    border-radius: 4px;
  }
  .more :global(svg) {
    transition: transform 300ms var(--ease-out);
  }
  .more:hover :global(svg) {
    transform: translateX(3px);
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--on-art-faint);
  }
  .pulse {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: #4cc38a;
    animation: breathe 1.8s ease-in-out infinite;
  }
  @keyframes breathe {
    50% {
      box-shadow: 0 0 0 6px rgba(76, 195, 138, 0);
      opacity: 0.6;
    }
  }

  .shelf {
    padding: 0 64px 32px;
  }
  .shelf-head {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 14px;
    color: var(--on-art-muted);
  }
  .count {
    font-size: 12px;
    color: var(--on-art-faint);
  }
  .refresh {
    margin-left: 2px;
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--on-art-faint);
    cursor: pointer;
    transition: color 200ms var(--ease);
  }
  .refresh:hover {
    color: var(--on-art);
  }
  .cards {
    display: flex;
    gap: 18px;
    overflow-x: auto;
    padding: 8px 4px 10px;
    margin: -8px -4px 0;
    scrollbar-width: none;
  }
  .card-wrap {
    flex: none;
  }
  .card {
    width: 216px;
    display: flex;
    flex-direction: column;
    gap: 0;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }
  .img {
    position: relative;
    display: block;
    aspect-ratio: 16 / 9;
    border-radius: 6px;
    overflow: hidden;
    background: rgba(255, 255, 255, 0.05);
    box-shadow: 0 0 0 1px rgba(255, 255, 255, 0.08);
    filter: brightness(0.62) saturate(0.8);
    transform: translateY(0);
    transition:
      filter 450ms var(--ease-out),
      transform 450ms var(--ease-out),
      box-shadow 450ms var(--ease-out);
  }
  .img :global(img) {
    transition:
      transform 900ms var(--ease-out),
      opacity 400ms var(--ease);
  }
  .card:hover .img,
  .card:focus-visible .img {
    filter: brightness(0.9) saturate(1);
    transform: translateY(-4px);
  }
  .card:hover .img :global(img) {
    transform: scale(1.06);
  }
  .card.active .img {
    filter: none;
    transform: translateY(-4px);
    box-shadow:
      0 0 0 1px rgba(255, 255, 255, 0.5),
      0 16px 34px -14px rgba(0, 0, 0, 0.8);
  }
  .card:focus-visible {
    outline: none;
  }
  .card:focus-visible .img {
    box-shadow: 0 0 0 2px var(--accent);
  }
  .track {
    display: block;
    height: 2px;
    margin: 10px 0 9px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
  }
  .fill {
    display: block;
    height: 100%;
    background: var(--on-art);
    transform-origin: left;
    animation: grow linear forwards;
  }
  .fill.paused {
    animation-play-state: paused;
  }
  .fill.full {
    animation: none;
  }
  @keyframes grow {
    from {
      transform: scaleX(0);
    }
    to {
      transform: scaleX(1);
    }
  }
  .name {
    font-family: var(--display);
    font-size: 17px;
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--on-art-muted);
    transition: color 300ms var(--ease);
  }
  .card:hover .name,
  .card.active .name {
    color: var(--on-art);
  }
  .state {
    font-size: 12px;
    color: var(--on-art-faint);
  }

  .center {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 64px;
    text-align: center;
    color: var(--on-art-muted);
  }
  .center h2 {
    font-size: 48px;
    color: var(--on-art);
  }
  .center .btn {
    margin-top: 8px;
  }
  .skeleton {
    gap: 18px;
  }
  .sk {
    display: block;
    border-radius: 6px;
    background: linear-gradient(90deg, rgba(255, 255, 255, 0.05), rgba(255, 255, 255, 0.1), rgba(255, 255, 255, 0.05));
    background-size: 200% 100%;
    animation: shimmer 1.4s linear infinite;
  }
  .sk-title {
    width: 420px;
    height: 72px;
  }
  .sk-line {
    width: 320px;
    height: 14px;
  }
  .sk-btn {
    width: 220px;
    height: 56px;
  }
  @keyframes shimmer {
    to {
      background-position: -200% 0;
    }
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
