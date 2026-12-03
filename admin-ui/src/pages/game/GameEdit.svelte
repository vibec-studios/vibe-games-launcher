<script lang="ts">
  import Icon from "../../components/Icon.svelte";
  import Loading from "../../components/Loading.svelte";
  import ErrorBox from "../../components/ErrorBox.svelte";
  import VisibilityBadge from "../../components/VisibilityBadge.svelte";
  import GameDetails from "./GameDetails.svelte";
  import GameMedia from "./GameMedia.svelte";
  import GameVersions from "./GameVersions.svelte";
  import GameFiles from "./GameFiles.svelte";
  import GameGithub from "./GameGithub.svelte";
  import { api, ApiError, type Game } from "../../lib/api";
  import { Resource } from "../../lib/resource.svelte";
  import { href } from "../../lib/router.svelte";

  let { params }: { params: Record<string, string> } = $props();

  const gameId = $derived(params.id);
  const tab = $derived(params.tab ?? "details");

  const game = new Resource(() => api.games.get(gameId));
  const versions = new Resource(async () => (await api.versions.list(gameId)).items);

  const TABS = [
    { id: "details", label: "Stammdaten", icon: "pencil" },
    { id: "media", label: "Medien", icon: "image" },
    { id: "versions", label: "Versionen", icon: "tag" },
    { id: "files", label: "Dateien", icon: "folder" },
    { id: "github", label: "GitHub", icon: "github" },
  ];

  function setGame(g: Game) {
    // Liste liefert evtl. keine Galerie/Beschreibung – vorhandene Werte behalten.
    game.data = { ...game.data, ...g } as Game;
  }

  async function refreshAll() {
    await Promise.all([game.reload(), versions.reload()]);
  }
</script>

<nav class="breadcrumb" aria-label="Pfad">
  <a href={href("/games")}>Spiele</a>
  <Icon name="chevron-right" size={14} />
  <span>{game.data?.title ?? gameId}</span>
</nav>

{#if game.loading && !game.data}
  <Loading />
{:else if game.error && !game.data}
  {#if game.error instanceof ApiError && game.error.status === 404}
    <div class="alert alert-warning">
      <Icon name="alert" />
      <span>Das Spiel <code>{gameId}</code> gibt es nicht (mehr). <a href={href("/games")}>Zur Spieleliste</a></span>
    </div>
  {:else}
    <ErrorBox error={game.error} onretry={() => game.load()} />
  {/if}
{:else if game.data}
  {@const g = game.data}
  <div class="page-header">
    <div class="row" style:flex-wrap="nowrap" style:gap="16px">
      <span class="thumb" style:width="52px" style:height="52px" style:border-radius="12px">
        {#if g.icon}
          <img src={g.icon.thumbnailUrl ?? g.icon.url} alt="" />
        {:else}
          <Icon name="gamepad" size={22} />
        {/if}
      </span>
      <div style:min-width="0">
        <h1 class="truncate">{g.title}</h1>
        <div class="row small muted" style:margin-top="4px">
          <code>{g.id}</code>
          <VisibilityBadge visibility={g.visibility} />
          {#if g.latest}<span>Aktuell: <span class="mono">{g.latest}</span></span>{/if}
        </div>
      </div>
    </div>
    <div class="actions">
      <a class="btn" href="/games/{encodeURIComponent(g.id)}/manifest.json" target="_blank" rel="noopener noreferrer">
        <Icon name="external" /> Manifest
      </a>
    </div>
  </div>

  <div class="tabs" role="tablist">
    {#each TABS as t (t.id)}
      <a
        href={href(`/games/${g.id}${t.id === "details" ? "" : "/" + t.id}`)}
        role="tab"
        aria-selected={tab === t.id}
      >
        <Icon name={t.icon} size={15} />
        {t.label}
      </a>
    {/each}
  </div>

  {#if tab === "details"}
    <GameDetails game={g} versions={versions.data} onsaved={setGame} />
  {:else if tab === "media"}
    <GameMedia game={g} onupdated={setGame} />
  {:else if tab === "versions"}
    <GameVersions game={g} {versions} onchanged={refreshAll} />
  {:else if tab === "files"}
    <GameFiles {versions} onchanged={refreshAll} />
  {:else if tab === "github"}
    <GameGithub game={g} {versions} onchanged={refreshAll} />
  {:else}
    <p class="muted">Unbekannter Bereich.</p>
  {/if}
{/if}
