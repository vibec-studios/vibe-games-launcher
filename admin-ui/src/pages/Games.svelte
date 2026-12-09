<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import VisibilityBadge from "../components/VisibilityBadge.svelte";
  import Dialog from "../components/Dialog.svelte";
  import Field from "../components/Field.svelte";
  import { api, errorMessage, type Game, type Visibility } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { formatBytes, slugify, ID_PATTERN } from "../lib/format";
  import { platformLabel, platformShort } from "../lib/platforms";
  import { href, router } from "../lib/router.svelte";
  import { toast } from "../lib/toast.svelte";

  const games = new Resource(async () => (await api.games.list()).items);

  // ---------------------------------------------------------------- Sortierung
  let savingOrder = $state(false);
  let dragIndex = $state<number | null>(null);
  let dropIndex = $state<number | null>(null);

  async function applyOrder(next: Game[]) {
    const previous = games.data;
    games.data = next;
    savingOrder = true;
    try {
      const res = await api.games.reorder(next.map((g) => g.id));
      games.data = res.items;
    } catch (err) {
      games.data = previous;
      toast.error(err);
    } finally {
      savingOrder = false;
    }
  }

  function move(index: number, delta: number) {
    const list = games.data;
    if (!list) return;
    const target = index + delta;
    if (target < 0 || target >= list.length) return;
    const next = [...list];
    const [item] = next.splice(index, 1);
    next.splice(target, 0, item);
    void applyOrder(next);
  }

  function onDragStart(e: DragEvent, index: number) {
    dragIndex = index;
    e.dataTransfer?.setData("text/plain", String(index));
    if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
  }

  function onDragOver(e: DragEvent, index: number) {
    if (dragIndex === null) return;
    e.preventDefault();
    dropIndex = index;
  }

  function onDrop(e: DragEvent, index: number) {
    e.preventDefault();
    const from = dragIndex;
    dragIndex = null;
    dropIndex = null;
    const list = games.data;
    if (from === null || !list || from === index) return;
    const next = [...list];
    const [item] = next.splice(from, 1);
    next.splice(from < index ? index - 1 : index, 0, item);
    void applyOrder(next);
  }

  function onDragEnd() {
    dragIndex = null;
    dropIndex = null;
  }

  // ---------------------------------------------------------------- Anlegen
  let createOpen = $state(false);
  let newTitle = $state("");
  let newId = $state("");
  let idTouched = $state(false);
  let newSummary = $state("");
  let newVisibility = $state<Visibility>("draft");
  let creating = $state(false);
  let createError = $state<string | null>(null);

  const suggestedId = $derived(slugify(newTitle));
  const effectiveId = $derived(idTouched ? newId : suggestedId);
  const idError = $derived(
    effectiveId && !ID_PATTERN.test(effectiveId)
      ? "Nur Kleinbuchstaben, Ziffern, Punkt, Binde- und Unterstrich; beginnt mit Buchstabe oder Ziffer; max. 64 Zeichen."
      : games.data?.some((g) => g.id === effectiveId)
        ? "Diese ID ist bereits vergeben."
        : null,
  );

  function openCreate() {
    newTitle = "";
    newId = "";
    idTouched = false;
    newSummary = "";
    newVisibility = "draft";
    createError = null;
    createOpen = true;
  }

  async function create(e: SubmitEvent) {
    e.preventDefault();
    if (!newTitle.trim() || !effectiveId || idError) return;
    creating = true;
    createError = null;
    try {
      const game = await api.games.create({
        id: effectiveId,
        title: newTitle.trim(),
        summary: newSummary.trim() || undefined,
        visibility: newVisibility,
      });
      createOpen = false;
      toast.success(`„${game.title}“ wurde angelegt.`);
      await router.navigate(`/games/${game.id}`);
    } catch (err) {
      createError = errorMessage(err);
    } finally {
      creating = false;
    }
  }
</script>

<div class="page-header">
  <div>
    <h1>Spiele</h1>
    <p>Die Reihenfolge hier ist auch die Reihenfolge im Launcher.</p>
  </div>
  <div class="actions">
    <button type="button" class="btn btn-primary" onclick={openCreate}><Icon name="plus" /> Neues Spiel</button>
  </div>
</div>

{#if games.loading && !games.data}
  <Loading />
{:else if games.error && !games.data}
  <ErrorBox error={games.error} onretry={() => games.load()} />
{:else if games.data && games.data.length === 0}
  <div class="card">
    <EmptyState icon="gamepad" title="Noch keine Spiele" text="Leg dein erstes Spiel an – danach kannst du Versionen und Builds hinzufügen.">
      {#snippet actions()}
        <button type="button" class="btn btn-primary" onclick={openCreate}><Icon name="plus" /> Neues Spiel</button>
      {/snippet}
    </EmptyState>
  </div>
{:else if games.data}
  <div class="card-flush">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th style:width="1%"><span class="visually-hidden">Reihenfolge</span></th>
            <th>Spiel</th>
            <th>Sichtbarkeit</th>
            <th>Aktuell</th>
            <th>Plattformen</th>
            <th class="text-right">Speicher</th>
            <th class="actions-cell"><span class="visually-hidden">Aktionen</span></th>
          </tr>
        </thead>
        <tbody>
          {#each games.data as game, i (game.id)}
            <tr
              class:dragging={dragIndex === i}
              class:drop-target={dropIndex === i && dragIndex !== i}
              ondragover={(e) => onDragOver(e, i)}
              ondrop={(e) => onDrop(e, i)}
            >
              <td>
                <div class="row nowrap" style:flex-wrap="nowrap" style:gap="0">
                  <span
                    class="drag-handle btn btn-ghost btn-icon btn-sm"
                    draggable="true"
                    role="button"
                    tabindex="-1"
                    aria-label="Ziehen zum Sortieren"
                    ondragstart={(e) => onDragStart(e, i)}
                    ondragend={onDragEnd}
                  >
                    <Icon name="grip" />
                  </span>
                  <div class="stack-sm" style:gap="0">
                    <button
                      type="button"
                      class="btn btn-ghost btn-icon btn-sm"
                      style:height="16px"
                      disabled={i === 0 || savingOrder}
                      onclick={() => move(i, -1)}
                      aria-label="{game.title} nach oben"
                    >
                      <Icon name="chevron-up" size={14} />
                    </button>
                    <button
                      type="button"
                      class="btn btn-ghost btn-icon btn-sm"
                      style:height="16px"
                      disabled={i === games.data.length - 1 || savingOrder}
                      onclick={() => move(i, 1)}
                      aria-label="{game.title} nach unten"
                    >
                      <Icon name="chevron-down" size={14} />
                    </button>
                  </div>
                </div>
              </td>
              <td>
                <a href={href(`/games/${game.id}`)} class="row nowrap" style:flex-wrap="nowrap" style:color="inherit">
                  <span class="thumb">
                    {#if game.icon}
                      <img src={game.icon.thumbnailUrl ?? game.icon.url} alt="" />
                    {:else}
                      <Icon name="gamepad" />
                    {/if}
                  </span>
                  <span style:min-width="0">
                    <strong class="truncate" style:display="block">{game.title}</strong>
                    <code class="xsmall faint">{game.id}</code>
                  </span>
                </a>
              </td>
              <td><VisibilityBadge visibility={game.visibility} /></td>
              <td>
                {#if game.latest}
                  <span class="mono">{game.latest}</span>
                  {#if game.latestOverride}<span class="badge" title="Manuell festgelegt">manuell</span>{/if}
                {:else}
                  <span class="faint">–</span>
                {/if}
                <div class="xsmall faint nowrap">{game.versionCount} {game.versionCount === 1 ? "Version" : "Versionen"}</div>
              </td>
              <td>
                {#if game.platforms.length}
                  <div class="chips">
                    {#each game.platforms as p (p)}
                      <span class="badge" title={platformLabel(p)}>{platformShort(p)}</span>
                    {/each}
                  </div>
                {:else}
                  <span class="faint">–</span>
                {/if}
              </td>
              <td class="text-right num nowrap muted">{formatBytes(game.storageBytes)}</td>
              <td class="actions-cell">
                <a class="btn btn-sm" href={href(`/games/${game.id}`)}><Icon name="pencil" size={14} /> Bearbeiten</a>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>
{/if}

<Dialog bind:open={createOpen} title="Neues Spiel">
  <form id="create-game" class="stack" onsubmit={create}>
    {#if createError}
      <div class="alert alert-danger"><Icon name="alert" /><span>{createError}</span></div>
    {/if}
    <Field label="Titel" id="ng-title">
      <!-- svelte-ignore a11y_autofocus -->
      <input id="ng-title" class="input" bind:value={newTitle} required maxlength="200" autofocus />
    </Field>
    <Field
      label="ID"
      id="ng-id"
      error={idError}
      hint="Erscheint in Adressen (z. B. games/{effectiveId || 'mein-spiel'}/manifest.json) und kann später nicht geändert werden."
    >
      <input
        id="ng-id"
        class="input mono"
        value={effectiveId}
        oninput={(e) => {
          idTouched = true;
          newId = e.currentTarget.value.toLowerCase();
        }}
        aria-invalid={!!idError}
        required
        maxlength="64"
        placeholder="mein-spiel"
        spellcheck="false"
        autocomplete="off"
      />
    </Field>
    <Field label="Kurzbeschreibung" id="ng-summary" optional>
      <input id="ng-summary" class="input" bind:value={newSummary} maxlength="300" />
    </Field>
    <Field label="Sichtbarkeit" id="ng-vis" hint="Neue Spiele starten am besten als Entwurf.">
      <select id="ng-vis" class="select" bind:value={newVisibility}>
        <option value="draft">Entwurf – unsichtbar</option>
        <option value="hidden">Versteckt – nur per direktem Link</option>
        <option value="early_access">Early Access – nur für freigeschaltete Mitglieder</option>
        <option value="public">Öffentlich</option>
      </select>
    </Field>
  </form>
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => (createOpen = false)}>Abbrechen</button>
    <button
      type="submit"
      form="create-game"
      class="btn btn-primary"
      disabled={creating || !newTitle.trim() || !effectiveId || !!idError}
    >
      {#if creating}<span class="spinner"></span>{/if}
      Anlegen
    </button>
  {/snippet}
</Dialog>
