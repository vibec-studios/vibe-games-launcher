<script lang="ts">
  import Icon from "./Icon.svelte";
  import { errorMessage } from "../lib/api";

  let { error, onretry }: { error: unknown; onretry?: () => void } = $props();
</script>

<div class="alert alert-danger" role="alert">
  <Icon name="alert" />
  <div class="grow">
    <strong>Das hat nicht geklappt.</strong>
    <div>{errorMessage(error)}</div>
  </div>
  {#if onretry}
    <button type="button" class="btn btn-sm" onclick={onretry}>Erneut versuchen</button>
  {/if}
</div>
