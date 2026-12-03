<script lang="ts">
  import { channelLabel } from "../lib/platforms";

  let { channel }: { channel: string } = $props();
</script>

<span class="badge {channel === 'stable' ? 'badge-accent' : channel === 'beta' ? 'badge-warning' : 'badge-outline'}">
  {channelLabel(channel)}
</span>
