<script lang="ts">
  // Download-Anzeige in der Kopfzeile mit Liste aller Jobs.
  import { percent } from "../lib/format";
  import { app } from "../lib/state.svelte";
  import DownloadPanel from "./DownloadPanel.svelte";
  import Icon from "./Icon.svelte";

  let open = $state(false);
  let root: HTMLDivElement | undefined = $state();
  const jobs = $derived(Object.values(app.jobs));
  const active = $derived(app.activeJob());
  const p = $derived(active ? percent(active.progress.done, active.progress.total) : 0);

  $effect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => {
      if (root && !root.contains(e.target as Node)) open = false;
    };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && (open = false);
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", esc);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", esc);
    };
  });
</script>

{#if jobs.length > 0}
  <div class="wrap" bind:this={root}>
    <button
      class="btn quiet trigger"
      type="button"
      aria-expanded={open}
      onclick={() => (open = !open)}
      data-testid="downloads-button"
      title="Downloads"
    >
      <span class="ring" style:--p={p}>
        <Icon name="download" size={15} />
      </span>
      <span class="tabular">{active ? `${Math.floor(p)} %` : jobs.length}</span>
    </button>
    {#if open}
      <div class="menu card" data-testid="downloads-panel">
        <div class="menu-head">Downloads</div>
        {#each jobs as job (job.key)}
          <div class="item">
            <button class="link" type="button" onclick={() => ((open = false), app.navigate({ name: "game", key: job.key }))}>
              {job.title}
            </button>
            <DownloadPanel {job} compact />
          </div>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .wrap {
    position: relative;
  }
  .trigger {
    gap: 8px;
    color: var(--text);
  }
  .ring {
    --p: 0;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background:
      radial-gradient(closest-side, var(--bg) 78%, transparent 80%),
      conic-gradient(var(--accent) calc(var(--p) * 1%), var(--border) 0);
    color: var(--accent);
  }
  .menu {
    position: absolute;
    right: 0;
    top: calc(100% + 8px);
    width: 420px;
    max-height: 70vh;
    overflow: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    z-index: 40;
    background: var(--bg);
  }
  .menu-head {
    font-weight: 600;
    padding: 2px 4px;
  }
  .item {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .link {
    border: 0;
    background: none;
    padding: 0 4px;
    text-align: left;
    font-weight: 500;
    color: var(--text);
    cursor: pointer;
  }
  .link:hover {
    color: var(--accent);
  }
</style>
