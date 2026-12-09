<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import ProgramDialog from "../components/earlyaccess/ProgramDialog.svelte";
  import { api, type EarlyAccessProgram } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { formatNumber } from "../lib/format";
  import { href, router } from "../lib/router.svelte";
  import { earlyAccess } from "../lib/earlyAccess.svelte";
  import { toast } from "../lib/toast.svelte";

  const programs = new Resource(async () => {
    const res = await api.earlyAccess.list();
    earlyAccess.pending = res.pending;
    return res.programs;
  });

  let createOpen = $state(false);

  function activeInvites(p: EarlyAccessProgram): number {
    return p.invites.filter((i) => i.active).length;
  }

  async function created(p: EarlyAccessProgram) {
    toast.success(`„${p.name}“ wurde erstellt.`);
    await router.navigate(`/early-access/${p.id}`);
  }
</script>

<div class="page-header">
  <div>
    <h1>Early Access</h1>
    <p>Spiele vorab für ausgewählte Leute freigeben – per Einladungslink und mit deiner Freigabe.</p>
  </div>
  <div class="actions">
    <button type="button" class="btn btn-primary" onclick={() => (createOpen = true)}><Icon name="plus" /> Programm erstellen</button>
  </div>
</div>

<section class="card-flush">
  {#if programs.loading && !programs.data}
    <Loading />
  {:else if programs.error && !programs.data}
    <div style:padding="16px"><ErrorBox error={programs.error} onretry={() => programs.load()} /></div>
  {:else if !programs.data?.length}
    <EmptyState
      icon="ticket"
      title="Noch keine Programme"
      text="Ein Programm fasst Spiele zusammen, die nur freigeschaltete Mitglieder sehen. Mitglieder kommen über Einladungslinks dazu."
    >
      {#snippet actions()}
        <button type="button" class="btn btn-primary" onclick={() => (createOpen = true)}><Icon name="plus" /> Programm erstellen</button>
      {/snippet}
    </EmptyState>
  {:else}
    <ul class="list">
      {#each programs.data as p (p.id)}
        {@const invites = activeInvites(p)}
        <li>
          <a class="ea-row" href={href(`/early-access/${p.id}`)}>
            <div class="stack-sm grow" style:min-width="0">
              <div class="row">
                <strong>{p.name}</strong>
                {#if p.counts.pending > 0}
                  <span class="badge badge-warning"><span class="dot"></span>{formatNumber(p.counts.pending)} offen</span>
                {/if}
              </div>
              {#if p.description}<div class="small muted truncate">{p.description}</div>{/if}
              <div class="small muted">
                {#if p.games.length}
                  {p.games.map((g) => g.title).join(", ")}
                {:else}
                  <span class="warning-text">Keine Spiele</span>
                {/if}
              </div>
            </div>
            <div class="row small muted ea-counts">
              <span title="Freigeschaltete Mitglieder"><Icon name="users" size={14} /> {formatNumber(p.counts.approved)} freigeschaltet</span>
              <span title="Aktive Einladungslinks"><Icon name="link" size={14} /> {invites === 1 ? "1 aktiver Link" : `${formatNumber(invites)} aktive Links`}</span>
              <Icon name="chevron-right" size={16} />
            </div>
          </a>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<ProgramDialog bind:open={createOpen} onsaved={created} />

<style>
  .list > li {
    padding: 0;
  }

  .ea-row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-5);
    color: inherit;
    text-decoration: none;
  }

  .ea-row:hover {
    background: var(--bg-subtle);
    text-decoration: none;
  }

  .ea-counts {
    flex: none;
    gap: var(--space-4);
  }

  .ea-counts span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .warning-text {
    color: var(--warning);
  }

  @media (max-width: 700px) {
    .ea-row {
      flex-direction: column;
      align-items: stretch;
    }
  }
</style>
