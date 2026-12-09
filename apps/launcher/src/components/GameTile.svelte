<script lang="ts">
  import type { LibraryGame } from "../lib/api";
  import { app } from "../lib/state.svelte";
  import { loginMissing, tileStatus } from "../lib/status";
  import Media from "./Media.svelte";
  import ProgressBar from "./ProgressBar.svelte";

  let { game }: { game: LibraryGame } = $props();
  const job = $derived(app.jobFor(game.key) ?? game.job);
  const needsLogin = $derived(loginMissing(app.sources.find((s) => s.key === game.sourceKey)));
  const status = $derived(tileStatus(game, job, needsLogin));
</script>

<button
  class="tile"
  type="button"
  data-testid="game-tile"
  data-game-key={game.key}
  data-game-id={game.gameId}
  onclick={() => app.navigate({ name: "game", key: game.key })}
>
  <div class="art">
    <Media src={game.cover ?? game.banner} alt="" placeholder={game.title} />
  </div>
  <div class="meta">
    <div class="title" title={game.title}>{game.title}</div>
    <div class="source">
      <span class="source-name">{game.sourceName}</span>
      {#if game.earlyAccess}
        <span class="chip accent ea" title="Nur für freigeschaltete Konten sichtbar" data-testid="game-tile-early-access">Early Access</span>
      {/if}
    </div>
    {#if status}
      <div class="status tone-{status.tone}" data-testid="game-tile-status">
        {#if status.progress !== undefined}
          <ProgressBar value={status.progress} thin paused={job?.state !== "running"} testid="game-tile-progress" />
        {/if}
        <span>{status.text}</span>
      </div>
    {/if}
  </div>
</button>

<style>
  .tile {
    display: flex;
    flex-direction: column;
    text-align: left;
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
    min-width: 0;
    border-radius: var(--radius);
  }
  .art {
    aspect-ratio: 16 / 9;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    overflow: hidden;
    background: var(--bg-subtle);
    transition: border-color 140ms var(--ease);
  }
  .tile:hover .art,
  .tile:focus-visible .art {
    border-color: var(--accent-border);
  }
  .tile:focus-visible {
    outline-offset: 4px;
  }
  .meta {
    padding: 10px 2px 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .title {
    font-weight: 600;
    font-size: 14.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .source {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 12.5px;
    color: var(--text-faint);
  }
  .source-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ea {
    flex-shrink: 0;
    height: 18px;
    padding: 0 6px;
    font-size: 11px;
  }
  .status {
    margin-top: 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 500;
  }
  .tone-muted {
    color: var(--text-muted);
  }
  .tone-accent {
    color: var(--accent);
  }
  .tone-warning {
    color: var(--warning);
  }
  .tone-danger {
    color: var(--danger);
  }
  .tone-success {
    color: var(--success);
  }
</style>
