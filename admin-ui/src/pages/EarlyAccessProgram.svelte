<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import DateTime from "../components/DateTime.svelte";
  import CopyButton from "../components/CopyButton.svelte";
  import VisibilityBadge from "../components/VisibilityBadge.svelte";
  import ProgramDialog from "../components/earlyaccess/ProgramDialog.svelte";
  import InviteDialog from "../components/earlyaccess/InviteDialog.svelte";
  import {
    api,
    ApiError,
    type EarlyAccessInvite,
    type EarlyAccessMember,
    type EarlyAccessProgram,
    type MemberStatus,
    type Visibility,
  } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { formatNumber } from "../lib/format";
  import { href, router } from "../lib/router.svelte";
  import { session } from "../lib/session.svelte";
  import { confirmDialog } from "../lib/confirm.svelte";
  import { toast } from "../lib/toast.svelte";
  import { refreshEarlyAccessPending } from "../lib/earlyAccess.svelte";

  let { params }: { params: Record<string, string> } = $props();

  const programId = $derived(params.id);

  const program = new Resource(() => api.earlyAccess.get(programId));

  const FILTERS: { id: MemberStatus; label: string }[] = [
    { id: "pending", label: "Offen" },
    { id: "approved", label: "Freigeschaltet" },
    { id: "rejected", label: "Abgelehnt" },
  ];

  let filter = $state<MemberStatus>("pending");
  const members = new Resource(async () => (await api.earlyAccess.members(programId, filter)).members, false);

  $effect(() => {
    void filter;
    members.data = null;
    void members.load();
  });

  let editOpen = $state(false);
  let inviteOpen = $state(false);
  let busy = $state<string | null>(null);

  const usersEnabled = $derived(!!session.meta?.features.users);

  const GAME_WARNING: Partial<Record<Visibility, { title: string; text: string }>> = {
    public: { title: "Für alle sichtbar", text: "Auch Leute ohne Freischaltung sehen und laden dieses Spiel." },
    hidden: { title: "Versteckt", text: "Wer den direkten Link kennt, kommt auch ohne Freischaltung dran." },
    draft: { title: "Entwurf – noch nicht abrufbar", text: "Auch Mitglieder sehen das Spiel noch nicht." },
  };

  async function refresh() {
    await Promise.all([program.reload(), members.reload()]);
    void refreshEarlyAccessPending();
  }

  function setProgram(p: EarlyAccessProgram) {
    program.data = p;
    toast.success("Gespeichert.");
  }

  async function removeProgram(p: EarlyAccessProgram) {
    const ok = await confirmDialog({
      title: "Programm löschen?",
      message: `„${p.name}“ wird gelöscht. Alle Einladungslinks hören auf zu funktionieren und Mitglieder verlieren den Zugang. Die Spiele selbst bleiben erhalten.`,
      confirmLabel: "Löschen",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.earlyAccess.remove(p.id);
      toast.success(`„${p.name}“ wurde gelöscht.`);
      void refreshEarlyAccessPending();
      await router.navigate("/early-access");
    } catch (err) {
      toast.error(err);
    }
  }

  async function makeEarlyAccess(game: EarlyAccessProgram["games"][number]) {
    const ok = await confirmDialog({
      title: "Auf Early Access umstellen?",
      message:
        game.visibility === "draft"
          ? `„${game.title}“ wird dann für freigeschaltete Mitglieder abrufbar.`
          : `„${game.title}“ ist dann nur noch für freigeschaltete Mitglieder sichtbar. Alle anderen sehen es nicht mehr.`,
      confirmLabel: "Umstellen",
    });
    if (!ok) return;
    busy = "game:" + game.id;
    try {
      await api.games.update(game.id, { visibility: "early_access" });
      await program.reload();
      toast.success(`„${game.title}“ ist jetzt Early Access.`);
    } catch (err) {
      toast.error(err);
    } finally {
      busy = null;
    }
  }

  function inviteStatus(i: EarlyAccessInvite): { label: string; cls: string } {
    if (i.revokedAt) return { label: "Widerrufen", cls: "badge-danger" };
    if (i.expiresAt && new Date(i.expiresAt).getTime() < Date.now()) return { label: "Abgelaufen", cls: "badge-warning" };
    if (i.maxUses !== null && i.uses >= i.maxUses) return { label: "Aufgebraucht", cls: "badge-warning" };
    if (i.active) return { label: "Aktiv", cls: "badge-success" };
    return { label: "Inaktiv", cls: "" };
  }

  function inviteCreated() {
    void program.reload();
  }

  async function revokeInvite(i: EarlyAccessInvite) {
    const ok = await confirmDialog({
      title: "Link widerrufen?",
      message: `Der Link${i.label ? ` „${i.label}“` : ""} funktioniert danach nicht mehr. Wer schon Mitglied ist oder angefragt hat, bleibt es.`,
      confirmLabel: "Widerrufen",
      danger: true,
    });
    if (!ok) return;
    busy = "invite:" + i.id;
    try {
      await api.earlyAccess.revokeInvite(programId, i.id);
      await program.reload();
      toast.success("Link widerrufen.");
    } catch (err) {
      toast.error(err);
    } finally {
      busy = null;
    }
  }

  function memberName(m: EarlyAccessMember): string {
    return m.name ?? "Unbekannt";
  }

  async function decide(m: EarlyAccessMember, status: "approved" | "rejected") {
    busy = "member:" + m.principalId;
    try {
      await api.earlyAccess.decide(programId, m.principalId, status);
      toast.success(status === "approved" ? `${memberName(m)} ist freigeschaltet.` : `Anfrage von ${memberName(m)} abgelehnt.`);
      await refresh();
    } catch (err) {
      toast.error(err);
    } finally {
      busy = null;
    }
  }

  async function removeMember(m: EarlyAccessMember) {
    const ok = await confirmDialog({
      title: m.status === "approved" ? "Mitglied entfernen?" : "Anfrage entfernen?",
      message: `${memberName(m)} ${m.status === "approved" ? "verliert den Zugang zu den Spielen dieses Programms" : "wird aus der Liste entfernt"}. Über einen gültigen Einladungslink kann die Person erneut anfragen.`,
      confirmLabel: "Entfernen",
      danger: true,
    });
    if (!ok) return;
    busy = "member:" + m.principalId;
    try {
      await api.earlyAccess.removeMember(programId, m.principalId);
      toast.success(`${memberName(m)} wurde entfernt.`);
      await refresh();
    } catch (err) {
      toast.error(err);
    } finally {
      busy = null;
    }
  }
</script>

<nav class="breadcrumb" aria-label="Pfad">
  <a href={href("/early-access")}>Early Access</a>
  <Icon name="chevron-right" size={14} />
  <span>{program.data?.name ?? "Programm"}</span>
</nav>

{#if program.loading && !program.data}
  <Loading />
{:else if program.error && !program.data}
  {#if program.error instanceof ApiError && program.error.status === 404}
    <div class="alert alert-warning">
      <Icon name="alert" />
      <span>Dieses Programm gibt es nicht (mehr). <a href={href("/early-access")}>Zur Übersicht</a></span>
    </div>
  {:else}
    <ErrorBox error={program.error} onretry={() => program.load()} />
  {/if}
{:else if program.data}
  {@const p = program.data}
  <div class="page-header">
    <div style:min-width="0">
      <h1 class="truncate">{p.name}</h1>
      {#if p.description}<p style:white-space="pre-line">{p.description}</p>{/if}
    </div>
    <div class="actions">
      <button type="button" class="btn" onclick={() => (editOpen = true)}><Icon name="pencil" /> Bearbeiten</button>
      <button type="button" class="btn btn-danger-ghost" onclick={() => removeProgram(p)}><Icon name="trash" /> Löschen</button>
    </div>
  </div>

  <div class="stack-lg">
    <!-- Spiele -->
    <section class="card-flush">
      <div class="card-header">
        <div>
          <h3 class="section-title">Spiele</h3>
          <p>
            Vor anderen verborgen sind die Spiele nur, wenn ihre Sichtbarkeit auf „Early Access“ steht. Sonst gilt die normale
            Sichtbarkeit.
          </p>
        </div>
      </div>
      {#if p.games.length === 0}
        <p class="muted" style:padding="20px 24px" style:margin="0">
          Noch keine Spiele im Programm. <button type="button" class="link-btn" onclick={() => (editOpen = true)}>Spiele auswählen</button>
        </p>
      {:else}
        <ul class="list">
          {#each p.games as g (g.id)}
            {@const warning = GAME_WARNING[g.visibility]}
            <li class="stack-sm">
              <div class="row-between">
                <div class="row">
                  <a href={href(`/games/${g.id}`)}><strong>{g.title}</strong></a>
                  <VisibilityBadge visibility={g.visibility} />
                </div>
                {#if warning}
                  <button type="button" class="btn btn-sm" disabled={busy !== null} onclick={() => makeEarlyAccess(g)}>
                    {#if busy === "game:" + g.id}<span class="spinner"></span>{/if}
                    Auf Early Access stellen
                  </button>
                {/if}
              </div>
              {#if warning}
                <div class="row small" style:gap="6px" style:flex-wrap="nowrap" style:align-items="flex-start">
                  <span style:color="var(--warning)" style:flex="none" style:margin-top="2px"><Icon name="alert" size={14} /></span>
                  <span><strong>{warning.title}:</strong> <span class="muted">{warning.text}</span></span>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    <!-- Einladungslinks -->
    <section class="card-flush">
      <div class="card-header">
        <div>
          <h3 class="section-title">Einladungslinks</h3>
          <p>Wer einen Link öffnet, meldet sich an und fragt den Zugang an. Freischalten musst du danach selbst.</p>
        </div>
        <button type="button" class="btn btn-sm" onclick={() => (inviteOpen = true)}><Icon name="plus" size={14} /> Neuer Link</button>
      </div>
      {#if p.invites.length === 0}
        <p class="muted" style:padding="20px 24px" style:margin="0">Noch keine Links. Erstelle einen und schick ihn an die Leute, die mitmachen sollen.</p>
      {:else}
        <div class="table-wrap">
          <table class="table">
            <thead>
              <tr>
                <th>Link</th>
                <th>Genutzt</th>
                <th>Gültig bis</th>
                <th>Status</th>
                <th class="actions-cell"><span class="visually-hidden">Aktionen</span></th>
              </tr>
            </thead>
            <tbody>
              {#each p.invites as i (i.id)}
                {@const st = inviteStatus(i)}
                <tr>
                  <td style:max-width="420px">
                    {#if i.label}<strong>{i.label}</strong>{:else}<span class="muted">Ohne Bezeichnung</span>{/if}
                    <div class="row" style:gap="4px" style:flex-wrap="nowrap">
                      <span class="xsmall faint mono truncate" title={i.url}>{i.url}</span>
                      <CopyButton text={i.url} label="Link kopieren" />
                    </div>
                  </td>
                  <td class="small num nowrap">{formatNumber(i.uses)}{i.maxUses !== null ? ` / ${formatNumber(i.maxUses)}` : ""}</td>
                  <td class="small"><DateTime value={i.expiresAt} dateOnly empty="unbegrenzt" /></td>
                  <td><span class="badge {st.cls}"><span class="dot"></span>{st.label}</span></td>
                  <td class="actions-cell">
                    {#if !i.revokedAt}
                      <button type="button" class="btn btn-sm" disabled={busy !== null} onclick={() => revokeInvite(i)}>
                        {#if busy === "invite:" + i.id}<span class="spinner"></span>{/if}
                        Widerrufen
                      </button>
                    {/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>

    <!-- Anfragen & Mitglieder -->
    <section class="card-flush">
      <div class="card-header">
        <div>
          <h3 class="section-title">Anfragen & Mitglieder</h3>
          <p>Freigeschaltete Mitglieder sehen die Spiele dieses Programms im Launcher.</p>
        </div>
        <div class="segmented" role="group" aria-label="Filter">
          {#each FILTERS as f (f.id)}
            <button type="button" aria-pressed={filter === f.id} onclick={() => (filter = f.id)}>
              {f.label} ({formatNumber(p.counts[f.id])})
            </button>
          {/each}
        </div>
      </div>
      {#if members.loading && !members.data}
        <Loading />
      {:else if members.error && !members.data}
        <div style:padding="16px"><ErrorBox error={members.error} onretry={() => members.load()} /></div>
      {:else if !members.data?.length}
        <EmptyState
          icon="users"
          title={filter === "pending" ? "Keine offenen Anfragen" : filter === "approved" ? "Noch niemand freigeschaltet" : "Keine abgelehnten Anfragen"}
          text={filter === "pending" ? "Neue Anfragen über die Einladungslinks erscheinen hier." : undefined}
        />
      {:else}
        <div class="table-wrap">
          <table class="table">
            <thead>
              <tr>
                <th>Person</th>
                <th>Nachricht</th>
                <th>Über Link</th>
                <th>Angefragt</th>
                {#if filter !== "pending"}<th>{filter === "approved" ? "Freigeschaltet" : "Abgelehnt"}</th>{/if}
                <th class="actions-cell"><span class="visually-hidden">Aktionen</span></th>
              </tr>
            </thead>
            <tbody>
              {#each members.data as m (m.principalId)}
                {@const working = busy === "member:" + m.principalId}
                <tr>
                  <td>
                    {#if usersEnabled}
                      <a href={href(`/users/${m.principalId}`)}><strong>{memberName(m)}</strong></a>
                    {:else}
                      <strong>{memberName(m)}</strong>
                    {/if}
                    {#if !m.name}<div class="xsmall faint mono">{m.principalId}</div>{/if}
                  </td>
                  <td class="small" style:max-width="360px" style:white-space="pre-line" style:overflow-wrap="anywhere">
                    {#if m.message}{m.message}{:else}<span class="faint">–</span>{/if}
                  </td>
                  <td class="small">
                    {#if m.inviteLabel}{m.inviteLabel}{:else if m.inviteId}<span class="muted">Ohne Bezeichnung</span>{:else}<span class="faint">–</span>{/if}
                  </td>
                  <td class="small"><DateTime value={m.requestedAt} relative /></td>
                  {#if filter !== "pending"}
                    <td class="small">
                      <DateTime value={m.decidedAt} relative />
                      {#if m.decidedBy}<div class="xsmall faint">von {m.decidedBy}</div>{/if}
                    </td>
                  {/if}
                  <td class="actions-cell">
                    <div class="row">
                      {#if working}<span class="spinner"></span>{/if}
                      {#if m.status !== "approved"}
                        <button type="button" class="btn btn-sm btn-primary" disabled={busy !== null} onclick={() => decide(m, "approved")}>
                          <Icon name="check" size={14} /> Freischalten
                        </button>
                      {/if}
                      {#if m.status === "pending"}
                        <button type="button" class="btn btn-sm" disabled={busy !== null} onclick={() => decide(m, "rejected")}>Ablehnen</button>
                      {:else}
                        <button type="button" class="btn btn-sm btn-danger-ghost" disabled={busy !== null} onclick={() => removeMember(m)}>Entfernen</button>
                      {/if}
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>
  </div>

  <ProgramDialog bind:open={editOpen} program={p} onsaved={setProgram} />
  <InviteDialog bind:open={inviteOpen} programId={p.id} oncreated={inviteCreated} />
{/if}
