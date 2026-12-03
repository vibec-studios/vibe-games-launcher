<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import DateTime from "../components/DateTime.svelte";
  import Pagination from "../components/Pagination.svelte";
  import { api } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";

  const LIMIT = 50;
  let offset = $state(0);
  let expanded = $state<Record<string, boolean>>({});

  const audit = new Resource(() => api.audit(LIMIT, offset), false);

  $effect(() => {
    void offset;
    void audit.load(true);
  });

  function detailText(details: unknown): string {
    if (details === null || details === undefined || details === "") return "";
    if (typeof details === "string") return details;
    return JSON.stringify(details, null, 2);
  }

  function summary(details: unknown): string {
    if (details === null || details === undefined) return "";
    if (typeof details === "string") return details;
    if (typeof details === "object") {
      const entries = Object.entries(details as Record<string, unknown>);
      return entries
        .slice(0, 3)
        .map(([k, v]) => `${k}: ${typeof v === "object" ? JSON.stringify(v) : String(v)}`)
        .join(" · ");
    }
    return String(details);
  }
</script>

<div class="page-header">
  <div>
    <h1>Audit-Log</h1>
    <p>Alle Änderungen, die Admins vorgenommen haben.</p>
  </div>
  <div class="actions">
    <button type="button" class="btn" onclick={() => audit.load(true)}><Icon name="refresh" /> Aktualisieren</button>
  </div>
</div>

<section class="card-flush">
  {#if audit.loading && !audit.data}
    <Loading />
  {:else if audit.error && !audit.data}
    <div style:padding="16px"><ErrorBox error={audit.error} onretry={() => audit.load()} /></div>
  {:else if audit.data && audit.data.items.length === 0}
    <EmptyState icon="scroll" title="Noch keine Einträge" />
  {:else if audit.data}
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Zeit</th>
            <th>Admin</th>
            <th>Aktion</th>
            <th>Ziel</th>
            <th>Details</th>
            <th>IP</th>
          </tr>
        </thead>
        <tbody>
          {#each audit.data.items as e (e.id)}
            {@const text = detailText(e.details)}
            <tr>
              <td class="small nowrap"><DateTime value={e.at} /></td>
              <td>{e.adminUsername ?? (e.adminId !== null ? `#${e.adminId}` : "System")}</td>
              <td><code class="small">{e.action}</code></td>
              <td class="small">{e.target ?? "–"}</td>
              <td class="small" style:max-width="360px">
                {#if text}
                  {#if expanded[String(e.id)]}
                    <pre class="json">{text}</pre>
                    <button type="button" class="link-btn xsmall" onclick={() => (expanded[String(e.id)] = false)}>Weniger</button>
                  {:else}
                    <span class="truncate muted" style:display="block">{summary(e.details)}</span>
                    {#if text.length > 60 || text.includes("\n")}
                      <button type="button" class="link-btn xsmall" onclick={() => (expanded[String(e.id)] = true)}>Alle Details</button>
                    {/if}
                  {/if}
                {:else}
                  <span class="faint">–</span>
                {/if}
              </td>
              <td class="small mono muted nowrap">{e.ip ?? "–"}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <Pagination total={audit.data.total} limit={LIMIT} bind:offset />
  {/if}
</section>
