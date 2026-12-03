<script lang="ts">
  import Icon from "../../components/Icon.svelte";
  import MediaSlot from "../../components/MediaSlot.svelte";
  import EmptyState from "../../components/EmptyState.svelte";
  import { api, type Game, type GalleryItem, type GamePatch } from "../../lib/api";
  import { IMAGE_ACCEPT, validateImage } from "../../lib/media";
  import { formatBytes } from "../../lib/format";
  import { session } from "../../lib/session.svelte";
  import { confirmDialog } from "../../lib/confirm.svelte";
  import { toast } from "../../lib/toast.svelte";

  let { game, onupdated }: { game: Game; onupdated: (g: Game) => void } = $props();

  type SlotKey = "icon" | "banner" | "cover" | "logo";

  const SLOTS: { key: SlotKey; label: string; hint: string; aspect: "square" | "wide" | "tall" }[] = [
    { key: "icon", label: "Icon", hint: "Quadratisch, z. B. 512 × 512 px", aspect: "square" },
    { key: "logo", label: "Logo", hint: "Transparentes PNG, für die Detailseite", aspect: "wide" },
    { key: "banner", label: "Banner", hint: "Breit, z. B. 1920 × 620 px", aspect: "wide" },
    { key: "cover", label: "Cover", hint: "Kachelbild, z. B. 600 × 800 px (sonst wird das Banner genutzt)", aspect: "tall" },
  ];

  async function setSlot(key: SlotKey, mediaId: string | null) {
    const body: GamePatch = { [`${key}MediaId`]: mediaId };
    const updated = await api.games.update(game.id, body);
    onupdated(updated);
    toast.success(mediaId ? "Bild gespeichert." : "Bild entfernt.");
  }

  // ------------------------------------------------------------------ Galerie
  const gallery = $derived([...(game.gallery ?? [])].sort((a, b) => a.position - b.position));
  const maxBytes = $derived(session.meta?.limits.maxMediaBytes ?? 20 * 1024 * 1024);

  let uploading = $state<{ done: number; total: number } | null>(null);
  let over = $state(false);
  let picker: HTMLInputElement | undefined = $state();
  let captions = $state<Record<string, string>>({});
  let dragId = $state<string | null>(null);
  let dropId = $state<string | null>(null);

  function setGallery(items: GalleryItem[]) {
    onupdated({ ...game, gallery: items });
  }

  async function addFiles(files: File[]) {
    const valid: File[] = [];
    for (const f of files) {
      const problem = validateImage(f, maxBytes);
      if (problem) toast.error(problem);
      else valid.push(f);
    }
    if (!valid.length) return;
    uploading = { done: 0, total: valid.length };
    let items = [...gallery];
    for (const file of valid) {
      try {
        const media = await api.media.upload(file);
        const item = await api.games.galleryAdd(game.id, media.id, null);
        items = [...items, item];
        setGallery(items);
      } catch (err) {
        toast.error(err);
      }
      uploading = { done: uploading.done + 1, total: uploading.total };
    }
    uploading = null;
  }

  function onpick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const files = Array.from(input.files ?? []);
    input.value = "";
    void addFiles(files);
  }

  function ondropFiles(e: DragEvent) {
    e.preventDefault();
    over = false;
    if (dragId) return;
    const files = Array.from(e.dataTransfer?.files ?? []);
    if (files.length) void addFiles(files);
  }

  async function saveCaption(item: GalleryItem) {
    const value = captions[item.id];
    if (value === undefined) return;
    const caption = value.trim() || null;
    if (caption === (item.caption ?? null)) return;
    try {
      const updated = await api.games.galleryUpdate(game.id, item.id, caption);
      setGallery(gallery.map((g) => (g.id === item.id ? { ...g, ...updated } : g)));
      delete captions[item.id];
      toast.success("Bildunterschrift gespeichert.");
    } catch (err) {
      toast.error(err);
    }
  }

  async function reorder(next: GalleryItem[]) {
    const previous = gallery;
    setGallery(next.map((g, i) => ({ ...g, position: i })));
    try {
      const res = await api.games.galleryOrder(
        game.id,
        next.map((g) => g.id),
      );
      setGallery(res.items);
    } catch (err) {
      setGallery(previous);
      toast.error(err);
    }
  }

  function move(index: number, delta: number) {
    const target = index + delta;
    if (target < 0 || target >= gallery.length) return;
    const next = [...gallery];
    const [item] = next.splice(index, 1);
    next.splice(target, 0, item);
    void reorder(next);
  }

  function dropOn(targetId: string) {
    const from = gallery.findIndex((g) => g.id === dragId);
    const to = gallery.findIndex((g) => g.id === targetId);
    dragId = null;
    dropId = null;
    if (from < 0 || to < 0 || from === to) return;
    const next = [...gallery];
    const [item] = next.splice(from, 1);
    next.splice(to, 0, item);
    void reorder(next);
  }

  async function remove(item: GalleryItem) {
    const ok = await confirmDialog({
      title: "Bild entfernen?",
      message: "Das Bild wird aus der Galerie entfernt.",
      confirmLabel: "Entfernen",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.games.galleryRemove(game.id, item.id);
      setGallery(gallery.filter((g) => g.id !== item.id));
    } catch (err) {
      toast.error(err);
    }
  }
</script>

<div class="stack-lg">
  <section class="card stack">
    <div>
      <h3 class="section-title">Bilder</h3>
      <p class="small muted">PNG, JPEG, WebP oder GIF, höchstens {formatBytes(maxBytes)}. Änderungen werden sofort gespeichert.</p>
    </div>
    <div class="grid-4">
      {#each SLOTS as slot (slot.key)}
        <MediaSlot
          label={slot.label}
          hint={slot.hint}
          aspect={slot.aspect}
          media={game[slot.key]}
          onchange={(id) => setSlot(slot.key, id)}
        />
      {/each}
    </div>
  </section>

  <section class="card stack">
    <div class="row-between">
      <div>
        <h3 class="section-title">Galerie</h3>
        <p class="small muted">Screenshots für die Detailseite. Reihenfolge per Ziehen oder mit den Pfeilen ändern.</p>
      </div>
      <button type="button" class="btn" onclick={() => picker?.click()} disabled={!!uploading}>
        <Icon name="upload" /> Bilder hinzufügen
      </button>
      <input bind:this={picker} type="file" accept={IMAGE_ACCEPT} multiple hidden onchange={onpick} />
    </div>

    {#if uploading}
      <div class="alert alert-info">
        <span class="spinner"></span>
        <span>Lade Bilder hoch … {uploading.done} von {uploading.total}</span>
      </div>
    {/if}

    <div
      class="stack"
      role="list"
      ondragover={(e) => {
        if (!dragId) {
          e.preventDefault();
          over = true;
        }
      }}
      ondragleave={() => (over = false)}
      ondrop={ondropFiles}
    >
      {#if gallery.length === 0}
        <div class="drop-zone" class:over style:cursor="default">
          <EmptyState icon="image" title="Noch keine Bilder" text="Bilder hierher ziehen oder auswählen.">
            {#snippet actions()}
              <button type="button" class="btn" onclick={() => picker?.click()}><Icon name="upload" /> Bilder auswählen</button>
            {/snippet}
          </EmptyState>
        </div>
      {:else}
        {#each gallery as item, i (item.id)}
          <div
            role="listitem"
            class="row"
            class:dragging={dragId === item.id}
            style:flex-wrap="nowrap"
            style:align-items="flex-start"
            style:padding="12px"
            style:border="1px solid {dropId === item.id && dragId !== item.id ? 'var(--accent)' : 'var(--border)'}"
            style:border-radius="var(--radius)"
            ondragover={(e) => {
              if (dragId) {
                e.preventDefault();
                dropId = item.id;
              }
            }}
            ondrop={(e) => {
              if (dragId) {
                e.preventDefault();
                e.stopPropagation();
                dropOn(item.id);
              }
            }}
          >
            <span
              class="drag-handle btn btn-ghost btn-icon btn-sm"
              draggable="true"
              role="button"
              tabindex="-1"
              aria-label="Ziehen zum Sortieren"
              ondragstart={(e) => {
                dragId = item.id;
                e.dataTransfer?.setData("text/plain", item.id);
              }}
              ondragend={() => {
                dragId = null;
                dropId = null;
              }}
            >
              <Icon name="grip" />
            </span>
            <a href={item.media.url} target="_blank" rel="noopener noreferrer" style:flex="none">
              <img
                src={item.media.thumbnailUrl ?? item.media.url}
                alt={item.caption ?? "Galeriebild"}
                style:width="160px"
                style:aspect-ratio="16 / 9"
                style:object-fit="cover"
                style:border-radius="8px"
                style:border="1px solid var(--border)"
              />
            </a>
            <div class="stack-sm grow">
              <label class="visually-hidden" for="cap-{item.id}">Bildunterschrift</label>
              <input
                id="cap-{item.id}"
                class="input"
                placeholder="Bildunterschrift (optional)"
                value={captions[item.id] ?? item.caption ?? ""}
                oninput={(e) => (captions[item.id] = e.currentTarget.value)}
                onblur={() => saveCaption(item)}
                onkeydown={(e) => e.key === "Enter" && (e.preventDefault(), e.currentTarget.blur())}
                maxlength="300"
              />
              <span class="xsmall faint num">
                {item.media.width}×{item.media.height} · {formatBytes(item.media.size)} · {item.media.mime}
              </span>
            </div>
            <div class="row" style:flex-wrap="nowrap" style:gap="2px">
              <button type="button" class="btn btn-ghost btn-icon btn-sm" disabled={i === 0} onclick={() => move(i, -1)} aria-label="Nach oben">
                <Icon name="chevron-up" />
              </button>
              <button
                type="button"
                class="btn btn-ghost btn-icon btn-sm"
                disabled={i === gallery.length - 1}
                onclick={() => move(i, 1)}
                aria-label="Nach unten"
              >
                <Icon name="chevron-down" />
              </button>
              <button type="button" class="btn btn-danger-ghost btn-icon btn-sm" onclick={() => remove(item)} aria-label="Bild entfernen">
                <Icon name="trash" />
              </button>
            </div>
          </div>
        {/each}
      {/if}
    </div>
  </section>
</div>
