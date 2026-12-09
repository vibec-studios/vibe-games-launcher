<script lang="ts">
  import Dialog from "../Dialog.svelte";
  import Field from "../Field.svelte";
  import Icon from "../Icon.svelte";
  import CopyButton from "../CopyButton.svelte";
  import { api, errorMessage, type EarlyAccessInvite } from "../../lib/api";
  import { endOfDayIso } from "../../lib/format";

  let {
    open = $bindable(false),
    programId,
    oncreated,
  }: { open?: boolean; programId: string; oncreated: (invite: EarlyAccessInvite) => void } = $props();

  let label = $state("");
  let maxUses = $state<number | null>(null);
  let expires = $state("");
  let saving = $state(false);
  let error = $state<string | null>(null);
  let created = $state<EarlyAccessInvite | null>(null);

  const today = new Date().toISOString().slice(0, 10);

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      label = "";
      maxUses = null;
      expires = "";
      error = null;
      created = null;
    }
    wasOpen = open;
  });

  // Leeres Zahlenfeld liefert null (oder undefined).
  const maxUsesValue = $derived(typeof maxUses === "number" && !Number.isNaN(maxUses) ? maxUses : null);
  const maxUsesError = $derived(
    maxUsesValue !== null && (!Number.isInteger(maxUsesValue) || maxUsesValue < 1) ? "Bitte eine ganze Zahl ab 1 eingeben." : null,
  );

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (maxUsesError) return;
    saving = true;
    error = null;
    try {
      created = await api.earlyAccess.createInvite(programId, {
        label: label.trim() || null,
        maxUses: maxUsesValue,
        expiresAt: endOfDayIso(expires),
      });
      oncreated(created);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title={created ? "Einladungslink erstellt" : "Neuer Einladungslink"}>
  {#if created}
    <div class="stack">
      <p class="muted">Schick diesen Link an die Leute, die mitmachen sollen. Er bleibt in der Liste und lässt sich jederzeit kopieren.</p>
      <div class="secret-box">
        <code>{created.url}</code>
        <CopyButton text={created.url} label="Link kopieren" />
      </div>
    </div>
  {:else}
    <form id="ea-invite" class="stack" onsubmit={submit}>
      {#if error}
        <div class="alert alert-danger"><Icon name="alert" /><span>{error}</span></div>
      {/if}
      <Field label="Bezeichnung" id="ea-inv-label" optional hint="Nur für dich, z. B. „Discord“ oder „Freunde“.">
        <!-- svelte-ignore a11y_autofocus -->
        <input id="ea-inv-label" class="input" bind:value={label} maxlength="100" autofocus />
      </Field>
      <div class="form-grid">
        <Field label="Höchstens so oft nutzbar" id="ea-inv-max" optional hint="Leer lassen für unbegrenzt." error={maxUsesError}>
          <input
            id="ea-inv-max"
            class="input"
            type="number"
            min="1"
            step="1"
            inputmode="numeric"
            bind:value={maxUses}
            aria-invalid={!!maxUsesError}
          />
        </Field>
        <Field label="Gültig bis" id="ea-inv-exp" optional hint="Leer lassen für unbegrenzt gültig.">
          <input id="ea-inv-exp" class="input" type="date" min={today} bind:value={expires} />
        </Field>
      </div>
    </form>
  {/if}
  {#snippet footer()}
    {#if created}
      <button type="button" class="btn btn-primary" onclick={() => (open = false)}>Fertig</button>
    {:else}
      <button type="button" class="btn" onclick={() => (open = false)}>Abbrechen</button>
      <button type="submit" form="ea-invite" class="btn btn-primary" disabled={saving || !!maxUsesError}>
        {#if saving}<span class="spinner"></span>{/if}
        Erstellen
      </button>
    {/if}
  {/snippet}
</Dialog>
