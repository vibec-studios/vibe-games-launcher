<script lang="ts">
  import EmptyState from "../components/EmptyState.svelte";
  import { href } from "../lib/router.svelte";
</script>

<EmptyState icon="search" title="Seite nicht gefunden" text="Diese Adresse gibt es in der Verwaltung nicht.">
  {#snippet actions()}
    <a class="btn" href={href("/")}>Zur Übersicht</a>
  {/snippet}
</EmptyState>
