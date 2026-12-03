<script lang="ts">
  import Dialog from "../Dialog.svelte";
  import Field from "../Field.svelte";
  import Icon from "../Icon.svelte";
  import Loading from "../Loading.svelte";
  import ErrorBox from "../ErrorBox.svelte";
  import PlatformSelect from "../PlatformSelect.svelte";
  import StringList from "../StringList.svelte";
  import PairList, { type Pair } from "../PairList.svelte";
  import { api, errorMessage, type Build } from "../../lib/api";
  import { formatBytes } from "../../lib/format";

  let {
    open = $bindable(false),
    buildId,
    onsaved,
  }: { open?: boolean; buildId: number | null; onsaved?: (b: Build) => void } = $props();

  let build = $state<Build | null>(null);
  let loadError = $state<unknown>(null);
  let loading = $state(false);

  let platform = $state("");
  let executable = $state("");
  let args = $state<string[]>([]);
  let workingDir = $state("");
  let env = $state<Pair[]>([]);
  let saving = $state(false);
  let error = $state<string | null>(null);

  async function load(id: number) {
    loading = true;
    loadError = null;
    build = null;
    try {
      const b = await api.builds.get(id);
      build = b;
      platform = b.platform;
      executable = b.launch.executable;
      args = [...b.launch.args];
      workingDir = b.launch.workingDir ?? "";
      env = Object.entries(b.launch.env).map(([key, value]) => ({ key, value }));
      error = null;
    } catch (err) {
      loadError = err;
    } finally {
      loading = false;
    }
  }

  let loadedFor: number | null = null;
  $effect(() => {
    if (open && buildId !== null && loadedFor !== buildId) {
      loadedFor = buildId;
      void load(buildId);
    }
    if (!open) loadedFor = null;
  });

  const LIKELY = /\.(exe|x86_64|x86|arm64|aarch64|sh|bat|cmd|command|appimage|jar)$/i;

  const candidates = $derived.by(() => {
    const files = build?.files ?? [];
    const score = (f: { path: string; executable: boolean }) =>
      (LIKELY.test(f.path) ? 0 : f.executable ? 1 : /\.app\//i.test(f.path) && /\/MacOS\//.test(f.path) ? 1 : 2) * 100 +
      f.path.split("/").length;
    return [...files].sort((a, b) => score(a) - score(b) || a.path.localeCompare(b.path));
  });

  const likelyCount = $derived(candidates.filter((f) => LIKELY.test(f.path) || f.executable).length);

  const directories = $derived.by(() => {
    const set = new Set<string>();
    for (const f of build?.files ?? []) {
      const parts = f.path.split("/");
      for (let i = 1; i < parts.length; i++) set.add(parts.slice(0, i).join("/"));
    }
    return [...set].sort();
  });

  const envError = $derived(
    env.some((p) => (p.key || p.value) && !/^[A-Za-z_][A-Za-z0-9_]*$/.test(p.key.trim()))
      ? "Variablennamen: Buchstaben, Ziffern und _ (nicht mit Ziffer beginnend)."
      : null,
  );

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (!build || !executable || envError) return;
    saving = true;
    error = null;
    try {
      const envObj: Record<string, string> = {};
      for (const p of env) if (p.key.trim()) envObj[p.key.trim()] = p.value;
      const saved = await api.builds.update(build.id, {
        ...(platform !== build.platform ? { platform } : {}),
        launch: {
          executable,
          args: args.filter((a) => a !== ""),
          workingDir: workingDir.trim() || null,
          env: envObj,
        },
      });
      onsaved?.(saved);
      open = false;
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title="Build bearbeiten" wide>
  {#if loading}
    <Loading />
  {:else if loadError}
    <ErrorBox error={loadError} onretry={() => buildId !== null && load(buildId)} />
  {:else if build}
    <form id="launch-form" class="stack" onsubmit={submit}>
      {#if error}
        <div class="alert alert-danger"><Icon name="alert" /><span>{error}</span></div>
      {/if}
      <p class="small muted">
        {build.fileCount} Dateien · {formatBytes(build.size)}{build.origin ? ` · Herkunft: ${build.origin}` : ""}
      </p>
      <Field label="Plattform" id="ld-platform">
        <PlatformSelect id="ld-platform" bind:value={platform} />
      </Field>
      <Field
        label="Startdatei"
        id="ld-exe"
        hint={likelyCount ? "Wahrscheinliche Startdateien stehen oben." : "Die Datei, die der Launcher beim Spielstart ausführt."}
      >
        <select id="ld-exe" class="select mono" bind:value={executable} required>
          {#if !executable}<option value="" disabled>Bitte wählen …</option>{/if}
          {#each candidates as f (f.path)}
            <option value={f.path}>{f.path}</option>
          {/each}
          {#if executable && !candidates.some((f) => f.path === executable)}
            <option value={executable}>{executable} (nicht im Build!)</option>
          {/if}
        </select>
      </Field>
      <Field label="Argumente" optional hint="Jedes Argument einzeln – es wird keine Shell verwendet.">
        <StringList bind:items={args} placeholder="--fullscreen" addLabel="Argument hinzufügen" mono />
      </Field>
      <Field label="Arbeitsverzeichnis" id="ld-wd" optional hint="Relativ zum Installationsordner; leer = Installationsordner.">
        <input id="ld-wd" class="input mono" bind:value={workingDir} list="ld-dirs" placeholder="." spellcheck="false" />
        <datalist id="ld-dirs">
          {#each directories as d (d)}<option value={d}></option>{/each}
        </datalist>
      </Field>
      <Field label="Umgebungsvariablen" optional error={envError}>
        <PairList bind:pairs={env} keyPlaceholder="NAME" valuePlaceholder="Wert" addLabel="Variable hinzufügen" mono />
      </Field>
    </form>
  {/if}
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => (open = false)}>Abbrechen</button>
    <button type="submit" form="launch-form" class="btn btn-primary" disabled={!build || saving || !executable || !!envError}>
      {#if saving}<span class="spinner"></span>{/if}
      Speichern
    </button>
  {/snippet}
</Dialog>
