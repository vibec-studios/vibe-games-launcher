<script lang="ts">
  import { untrack } from "svelte";
  import Field from "./Field.svelte";
  import Switch from "./Switch.svelte";
  import { api, errorMessage, type Retention, type RetentionPreview } from "../lib/api";
  import { formatBytes, plural } from "../lib/format";
  import { confirmDialog } from "../lib/confirm.svelte";
  import { toast } from "../lib/toast.svelte";

  let {
    retention,
    intervalMinutes,
    graceHours,
    onsaved,
  }: {
    retention: Retention;
    intervalMinutes: number;
    graceHours: number;
    /** `clean`: gleich bereinigen */
    onsaved: (saved: Retention, clean: boolean) => Promise<void>;
  } = $props();

  let enabled = $state(untrack(() => retention.enabled));
  let keep = $state<number | null>(untrack(() => retention.keepVersions));
  let saving = $state(false);
  let preview = $state<RetentionPreview | null>(null);
  let previewError = $state<string | null>(null);

  const valid = $derived(keep !== null && Number.isInteger(keep) && keep >= 1 && keep <= 100);
  const dirty = $derived(enabled !== retention.enabled || (enabled && keep !== retention.keepVersions));

  $effect(() => {
    void retention; // nach dem Speichern und Aktualisieren neu berechnen
    preview = null;
    previewError = null;
    if (!enabled || !valid || keep === null) return;
    const n = keep;
    let stale = false;
    const timer = setTimeout(async () => {
      try {
        const p = await api.storage.retentionPreview(n);
        if (!stale) preview = p;
      } catch (err) {
        if (!stale) previewError = errorMessage(err);
      }
    }, 250);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  /** Versionen je Spiel */
  const games = $derived.by(() => {
    const out: Record<string, { id: string; title: string; versions: string[] }> = {};
    for (const b of preview?.builds ?? []) {
      const g = (out[b.gameId] ??= { id: b.gameId, title: b.title, versions: [] });
      if (!g.versions.includes(b.version)) g.versions.push(b.version);
    }
    return Object.values(out);
  });
  const count = $derived(games.reduce((n, g) => n + g.versions.length, 0));

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (enabled && (!valid || !preview)) return;
    const body: Retention = { enabled, keepVersions: valid && keep !== null ? keep : retention.keepVersions };
    const clean = enabled && count > 0;
    if (clean) {
      const ok = await confirmDialog({
        title: "Alte Versionen löschen?",
        message: `Die Dateien von ${plural(count, "alten Version", "alten Versionen")} werden jetzt endgültig gelöscht (${games
          .map((g) => `${g.title}: ${g.versions.join(", ")}`)
          .join(" · ")}). Künftig passiert das automatisch.`,
        confirmLabel: "Einschalten und löschen",
        danger: true,
      });
      if (!ok) return;
    }
    saving = true;
    try {
      const saved = await api.storage.setRetention(body);
      toast.success(saved.enabled ? "Alte Versionen werden automatisch bereinigt." : "Automatische Bereinigung alter Versionen ist aus.");
      await onsaved(saved, clean);
    } catch (err) {
      toast.error(err);
    } finally {
      saving = false;
    }
  }
</script>

<form class="card stack" onsubmit={save} data-testid="retention">
  <h3 class="section-title">Alte Versionen</h3>
  <Switch
    bind:checked={enabled}
    label="Automatisch löschen"
    description="Entfernt die Dateien alter Versionen. Eintrag und Update-Log bleiben im Dashboard."
    disabled={saving}
  />
  {#if enabled}
    <Field
      label="Neueste Versionen behalten"
      id="keep-versions"
      hint="Je Spiel, Kanal und Plattform."
      error={valid ? null : "Bitte eine Zahl von 1 bis 100 angeben."}
    >
      <input id="keep-versions" class="input" type="number" min="1" max="100" step="1" bind:value={keep} disabled={saving} />
    </Field>
    {#if previewError}
      <p class="field-error">{previewError}</p>
    {:else if preview && count === 0}
      <p class="small muted">Im Moment gibt es nichts zu löschen.</p>
    {:else if preview}
      <div class="small stack-sm" data-testid="retention-preview">
        <span>Löscht jetzt <strong>{plural(count, "Version", "Versionen")}</strong> und gibt etwa <strong>{formatBytes(preview.bytes)}</strong> frei:</span>
        {#each games as g (g.id)}
          <span class="muted" style:overflow-wrap="anywhere">{g.title}: {g.versions.join(", ")}</span>
        {/each}
      </div>
    {:else if valid}
      <p class="small muted">Wird berechnet …</p>
    {/if}
    <p class="small muted">
      Die aktuelle Version und Entwürfe bleiben immer erhalten. Ein neues Update verdrängt alte Versionen erst nach {graceHours} Stunden.
      {#if intervalMinutes === 0}
        Die regelmäßige Bereinigung ist auf diesem Server ausgeschaltet, gelöscht wird nur über „Speicher bereinigen“.
      {/if}
    </p>
  {/if}
  {#if dirty}
    <button type="submit" class="btn btn-primary" disabled={saving || (enabled && (!valid || !preview))}>
      {#if saving}<span class="spinner"></span>{/if}
      Speichern
    </button>
  {/if}
</form>
