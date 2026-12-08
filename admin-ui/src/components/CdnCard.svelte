<script lang="ts">
  import { untrack } from "svelte";
  import ChannelBadge from "./ChannelBadge.svelte";
  import Icon from "./Icon.svelte";
  import Switch from "./Switch.svelte";
  import { api, type CdnGame, type CdnStatus } from "../lib/api";
  import { formatBytes } from "../lib/format";
  import { toast } from "../lib/toast.svelte";

  let { cdn }: { cdn: CdnStatus | null } = $props();

  let current = $state(untrack(() => cdn));
  let busy = $state<string | null>(null);

  $effect(() => {
    current = cdn;
  });

  const pending = $derived((current?.games ?? []).filter((g) => g.enabled && g.readyBytes < g.bytes));
  const missing = $derived(pending.reduce((n, g) => n + g.bytes - g.readyBytes, 0));

  // Solange hochgeladen wird, den Stand nachladen
  $effect(() => {
    if (pending.length === 0) return;
    const timer = setInterval(async () => {
      if (busy) return;
      try {
        const s = await api.storage.get();
        if (!busy) current = s.cdn;
      } catch {
        // nächster Versuch folgt
      }
    }, 3000);
    return () => clearInterval(timer);
  });

  async function toggle(g: CdnGame, enabled: boolean) {
    busy = g.gameId;
    try {
      current = await api.storage.setCdn(g.gameId, enabled);
      toast.success(enabled ? `${g.title} wird hochgeladen.` : `${g.title} wird aus dem Download-Speicher entfernt.`);
    } catch (err) {
      g.enabled = !enabled;
      toast.error(err);
    } finally {
      busy = null;
    }
  }
</script>

<section class="card-flush" data-testid="cdn">
  <div class="card-header">
    <div>
      <h3 class="section-title">Schnelle Downloads</h3>
      <p>
        Eingeschaltete Spiele laden Spieler direkt aus dem Cloud-Speicher statt über die Leitung dieses Servers. Dort liegt immer nur die
        neueste Version, auch wenn sie eine Beta ist.
      </p>
    </div>
  </div>
  {#if !current}
    <p class="muted" style:padding="20px 24px" style:margin="0">
      Noch kein Cloud-Speicher eingerichtet. Dafür braucht der Server <code>CDN_BUCKET</code> und die zugehörigen Zugangsdaten (siehe
      SELF-HOSTING.md).
    </p>
  {:else}
    {#if current.error}
      <div class="alert alert-danger" style:margin="16px 24px">
        <Icon name="alert" />
        <span style:overflow-wrap="anywhere">
          {current.healthy ? "Abgleich fehlgeschlagen" : "Cloud-Speicher nicht nutzbar, alle Downloads laufen über diesen Server"}: {current.error}
        </span>
      </div>
    {/if}
    <ul class="list">
      {#each current.games as g (g.gameId)}
        {@const done = Math.min(g.bytes, g.readyBytes + (pending.length === 1 ? current.uploadBytes : 0))}
        <li class="stack-sm">
          <div class="row-between">
            <Switch
              bind:checked={g.enabled}
              label={g.title}
              disabled={busy !== null || (g.versions.length === 0 && !g.enabled)}
              onchange={(on) => toggle(g, on)}
            />
            <span class="small muted num">
              {#if g.versions.length === 0}
                keine veröffentlichte Version
              {:else if !g.enabled}
                {formatBytes(g.bytes)}
              {:else if g.readyBytes < g.bytes}
                {formatBytes(done)} von {formatBytes(g.bytes)}
              {:else}
                {formatBytes(g.bytes)} · bereit
              {/if}
            </span>
          </div>
          {#if g.enabled && g.versions.length > 0}
            <div class="row small muted" style:flex-wrap="wrap">
              {#each g.versions as v (v.platform)}
                <span class="row" style:gap="6px">{v.version} <ChannelBadge channel={v.channel} /> {v.platform}</span>
              {/each}
            </div>
            {#if g.readyBytes < g.bytes}
              <div class="progress"><div class="progress-bar" style:width="{(done / g.bytes) * 100}%"></div></div>
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
    <p class="small muted" style:padding="12px 24px" style:margin="0">
      Belegt: {formatBytes(current.bytes)}{#if current.unusedBytes > 0}&nbsp;(davon {formatBytes(current.unusedBytes)} von alten Versionen, werden in
        etwa einer Stunde gelöscht){/if}{#if missing > 0}, {formatBytes(missing)} fehlen noch{/if}. Ältere Versionen bleiben auf diesem Server und
      laden von hier.
    </p>
  {/if}
</section>
