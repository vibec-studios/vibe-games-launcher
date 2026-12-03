<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import DateTime from "../components/DateTime.svelte";
  import Dialog from "../components/Dialog.svelte";
  import Field from "../components/Field.svelte";
  import CopyButton from "../components/CopyButton.svelte";
  import { api, errorMessage, type AccessKey } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { endOfDayIso } from "../lib/format";
  import { session } from "../lib/session.svelte";
  import { confirmDialog } from "../lib/confirm.svelte";
  import { toast } from "../lib/toast.svelte";

  const keys = new Resource(async () => (await api.accessKeys.list()).items);

  let createOpen = $state(false);
  let name = $state("");
  let expires = $state("");
  let creating = $state(false);
  let createError = $state<string | null>(null);
  let created = $state<{ key: string; accessKey: AccessKey } | null>(null);

  const today = new Date().toISOString().slice(0, 10);

  function openCreate() {
    name = "";
    expires = "";
    createError = null;
    created = null;
    createOpen = true;
  }

  async function create(e: SubmitEvent) {
    e.preventDefault();
    if (!name.trim()) return;
    creating = true;
    createError = null;
    try {
      created = await api.accessKeys.create(name.trim(), endOfDayIso(expires));
      keys.data = [created.accessKey, ...(keys.data ?? [])];
    } catch (err) {
      createError = errorMessage(err);
    } finally {
      creating = false;
    }
  }

  function status(k: AccessKey): { label: string; cls: string } {
    if (k.revokedAt) return { label: "Widerrufen", cls: "badge-danger" };
    if (k.expiresAt && new Date(k.expiresAt).getTime() < Date.now()) return { label: "Abgelaufen", cls: "badge-warning" };
    if (k.active) return { label: "Aktiv", cls: "badge-success" };
    return { label: "Inaktiv", cls: "" };
  }

  async function revoke(k: AccessKey) {
    const ok = await confirmDialog({
      title: "Schlüssel widerrufen?",
      message: `Der Schlüssel „${k.name}“ funktioniert danach nicht mehr. Launcher, die ihn verwenden, verlieren den Zugriff.`,
      confirmLabel: "Widerrufen",
      danger: true,
    });
    if (!ok) return;
    try {
      const updated = await api.accessKeys.revoke(k.id);
      keys.data = (keys.data ?? []).map((x) => (x.id === k.id ? updated : x));
      toast.success("Schlüssel widerrufen.");
    } catch (err) {
      toast.error(err);
    }
  }

  async function remove(k: AccessKey) {
    const ok = await confirmDialog({
      title: "Schlüssel löschen?",
      message: `„${k.name}“ wird endgültig gelöscht${k.revokedAt ? "" : " und funktioniert sofort nicht mehr"}.`,
      confirmLabel: "Löschen",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.accessKeys.remove(k.id);
      keys.data = (keys.data ?? []).filter((x) => x.id !== k.id);
      toast.success("Schlüssel gelöscht.");
    } catch (err) {
      toast.error(err);
    }
  }
</script>

<div class="page-header">
  <div>
    <h1>Zugangsschlüssel</h1>
    <p>
      Schlüssel, mit denen Launcher auf geschützte Inhalte zugreifen
      {#if session.meta?.auth?.required}(Schutz: <code>{session.meta.auth.required}</code>){/if}.
    </p>
  </div>
  <div class="actions">
    <button type="button" class="btn btn-primary" onclick={openCreate}><Icon name="plus" /> Neuer Schlüssel</button>
  </div>
</div>

<section class="card-flush">
  {#if keys.loading && !keys.data}
    <Loading />
  {:else if keys.error && !keys.data}
    <div style:padding="16px"><ErrorBox error={keys.error} onretry={() => keys.load()} /></div>
  {:else if !keys.data?.length}
    <EmptyState icon="key" title="Noch keine Schlüssel" text="Lege für jede Person oder Gruppe einen eigenen Schlüssel an – so kannst du ihn einzeln widerrufen.">
      {#snippet actions()}
        <button type="button" class="btn btn-primary" onclick={openCreate}><Icon name="plus" /> Neuer Schlüssel</button>
      {/snippet}
    </EmptyState>
  {:else}
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Name</th>
            <th>Status</th>
            <th>Erstellt</th>
            <th>Zuletzt benutzt</th>
            <th>Läuft ab</th>
            <th class="actions-cell"><span class="visually-hidden">Aktionen</span></th>
          </tr>
        </thead>
        <tbody>
          {#each keys.data as k (k.id)}
            {@const st = status(k)}
            <tr>
              <td>
                <strong>{k.name}</strong>
                <div class="xsmall faint mono">{k.prefix}…</div>
              </td>
              <td><span class="badge {st.cls}"><span class="dot"></span>{st.label}</span></td>
              <td class="small"><DateTime value={k.createdAt} dateOnly /></td>
              <td class="small"><DateTime value={k.lastUsedAt} relative empty="noch nie" /></td>
              <td class="small"><DateTime value={k.expiresAt} dateOnly empty="nie" /></td>
              <td class="actions-cell">
                <div class="row">
                  {#if !k.revokedAt}
                    <button type="button" class="btn btn-sm" onclick={() => revoke(k)}>Widerrufen</button>
                  {/if}
                  <button type="button" class="btn btn-sm btn-danger-ghost btn-icon" onclick={() => remove(k)} aria-label="Löschen" title="Löschen">
                    <Icon name="trash" size={14} />
                  </button>
                </div>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>

<Dialog bind:open={createOpen} title={created ? "Schlüssel erstellt" : "Neuer Zugangsschlüssel"}>
  {#if created}
    <div class="stack">
      <div class="alert alert-warning">
        <Icon name="alert" />
        <span>
          <strong>Jetzt kopieren!</strong> Der Schlüssel wird nur dieses eine Mal angezeigt. Gespeichert wird lediglich
          eine Prüfsumme.
        </span>
      </div>
      <div class="secret-box">
        <code>{created.key}</code>
        <CopyButton text={created.key} label="Schlüssel kopieren" />
      </div>
      <p class="small muted">
        Im Launcher unter dieser Source eingeben. Er wird als <code>Authorization: Bearer …</code> gesendet.
      </p>
    </div>
  {:else}
    <form id="create-key" class="stack" onsubmit={create}>
      {#if createError}
        <div class="alert alert-danger"><Icon name="alert" /><span>{createError}</span></div>
      {/if}
      <Field label="Name" id="ak-name" hint="Wofür oder für wen ist der Schlüssel? Z. B. „Testgruppe Berlin“.">
        <!-- svelte-ignore a11y_autofocus -->
        <input id="ak-name" class="input" bind:value={name} required maxlength="100" autofocus />
      </Field>
      <Field label="Läuft ab am" id="ak-exp" optional hint="Leer lassen für unbegrenzt gültig.">
        <input id="ak-exp" class="input" type="date" min={today} bind:value={expires} />
      </Field>
    </form>
  {/if}
  {#snippet footer()}
    {#if created}
      <button type="button" class="btn btn-primary" onclick={() => (createOpen = false)}>Ich habe den Schlüssel gesichert</button>
    {:else}
      <button type="button" class="btn" onclick={() => (createOpen = false)}>Abbrechen</button>
      <button type="submit" form="create-key" class="btn btn-primary" disabled={creating || !name.trim()}>
        {#if creating}<span class="spinner"></span>{/if}
        Erstellen
      </button>
    {/if}
  {/snippet}
</Dialog>
