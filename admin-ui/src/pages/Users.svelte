<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import DateTime from "../components/DateTime.svelte";
  import Pagination from "../components/Pagination.svelte";
  import { api } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { href, router } from "../lib/router.svelte";

  const LIMIT = 50;
  let offset = $state(0);
  let input = $state(router.query.get("q") ?? "");
  let q = $state(router.query.get("q") ?? "");
  let timer: ReturnType<typeof setTimeout> | undefined;

  const users = new Resource(() => api.users.list(q, LIMIT, offset), false);

  $effect(() => {
    void q;
    void offset;
    void users.load(true);
  });

  function oninput() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      offset = 0;
      q = input.trim();
    }, 300);
  }
</script>

<div class="page-header">
  <div>
    <h1>Nutzer</h1>
    <p>Konten von Spielerinnen und Spielern dieser Source.</p>
  </div>
</div>

<div class="stack">
  <div class="input-group" style:max-width="420px">
    <input
      class="input"
      type="search"
      placeholder="Nach Nutzername oder E-Mail suchen …"
      bind:value={input}
      {oninput}
      aria-label="Nutzer suchen"
    />
  </div>

  <section class="card-flush">
    {#if users.loading && !users.data}
      <Loading />
    {:else if users.error && !users.data}
      <div style:padding="16px"><ErrorBox error={users.error} onretry={() => users.load()} /></div>
    {:else if users.data && users.data.items.length === 0}
      <EmptyState icon="users" title={q ? "Keine Treffer" : "Noch keine Nutzer"} text={q ? `Niemand passt zu „${q}“.` : undefined} />
    {:else if users.data}
      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>Nutzer</th>
              <th>E-Mail</th>
              <th>Status</th>
              <th>Registriert</th>
              <th>Letzte Anmeldung</th>
            </tr>
          </thead>
          <tbody>
            {#each users.data.items as u (u.id)}
              <tr>
                <td><a href={href(`/users/${u.id}`)}><strong>{u.username}</strong></a></td>
                <td class="small">
                  {u.email}
                  {#if u.emailVerified}
                    <span title="E-Mail bestätigt" class="success-text"><Icon name="check" size={12} /></span>
                  {:else}
                    <span class="badge">unbestätigt</span>
                  {/if}
                </td>
                <td>
                  {#if u.disabled}
                    <span class="badge badge-danger"><span class="dot"></span>Gesperrt</span>
                  {:else}
                    <span class="badge badge-success"><span class="dot"></span>Aktiv</span>
                  {/if}
                </td>
                <td class="small"><DateTime value={u.createdAt} dateOnly /></td>
                <td class="small"><DateTime value={u.lastLoginAt} relative empty="noch nie" /></td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <Pagination total={users.data.total} limit={LIMIT} bind:offset />
    {/if}
  </section>
</div>
