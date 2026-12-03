<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import DateTime from "../components/DateTime.svelte";
  import { api, type User } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { href, router } from "../lib/router.svelte";
  import { confirmDialog } from "../lib/confirm.svelte";
  import { toast } from "../lib/toast.svelte";

  let { params }: { params: Record<string, string> } = $props();

  const userId = $derived(params.id);
  const user = new Resource(() => api.users.get(userId));
  let busy = $state(false);

  function merge(u: User) {
    if (user.data) user.data = { ...user.data, ...u };
  }

  async function toggleDisabled() {
    const u = user.data;
    if (!u) return;
    if (!u.disabled) {
      const ok = await confirmDialog({
        title: "Konto sperren?",
        message: `${u.username} kann sich danach nicht mehr anmelden und nichts mehr herunterladen.`,
        confirmLabel: "Sperren",
        danger: true,
      });
      if (!ok) return;
    }
    busy = true;
    try {
      merge(await api.users.update(u.id, { disabled: !u.disabled }));
      toast.success(u.disabled ? "Konto entsperrt." : "Konto gesperrt.");
    } catch (err) {
      toast.error(err);
    } finally {
      busy = false;
    }
  }

  async function verifyEmail() {
    const u = user.data;
    if (!u) return;
    busy = true;
    try {
      merge(await api.users.update(u.id, { emailVerified: true }));
      toast.success("E-Mail als bestätigt markiert.");
    } catch (err) {
      toast.error(err);
    } finally {
      busy = false;
    }
  }

  async function logoutAll() {
    const u = user.data;
    if (!u) return;
    const ok = await confirmDialog({
      title: "Alle Sitzungen beenden?",
      message: `${u.username} wird auf allen Geräten abgemeldet.`,
      confirmLabel: "Abmelden",
    });
    if (!ok) return;
    busy = true;
    try {
      await api.users.logoutAll(u.id);
      toast.success("Alle Sitzungen beendet.");
      await user.reload();
    } catch (err) {
      toast.error(err);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    const u = user.data;
    if (!u) return;
    const ok = await confirmDialog({
      title: "Konto löschen?",
      message: `Das Konto ${u.username} (${u.email}) wird endgültig gelöscht.`,
      confirmLabel: "Endgültig löschen",
      danger: true,
      requireText: u.username,
    });
    if (!ok) return;
    try {
      await api.users.remove(u.id);
      toast.success("Konto gelöscht.");
      await router.navigate("/users");
    } catch (err) {
      toast.error(err);
    }
  }
</script>

<nav class="breadcrumb" aria-label="Pfad">
  <a href={href("/users")}>Nutzer</a>
  <Icon name="chevron-right" size={14} />
  <span>{user.data?.username ?? userId}</span>
</nav>

{#if user.loading && !user.data}
  <Loading />
{:else if user.error && !user.data}
  <ErrorBox error={user.error} onretry={() => user.load()} />
{:else if user.data}
  {@const u = user.data}
  <div class="page-header">
    <div>
      <h1>{u.username}</h1>
      <p>{u.email}</p>
    </div>
    <div class="actions">
      <button type="button" class="btn" onclick={toggleDisabled} disabled={busy}>
        <Icon name="lock" />
        {u.disabled ? "Entsperren" : "Sperren"}
      </button>
      <button type="button" class="btn btn-danger-ghost" onclick={remove} disabled={busy}><Icon name="trash" /> Löschen</button>
    </div>
  </div>

  <div class="stack-lg">
    <section class="card stack">
      <dl class="kv">
        <dt>Status</dt>
        <dd>
          {#if u.disabled}
            <span class="badge badge-danger"><span class="dot"></span>Gesperrt</span>
          {:else}
            <span class="badge badge-success"><span class="dot"></span>Aktiv</span>
          {/if}
        </dd>
        <dt>E-Mail</dt>
        <dd class="row">
          {u.email}
          {#if u.emailVerified}
            <span class="badge badge-success">bestätigt</span>
          {:else}
            <span class="badge">unbestätigt</span>
            <button type="button" class="link-btn small" onclick={verifyEmail} disabled={busy}>Als bestätigt markieren</button>
          {/if}
        </dd>
        <dt>ID</dt>
        <dd><code class="small">{u.id}</code></dd>
        <dt>Registriert</dt>
        <dd><DateTime value={u.createdAt} /></dd>
        <dt>Letzte Anmeldung</dt>
        <dd><DateTime value={u.lastLoginAt} empty="noch nie" /></dd>
      </dl>
    </section>

    <section class="card-flush">
      <div class="card-header">
        <div>
          <h3 class="section-title">Sitzungen</h3>
          <p>Angemeldete Geräte</p>
        </div>
        <button type="button" class="btn btn-sm" onclick={logoutAll} disabled={busy || u.sessions.length === 0}>
          <Icon name="logout" size={14} /> Überall abmelden
        </button>
      </div>
      {#if u.sessions.length === 0}
        <p class="muted" style:padding="20px">Keine aktiven Sitzungen.</p>
      {:else}
        <div class="table-wrap">
          <table class="table">
            <thead>
              <tr><th>Gerät</th><th>Angemeldet</th><th>Zuletzt aktiv</th><th>IP</th></tr>
            </thead>
            <tbody>
              {#each u.sessions as s (s.id)}
                <tr>
                  <td>{s.device ?? "Unbekanntes Gerät"}</td>
                  <td class="small"><DateTime value={s.createdAt} /></td>
                  <td class="small"><DateTime value={s.lastUsedAt} relative /></td>
                  <td class="small mono muted">{s.ip ?? "–"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>
  </div>
{/if}
