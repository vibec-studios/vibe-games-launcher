<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import Field from "../components/Field.svelte";
  import MediaSlot from "../components/MediaSlot.svelte";
  import CopyButton from "../components/CopyButton.svelte";
  import { api, errorMessage, type AuthRequired, type Settings, type SettingsPatch } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { ID_PATTERN, isHttpUrl } from "../lib/format";
  import { router } from "../lib/router.svelte";
  import { refreshMeta } from "../lib/session.svelte";
  import { confirmDialog } from "../lib/confirm.svelte";
  import { toast } from "../lib/toast.svelte";

  interface Form {
    id: string;
    name: string;
    description: string;
    homepage: string;
    authRequired: AuthRequired;
    multiplayerUrl: string;
  }

  let form = $state<Form | null>(null);
  let snapshot = $state("");
  let saving = $state(false);
  let error = $state<string | null>(null);

  function toForm(s: Settings): Form {
    return {
      id: s.id,
      name: s.name,
      description: s.description ?? "",
      homepage: s.homepage ?? "",
      authRequired: s.authRequired,
      multiplayerUrl: s.multiplayerUrl ?? "",
    };
  }

  const settings = new Resource(async () => {
    const s = await api.settings.get();
    form = toForm(s);
    snapshot = JSON.stringify(form);
    return s;
  });

  const dirty = $derived(form !== null && JSON.stringify(form) !== snapshot);
  $effect(() => router.setGuard(() => dirty));

  const idError = $derived(form && !ID_PATTERN.test(form.id) ? "Kleinbuchstaben, Ziffern, . _ - (max. 64 Zeichen)." : null);
  const homepageError = $derived(form?.homepage && !isHttpUrl(form.homepage) ? "Bitte eine vollständige URL angeben." : null);
  const mpError = $derived(form?.multiplayerUrl && !isHttpUrl(form.multiplayerUrl) ? "Bitte eine vollständige URL angeben." : null);

  const AUTH: { id: AuthRequired; label: string; text: string }[] = [
    { id: "none", label: "Öffentlich", text: "Alles ist ohne Anmeldung abrufbar." },
    {
      id: "downloads",
      label: "Downloads geschützt",
      text: "Katalog und Beschreibungen sind öffentlich, Spieldateien nur mit Anmeldung bzw. Zugangsschlüssel.",
    },
    {
      id: "all",
      label: "Alles geschützt",
      text: "Auch Manifeste und Bilder nur mit Anmeldung. source.json bleibt öffentlich, damit der Launcher weiß, wie er sich anmeldet.",
    },
  ];

  async function save(e: SubmitEvent) {
    e.preventDefault();
    const s = settings.data;
    if (!form || !s || idError || homepageError || mpError || !form.name.trim()) return;
    if (form.id !== s.id) {
      const ok = await confirmDialog({
        title: "Source-ID ändern?",
        message:
          "Launcher erkennen die Source an ihrer ID. Nach einer Änderung halten bestehende Installationen sie womöglich für eine andere Source (Anmeldungen, Installationen und Einstellungen gehen verloren).",
        confirmLabel: "ID trotzdem ändern",
        danger: true,
      });
      if (!ok) return;
    }
    const body: SettingsPatch = {};
    const nz = (v: string) => (v.trim() ? v.trim() : null);
    if (form.id !== s.id) body.id = form.id;
    if (form.name.trim() !== s.name) body.name = form.name.trim();
    if (nz(form.description) !== (s.description ?? null)) body.description = nz(form.description);
    if (nz(form.homepage) !== (s.homepage ?? null)) body.homepage = nz(form.homepage);
    if (!s.authOverridden && form.authRequired !== s.authRequired) body.authRequired = form.authRequired;
    if (!s.multiplayerOverridden && nz(form.multiplayerUrl) !== (s.multiplayerUrl ?? null)) {
      body.multiplayerUrl = nz(form.multiplayerUrl);
    }
    saving = true;
    error = null;
    try {
      const updated = await api.settings.update(body);
      settings.data = updated;
      form = toForm(updated);
      snapshot = JSON.stringify(form);
      void refreshMeta();
      toast.success("Einstellungen gespeichert.");
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }

  async function setIcon(mediaId: string | null) {
    const updated = await api.settings.update({ iconMediaId: mediaId });
    if (settings.data) settings.data = { ...settings.data, icon: updated.icon };
    toast.success(mediaId ? "Icon gespeichert." : "Icon entfernt.");
  }

  function reset() {
    if (settings.data) {
      form = toForm(settings.data);
      snapshot = JSON.stringify(form);
      error = null;
    }
  }
</script>

<div class="page-header">
  <div>
    <h1>Source-Einstellungen</h1>
    <p>So erscheint diese Source im Launcher (<code>source.json</code>).</p>
  </div>
  {#if settings.data?.publicUrl}
    <div class="actions">
      <a class="btn" href="/source.json" target="_blank" rel="noopener noreferrer"><Icon name="external" /> source.json</a>
    </div>
  {/if}
</div>

{#if settings.loading && !settings.data}
  <Loading />
{:else if settings.error && !settings.data}
  <ErrorBox error={settings.error} onretry={() => settings.load()} />
{:else if settings.data && form}
  {@const s = settings.data}
  <form class="stack-lg" onsubmit={save}>
    {#if error}
      <div class="alert alert-danger"><Icon name="alert" /><span>{error}</span></div>
    {/if}

    <section class="card stack">
      <h3 class="section-title">Allgemein</h3>
      <div class="grid-main-side">
        <div class="form-grid">
          <Field label="Name" id="st-name" class="span-2">
            <input id="st-name" class="input" bind:value={form.name} required maxlength="100" />
          </Field>
          <Field label="ID" id="st-id" class="span-2" error={idError}>
            <input id="st-id" class="input mono" bind:value={form.id} required maxlength="64" aria-invalid={!!idError} spellcheck="false" />
          </Field>
          {#if form.id !== s.id}
            <div class="alert alert-warning span-2">
              <Icon name="alert" />
              <span>
                <strong>Vorsicht:</strong> Launcher erkennen die Source an ihrer ID. Wer sie schon hinzugefügt hat, sieht
                nach einer Änderung womöglich eine „neue“ Source.
              </span>
            </div>
          {/if}
          <Field label="Beschreibung" id="st-desc" class="span-2" optional>
            <textarea id="st-desc" class="textarea" rows="3" bind:value={form.description} maxlength="500"></textarea>
          </Field>
          <Field label="Homepage" id="st-home" class="span-2" optional error={homepageError}>
            <input id="st-home" class="input" type="url" bind:value={form.homepage} placeholder="https://…" />
          </Field>
        </div>
        <MediaSlot label="Icon" hint="Quadratisch, z. B. 256 × 256 px" aspect="square" media={s.icon} onchange={setIcon} />
      </div>
      {#if s.publicUrl}
        <p class="small muted">
          Öffentliche Adresse: <code>{s.publicUrl}</code>
          <CopyButton text={s.publicUrl} label="Adresse kopieren" />
        </p>
      {/if}
    </section>

    <section class="card stack">
      <div>
        <h3 class="section-title">Zugriffsschutz</h3>
        <p class="small muted">Wer darf was ohne Anmeldung abrufen?</p>
      </div>
      {#if s.authOverridden}
        <div class="alert alert-info">
          <Icon name="lock" />
          <span>Vom Host festgelegt – diese Einstellung lässt sich hier nicht ändern.</span>
        </div>
      {/if}
      <div class="choice-list" role="radiogroup" aria-label="Zugriffsschutz">
        {#each AUTH as a (a.id)}
          <label class="choice">
            <input type="radio" name="authRequired" value={a.id} bind:group={form.authRequired} disabled={s.authOverridden} />
            <span>
              <strong>{a.label} <code class="xsmall faint">{a.id}</code></strong>
              <span>{a.text}</span>
            </span>
          </label>
        {/each}
      </div>
      <div>
        <span class="field-label">Effektiver <code>auth</code>-Block</span>
        {#if s.auth}
          <pre class="json" style:margin-top="6px">{JSON.stringify(s.auth, null, 2)}</pre>
        {:else}
          <p class="small muted">Keiner – die Source ist komplett öffentlich.</p>
        {/if}
      </div>
    </section>

    <section class="card stack">
      <div>
        <h3 class="section-title">Multiplayer</h3>
        <p class="small muted">Wird Spielen beim Start als <code>HENNY_MP_URL</code> übergeben.</p>
      </div>
      {#if s.multiplayerOverridden}
        <div class="alert alert-info">
          <Icon name="lock" />
          <span>Vom Host festgelegt – diese Einstellung lässt sich hier nicht ändern.</span>
        </div>
      {/if}
      <Field label="Multiplayer-URL" id="st-mp" optional error={mpError}>
        <input
          id="st-mp"
          class="input"
          type="url"
          bind:value={form.multiplayerUrl}
          placeholder="https://mp.example.org"
          readonly={s.multiplayerOverridden}
        />
      </Field>
    </section>

    <div class="row-between" style:position="sticky" style:bottom="0" style:padding="12px 0" style:background="var(--bg)">
      <span></span>
      <div class="row">
        {#if dirty}<span class="small muted">Ungespeicherte Änderungen</span>{/if}
        <button type="button" class="btn" onclick={reset} disabled={!dirty || saving}>Verwerfen</button>
        <button
          type="submit"
          class="btn btn-primary"
          disabled={!dirty || saving || !!idError || !!homepageError || !!mpError || !form.name.trim()}
        >
          {#if saving}<span class="spinner"></span>{/if}
          Speichern
        </button>
      </div>
    </div>
  </form>
{/if}
