<script lang="ts">
  // Schmale Leiste über dem Spielbild: Startseite, Spiele als Icons, unten Konto und Einstellungen.
  // Der Marker gleitet zum aktiven Eintrag; Namen und Status erscheinen als Tooltip.
  import { tick } from "svelte";
  import { sortGames } from "../lib/filter";
  import { percent } from "../lib/format";
  import { app } from "../lib/state.svelte";
  import { loginMissing, primaryAction, tileStatus } from "../lib/status";
  import Icon from "./Icon.svelte";
  import Media from "./Media.svelte";

  const games = $derived(sortGames(app.library.map((g) => ({ ...g, job: app.jobFor(g.key) ?? g.job }))));
  const authSources = $derived(app.sources.filter((s) => s.enabled && s.auth.mode !== "none"));
  const account = $derived(authSources.find((s) => s.account)?.account ?? null);
  const loginNeeded = $derived(authSources.some((s) => loginMissing(s)));

  function info(g: (typeof games)[number]) {
    const needsLogin = loginMissing(app.sources.find((s) => s.key === g.sourceKey));
    const action = primaryAction(g, g.job, needsLogin);
    const st = action === "login" ? null : tileStatus(g, g.job, needsLogin);
    const progress = g.job ? percent(g.job.progress.done, g.job.progress.total) : null;
    return { action, st, progress };
  }

  // Gleitender Marker: Position des aktiven Eintrags messen.
  let inner: HTMLDivElement | undefined = $state();
  let markerY = $state<number | null>(null);
  $effect(() => {
    void app.route;
    void games.length;
    tick().then(() => {
      const el = inner?.querySelector<HTMLElement>("[aria-current='page']");
      markerY = el ? el.offsetTop + el.offsetHeight / 2 : null;
    });
  });

  // Tooltip außerhalb des Scrollbereichs, damit er nicht abgeschnitten wird.
  let tip = $state<{ title: string; sub: string | null; y: number } | null>(null);
  function showTip(e: MouseEvent | FocusEvent, title: string, sub: string | null = null) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    tip = { title, sub, y: r.top + r.height / 2 };
  }
  const hideTip = () => (tip = null);
</script>

<aside class="rail" data-testid="sidebar">
  <button class="brand" type="button" aria-label="Vibe Games – Startseite" onclick={() => app.navigate({ name: "library" })}>
    <svg width="30" height="30" viewBox="0 0 24 24" aria-hidden="true">
      <rect x="1.5" y="1.5" width="21" height="21" rx="6" fill="var(--accent)" />
      <path d="M7.8 8.4 12 15.9 16.2 8.4" fill="none" stroke="var(--accent-contrast)" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
  </button>

  <div class="scroll">
    <div class="inner" bind:this={inner}>
      {#if markerY !== null}
        <span class="marker" style:transform="translateY({markerY - 14}px)" aria-hidden="true"></span>
      {/if}

      <button
        type="button"
        class="item home"
        aria-label="Startseite"
        aria-current={app.route.name === "library" ? "page" : undefined}
        onclick={() => app.navigate({ name: "library" })}
        onmouseenter={(e) => showTip(e, "Startseite")}
        onmouseleave={hideTip}
        onfocus={(e) => showTip(e, "Startseite")}
        onblur={hideTip}
        data-testid="nav-library"
      >
        <Icon name="home" size={21} />
      </button>

      <span class="divider" aria-hidden="true"></span>

      {#each games as g (g.key)}
        {@const i = info(g)}
        <button
          type="button"
          class="item game"
          aria-label={g.title}
          aria-current={app.route.name === "game" && app.route.key === g.key ? "page" : undefined}
          onclick={() => app.navigate({ name: "game", key: g.key })}
          onmouseenter={(e) => showTip(e, g.title, i.st?.text ?? (g.earlyAccess ? "Early Access" : null))}
          onmouseleave={hideTip}
          onfocus={(e) => showTip(e, g.title, i.st?.text ?? null)}
          onblur={hideTip}
          data-testid="sidebar-game"
          data-game-key={g.key}
        >
          <span class="thumb"><Media src={g.icon ?? g.cover} alt="" placeholder={g.title} /></span>
          {#if i.progress !== null}
            <svg class="ring" viewBox="0 0 52 52" aria-hidden="true">
              <circle cx="26" cy="26" r="24" pathLength="100" stroke-dasharray="{i.progress} 100" />
            </svg>
          {:else if i.action === "running"}
            <span class="dot live" aria-hidden="true"></span>
          {:else if i.action === "update"}
            <span class="dot update" aria-hidden="true"></span>
          {/if}
        </button>
      {/each}
    </div>
  </div>

  <div class="bottom">
    <button
      type="button"
      class="item"
      aria-label="Einstellungen"
      onclick={() => app.openSettings()}
      onmouseenter={(e) => showTip(e, "Einstellungen")}
      onmouseleave={hideTip}
      data-testid="nav-settings"
    >
      <Icon name="settings" size={21} />
    </button>
    <button
      type="button"
      class="avatar"
      class:on={!!account}
      class:attention={!account && loginNeeded}
      aria-label={account ? `Konto ${account.username}` : "Anmelden"}
      onclick={() => app.openSettings("accounts")}
      onmouseenter={(e) => showTip(e, account ? account.username : "Nicht angemeldet", account ? "Konto verwalten" : "Anmelden")}
      onmouseleave={hideTip}
      data-testid="sidebar-account"
    >
      {#if account}{account.username.slice(0, 1).toUpperCase()}{:else}<Icon name="user" size={18} />{/if}
    </button>
  </div>
</aside>

{#if tip}
  <div class="tip" style:top="{tip.y}px" role="tooltip">
    <strong>{tip.title}</strong>
    {#if tip.sub}<span>{tip.sub}</span>{/if}
  </div>
{/if}

<style>
  .rail {
    position: relative;
    z-index: 2;
    width: 76px;
    flex: none;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    background: rgba(8, 9, 11, 0.55);
    backdrop-filter: blur(24px) saturate(1.3);
    border-right: 1px solid rgba(255, 255, 255, 0.06);
    color: var(--on-art-muted);
    user-select: none;
  }
  .brand {
    height: 72px;
    display: grid;
    place-items: center;
    border: 0;
    background: none;
    cursor: pointer;
    transition: transform 300ms var(--ease-out);
  }
  .brand:hover {
    transform: scale(1.06);
  }
  .scroll {
    flex: 1;
    width: 100%;
    overflow-y: auto;
    scrollbar-width: none;
  }
  .inner {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 6px 0 16px;
  }
  .marker {
    position: absolute;
    left: 0;
    top: 0;
    width: 3px;
    height: 28px;
    border-radius: 0 3px 3px 0;
    background: var(--accent);
    transition: transform 480ms var(--ease-out);
  }
  .item {
    position: relative;
    width: 48px;
    height: 48px;
    flex: none;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: 14px;
    background: transparent;
    color: inherit;
    cursor: pointer;
    transition:
      background-color 200ms var(--ease),
      color 200ms var(--ease),
      border-radius 300ms var(--ease-out),
      transform 300ms var(--ease-out);
  }
  .item:hover {
    color: var(--on-art);
    background: rgba(255, 255, 255, 0.08);
  }
  .item[aria-current="page"] {
    color: var(--on-art);
    background: rgba(255, 255, 255, 0.12);
  }
  .item:active {
    transform: scale(0.94);
  }
  .divider {
    width: 28px;
    height: 1px;
    margin: 2px 0;
    background: rgba(255, 255, 255, 0.1);
  }
  .game {
    background: none !important;
  }
  .thumb {
    width: 48px;
    height: 48px;
    border-radius: 14px;
    overflow: hidden;
    background: rgba(255, 255, 255, 0.06);
    filter: saturate(0.75) brightness(0.8);
    transition:
      border-radius 300ms var(--ease-out),
      filter 250ms var(--ease),
      box-shadow 250ms var(--ease);
  }
  .thumb :global(.ph) {
    background: rgba(255, 255, 255, 0.06);
  }
  .thumb :global(.ph span) {
    font-size: 18px;
    color: var(--on-art-muted);
  }
  .game:hover .thumb,
  .game[aria-current="page"] .thumb {
    border-radius: 12px;
    filter: none;
  }
  .game[aria-current="page"] .thumb {
    box-shadow:
      0 0 0 2px rgba(8, 9, 11, 0.9),
      0 0 0 4px var(--accent);
  }
  .ring {
    position: absolute;
    inset: -2px;
    width: 52px;
    height: 52px;
    transform: rotate(-90deg);
    fill: none;
    stroke: var(--accent);
    stroke-width: 2.5;
    stroke-linecap: round;
    transition: stroke-dasharray 400ms var(--ease);
  }
  .dot {
    position: absolute;
    right: -1px;
    bottom: -1px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2.5px solid #0c0d10;
  }
  .dot.live {
    background: #4cc38a;
  }
  .dot.update {
    background: var(--accent);
  }
  .bottom {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 12px 0 16px;
  }
  .avatar {
    position: relative;
    width: 38px;
    height: 38px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    border: 1px solid rgba(255, 255, 255, 0.16);
    background: rgba(255, 255, 255, 0.06);
    color: var(--on-art-muted);
    font-weight: 700;
    cursor: pointer;
    transition:
      border-color 200ms var(--ease),
      transform 300ms var(--ease-out);
  }
  .avatar:hover {
    border-color: rgba(255, 255, 255, 0.4);
    color: var(--on-art);
  }
  .avatar.on {
    border-color: transparent;
    background: var(--accent);
    color: var(--accent-contrast);
  }
  .avatar.attention::after {
    content: "";
    position: absolute;
    top: -1px;
    right: -1px;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--accent);
    border: 2px solid #0c0d10;
  }
  .tip {
    position: fixed;
    left: 84px;
    z-index: 70;
    transform: translateY(-50%);
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 8px 12px;
    border-radius: 8px;
    background: rgba(12, 13, 16, 0.96);
    border: 1px solid rgba(255, 255, 255, 0.08);
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.45);
    color: var(--on-art);
    font-size: 13px;
    white-space: nowrap;
    pointer-events: none;
    animation: tip-in 180ms var(--ease-out);
  }
  .tip span {
    font-size: 12px;
    color: var(--on-art-faint);
  }
  @keyframes tip-in {
    from {
      opacity: 0;
      transform: translate(-6px, -50%);
    }
  }
</style>
