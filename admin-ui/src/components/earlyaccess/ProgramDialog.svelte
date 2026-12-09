<script lang="ts">
  import Dialog from "../Dialog.svelte";
  import Field from "../Field.svelte";
  import Icon from "../Icon.svelte";
  import Loading from "../Loading.svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import { api, errorMessage, type EarlyAccessProgram, type Game, type Visibility } from "../../lib/api";
  import { Resource } from "../../lib/resource.svelte";

  let {
    open = $bindable(false),
    program = null,
    onsaved,
  }: {
    open?: boolean;
    /** null: neues Programm anlegen */
    program?: EarlyAccessProgram | null;
    onsaved: (p: EarlyAccessProgram) => void;
  } = $props();

  const VIS_LABEL: Record<Visibility, string> = {
    public: "Für alle sichtbar",
    hidden: "Versteckt",
    draft: "Entwurf",
    early_access: "Early Access",
  };

  const games = new Resource<Game[]>(async () => (await api.games.list()).items, false);

  let name = $state("");
  let description = $state("");
  let gameIds = $state<string[]>([]);
  let saving = $state(false);
  let error = $state<string | null>(null);

  // Beim Öffnen Formular füllen und Spiele laden.
  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      name = program?.name ?? "";
      description = program?.description ?? "";
      gameIds = program?.games.map((g) => g.id) ?? [];
      error = null;
      void games.load(true);
    }
    wasOpen = open;
  });

  // Spiele, die im Programm stehen, aber nicht mehr in der Liste sind (z. B. gelöscht), trotzdem anzeigen.
  const options = $derived.by(() => {
    const list = (games.data ?? []).map((g) => ({ id: g.id, title: g.title, visibility: g.visibility }));
    for (const g of program?.games ?? []) if (!list.some((x) => x.id === g.id)) list.push(g);
    return list;
  });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!name.trim() || gameIds.length === 0) return;
    saving = true;
    error = null;
    const body = { name: name.trim(), description: description.trim() || null, gameIds };
    try {
      const saved = program ? await api.earlyAccess.update(program.id, body) : await api.earlyAccess.create(body);
      open = false;
      onsaved(saved);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title={program ? "Programm bearbeiten" : "Programm erstellen"} wide>
  <form id="ea-program" class="stack" onsubmit={submit}>
    {#if error}
      <div class="alert alert-danger"><Icon name="alert" /><span>{error}</span></div>
    {/if}
    <Field label="Name" id="ea-name" hint="Sehen auch die Spieler, z. B. „Salzwind Alpha“.">
      <!-- svelte-ignore a11y_autofocus -->
      <input id="ea-name" class="input" bind:value={name} required maxlength="100" autofocus />
    </Field>
    <Field label="Beschreibung" id="ea-desc" optional hint="Erscheint auf der Einladungsseite.">
      <textarea id="ea-desc" class="textarea" rows="3" bind:value={description} maxlength="1000"></textarea>
    </Field>
    <Field label="Spiele" hint="Mitglieder sehen diese Spiele im Launcher. Mindestens eins auswählen.">
      {#if games.loading && !games.data}
        <Loading />
      {:else if games.error && !games.data}
        <ErrorBox error={games.error} onretry={() => games.load()} />
      {:else if options.length === 0}
        <p class="small muted">Noch keine Spiele angelegt.</p>
      {:else}
        <div class="choice-list" style:max-height="300px" style:overflow-y="auto">
          {#each options as g (g.id)}
            <label class="choice">
              <input type="checkbox" value={g.id} bind:group={gameIds} />
              <span>
                <strong>{g.title}</strong>
                <span>{VIS_LABEL[g.visibility] ?? g.visibility}</span>
              </span>
            </label>
          {/each}
        </div>
      {/if}
    </Field>
  </form>
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => (open = false)}>Abbrechen</button>
    <button type="submit" form="ea-program" class="btn btn-primary" disabled={saving || !name.trim() || gameIds.length === 0}>
      {#if saving}<span class="spinner"></span>{/if}
      {program ? "Speichern" : "Erstellen"}
    </button>
  {/snippet}
</Dialog>
