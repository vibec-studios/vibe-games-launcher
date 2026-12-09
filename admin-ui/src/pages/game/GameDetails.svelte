<script lang="ts">
  import { untrack } from "svelte";
  import Icon from "../../components/Icon.svelte";
  import Field from "../../components/Field.svelte";
  import TagInput from "../../components/TagInput.svelte";
  import PairList, { type Pair } from "../../components/PairList.svelte";
  import MarkdownEditor from "../../components/MarkdownEditor.svelte";
  import { api, errorMessage, type Game, type Version, type Visibility } from "../../lib/api";
  import { isHttpUrl } from "../../lib/format";
  import { channelLabel } from "../../lib/platforms";
  import { href, router } from "../../lib/router.svelte";
  import { confirmDialog } from "../../lib/confirm.svelte";
  import { toast } from "../../lib/toast.svelte";

  let {
    game,
    versions,
    onsaved,
  }: { game: Game; versions: Version[] | null; onsaved: (g: Game) => void } = $props();

  interface Form {
    title: string;
    summary: string;
    description: string;
    developer: string;
    website: string;
    tags: string[];
    links: Pair[];
    visibility: Visibility;
    latestOverride: string;
  }

  function toForm(g: Game): Form {
    return {
      title: g.title,
      summary: g.summary ?? "",
      description: g.description ?? "",
      developer: g.developer ?? "",
      website: g.website ?? "",
      tags: [...g.tags],
      links: g.links.map((l) => ({ key: l.label, value: l.url })),
      visibility: g.visibility,
      latestOverride: g.latestOverride ?? "",
    };
  }

  let form = $state<Form>(toForm(untrack(() => game)));
  let snapshot = $state(JSON.stringify(untrack(() => form)));
  let saving = $state(false);
  let error = $state<string | null>(null);

  const dirty = $derived(JSON.stringify(form) !== snapshot);

  $effect(() => router.setGuard(() => dirty));

  const published = $derived((versions ?? []).filter((v) => v.published));
  const autoLatest = $derived(published.find((v) => v.channel === "stable")?.version ?? null);

  const websiteError = $derived(form.website && !isHttpUrl(form.website) ? "Bitte eine vollständige URL (https://…) angeben." : null);
  const linkError = $derived(
    form.links.some((l) => (l.key.trim() || l.value.trim()) && (!l.key.trim() || !isHttpUrl(l.value.trim())))
      ? "Jeder Link braucht eine Bezeichnung und eine vollständige URL (https://…)."
      : null,
  );

  const VISIBILITY: { id: Visibility; label: string; text: string }[] = [
    { id: "draft", label: "Entwurf", text: "Nirgends sichtbar – auch nicht per Link. Zum Vorbereiten." },
    {
      id: "hidden",
      label: "Versteckt",
      text: "Nicht in der Spieleliste der Source, aber über den direkten Manifest-Link erreichbar (z. B. für Tests).",
    },
    {
      id: "early_access",
      label: "Early Access",
      text: "Nur für freigeschaltete Mitglieder eines Early-Access-Programms.",
    },
    { id: "public", label: "Öffentlich", text: "Für alle im Launcher sichtbar." },
  ];

  const nullable = (s: string) => (s.trim() ? s.trim() : null);

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!form.title.trim() || websiteError || linkError) return;
    saving = true;
    error = null;
    try {
      const updated = await api.games.update(game.id, {
        title: form.title.trim(),
        summary: nullable(form.summary),
        description: nullable(form.description),
        developer: nullable(form.developer),
        website: nullable(form.website),
        tags: form.tags,
        links: form.links
          .filter((l) => l.key.trim() && l.value.trim())
          .map((l) => ({ label: l.key.trim(), url: l.value.trim() })),
        visibility: form.visibility,
        latestOverride: form.latestOverride || null,
      });
      onsaved(updated);
      form = toForm({ ...game, ...updated });
      snapshot = JSON.stringify(form);
      toast.success("Gespeichert.");
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }

  function reset() {
    form = toForm(game);
    snapshot = JSON.stringify(form);
    error = null;
  }

  async function remove() {
    const ok = await confirmDialog({
      title: "Spiel löschen?",
      message: `„${game.title}“ wird mit allen Versionen und Builds gelöscht. Nicht mehr benötigte Dateien entfernt die Speicherbereinigung. Das lässt sich nicht rückgängig machen.`,
      confirmLabel: "Endgültig löschen",
      danger: true,
      requireText: game.id,
    });
    if (!ok) return;
    try {
      await api.games.remove(game.id);
      snapshot = JSON.stringify(form);
      toast.success(`„${game.title}“ wurde gelöscht.`);
      await router.navigate("/games", { force: true });
    } catch (err) {
      toast.error(err);
    }
  }
</script>

<form class="stack-lg" onsubmit={save}>
  {#if error}
    <div class="alert alert-danger"><Icon name="alert" /><span>{error}</span></div>
  {/if}

  <section class="card stack">
    <h3 class="section-title">Allgemein</h3>
    <div class="form-grid">
      <Field label="Titel" id="gd-title" class="span-2">
        <input id="gd-title" class="input" bind:value={form.title} required maxlength="200" />
      </Field>
      <Field label="Kurzbeschreibung" id="gd-summary" class="span-2" optional hint="Ein Satz für Kacheln und Listen.">
        <input id="gd-summary" class="input" bind:value={form.summary} maxlength="300" />
      </Field>
      <Field label="Entwickler" id="gd-dev" optional>
        <input id="gd-dev" class="input" bind:value={form.developer} maxlength="200" />
      </Field>
      <Field label="Website" id="gd-web" optional error={websiteError}>
        <input
          id="gd-web"
          class="input"
          type="url"
          bind:value={form.website}
          placeholder="https://…"
          aria-invalid={!!websiteError}
        />
      </Field>
      <Field label="Tags" id="gd-tags" class="span-2" optional hint="Mit Enter oder Komma bestätigen.">
        <TagInput id="gd-tags" bind:tags={form.tags} />
      </Field>
    </div>
  </section>

  <section class="card stack">
    <div>
      <h3 class="section-title">Beschreibung</h3>
      <p class="small muted">Ausführliche Beschreibung für die Detailseite im Launcher.</p>
    </div>
    <MarkdownEditor id="gd-desc" bind:value={form.description} rows={12} />
  </section>

  <section class="card stack">
    <div>
      <h3 class="section-title">Links</h3>
      <p class="small muted">Zum Beispiel Discord, Wiki oder Shop.</p>
    </div>
    <PairList bind:pairs={form.links} keyPlaceholder="Bezeichnung" valuePlaceholder="https://…" addLabel="Link hinzufügen" />
    {#if linkError}<p class="field-error">{linkError}</p>{/if}
  </section>

  <section class="card stack">
    <h3 class="section-title">Sichtbarkeit</h3>
    <div class="choice-list" role="radiogroup" aria-label="Sichtbarkeit">
      {#each VISIBILITY as v (v.id)}
        <label class="choice">
          <input type="radio" name="visibility" value={v.id} bind:group={form.visibility} />
          <span>
            <strong>{v.label}</strong>
            <span>{v.text}</span>
          </span>
        </label>
      {/each}
    </div>
    {#if form.visibility === "early_access"}
      <p class="small muted">
        Welche Leute das Spiel sehen, legst du unter <a href={href("/early-access")}>Early Access</a> fest: Das Spiel muss dort in einem
        Programm stehen.
      </p>
    {/if}
  </section>

  <section class="card stack">
    <div>
      <h3 class="section-title">Aktuelle Version („latest“)</h3>
      <p class="small muted">
        Diese Version installiert der Launcher im Kanal „Stabil“. Automatisch ist es die neueste veröffentlichte
        stabile Version.
      </p>
    </div>
    <Field label="Version" id="gd-latest">
      <select id="gd-latest" class="select" bind:value={form.latestOverride}>
        <option value="">Automatisch{autoLatest ? ` (derzeit ${autoLatest})` : " (keine veröffentlichte stabile Version)"}</option>
        {#each published as v (v.id)}
          <option value={v.version}>{v.version}{v.title ? ` – ${v.title}` : ""} · {channelLabel(v.channel)}</option>
        {/each}
        {#if form.latestOverride && !published.some((v) => v.version === form.latestOverride)}
          <option value={form.latestOverride}>{form.latestOverride} (nicht veröffentlicht)</option>
        {/if}
      </select>
    </Field>
  </section>

  <div class="row-between" style:position="sticky" style:bottom="0" style:padding="12px 0" style:background="var(--bg)">
    <button type="button" class="btn btn-danger-ghost" onclick={remove}><Icon name="trash" /> Spiel löschen</button>
    <div class="row">
      {#if dirty}<span class="small muted">Ungespeicherte Änderungen</span>{/if}
      <button type="button" class="btn" onclick={reset} disabled={!dirty || saving}>Verwerfen</button>
      <button
        type="submit"
        class="btn btn-primary"
        disabled={!dirty || saving || !form.title.trim() || !!websiteError || !!linkError}
      >
        {#if saving}<span class="spinner"></span>{/if}
        Speichern
      </button>
    </div>
  </div>
</form>
