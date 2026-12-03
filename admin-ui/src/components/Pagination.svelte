<script lang="ts">
  import Icon from "./Icon.svelte";
  import { formatNumber } from "../lib/format";

  let {
    total,
    limit,
    offset = $bindable(0),
  }: { total: number; limit: number; offset?: number } = $props();

  const from = $derived(total === 0 ? 0 : offset + 1);
  const to = $derived(Math.min(offset + limit, total));
  const page = $derived(Math.floor(offset / limit) + 1);
  const pages = $derived(Math.max(1, Math.ceil(total / limit)));
</script>

<div class="pagination">
  <span class="num">{formatNumber(from)}–{formatNumber(to)} von {formatNumber(total)}</span>
  <div class="row">
    <button
      type="button"
      class="btn btn-sm"
      disabled={offset === 0}
      onclick={() => (offset = Math.max(0, offset - limit))}
    >
      <Icon name="chevron-left" size={14} /> Zurück
    </button>
    <span class="num">Seite {page} / {pages}</span>
    <button type="button" class="btn btn-sm" disabled={to >= total} onclick={() => (offset = offset + limit)}>
      Weiter <Icon name="chevron-right" size={14} />
    </button>
  </div>
</div>
