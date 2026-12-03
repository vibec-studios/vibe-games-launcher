<script lang="ts">
  import Icon from "./Icon.svelte";
  import { api, type Media } from "../lib/api";
  import { IMAGE_ACCEPT, validateImage } from "../lib/media";
  import { formatBytes } from "../lib/format";
  import { session } from "../lib/session.svelte";
  import { toast } from "../lib/toast.svelte";

  let {
    label,
    hint,
    media,
    aspect = "wide",
    disabled = false,
    onchange,
  }: {
    label: string;
    hint?: string;
    media: Media | null;
    aspect?: "square" | "wide" | "tall";
    disabled?: boolean;
    /** Speichert die neue Medien-ID (oder `null` zum Entfernen). */
    onchange: (mediaId: string | null) => Promise<void>;
  } = $props();

  let busy = $state(false);
  let over = $state(false);
  let input: HTMLInputElement | undefined = $state();

  const maxBytes = $derived(session.meta?.limits.maxMediaBytes ?? 20 * 1024 * 1024);
  const ratio = $derived(aspect === "square" ? "1 / 1" : aspect === "tall" ? "3 / 4" : "16 / 9");

  async function upload(file: File) {
    const problem = validateImage(file, maxBytes);
    if (problem) {
      toast.error(problem);
      return;
    }
    busy = true;
    try {
      const m = await api.media.upload(file);
      await onchange(m.id);
    } catch (err) {
      toast.error(err);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    busy = true;
    try {
      await onchange(null);
    } catch (err) {
      toast.error(err);
    } finally {
      busy = false;
    }
  }

  function onpick(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    (e.currentTarget as HTMLInputElement).value = "";
    if (file) void upload(file);
  }

  function ondrop(e: DragEvent) {
    e.preventDefault();
    over = false;
    if (disabled || busy) return;
    const file = e.dataTransfer?.files?.[0];
    if (file) void upload(file);
  }
</script>

<div class="stack-sm">
  <div class="row-between">
    <span class="field-label">{label}</span>
    {#if media}
      <span class="xsmall faint num">{media.width}×{media.height} · {formatBytes(media.size)}</span>
    {/if}
  </div>
  <div
    class="drop-zone"
    class:over
    style:aspect-ratio={ratio}
    style:padding={media ? "0" : "12px"}
    style:overflow="hidden"
    role="button"
    tabindex={disabled ? -1 : 0}
    aria-label="{label} hochladen"
    aria-disabled={disabled}
    onclick={() => !disabled && !busy && input?.click()}
    onkeydown={(e) => (e.key === "Enter" || e.key === " ") && !disabled && !busy && (e.preventDefault(), input?.click())}
    ondragover={(e) => {
      e.preventDefault();
      over = true;
    }}
    ondragleave={() => (over = false)}
    {ondrop}
  >
    {#if busy}
      <span class="spinner"></span>
      <span class="small">Wird hochgeladen …</span>
    {:else if media}
      <img
        src={media.thumbnailUrl ?? media.url}
        alt={label}
        style:width="100%"
        style:height="100%"
        style:object-fit="contain"
      />
    {:else}
      <Icon name="image" size={22} />
      <span class="small">Bild wählen oder hierher ziehen</span>
      {#if hint}<span class="xsmall faint">{hint}</span>{/if}
    {/if}
    <input bind:this={input} type="file" accept={IMAGE_ACCEPT} onchange={onpick} {disabled} />
  </div>
  {#if media}
    <div class="row">
      <button type="button" class="btn btn-sm" onclick={() => input?.click()} disabled={disabled || busy}>
        <Icon name="upload" size={14} /> Ersetzen
      </button>
      <a class="btn btn-sm btn-ghost" href={media.url} target="_blank" rel="noopener noreferrer">
        <Icon name="external" size={14} /> Original
      </a>
      <button type="button" class="btn btn-sm btn-danger-ghost" onclick={remove} disabled={disabled || busy}>
        <Icon name="trash" size={14} /> Entfernen
      </button>
    </div>
  {/if}
</div>
