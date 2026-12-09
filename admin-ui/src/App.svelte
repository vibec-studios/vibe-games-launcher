<script lang="ts">
  import { onMount, type Component } from "svelte";
  import Layout from "./components/Layout.svelte";
  import ConfirmHost from "./components/ConfirmHost.svelte";
  import Toasts from "./components/Toasts.svelte";
  import Loading from "./components/Loading.svelte";
  import ErrorBox from "./components/ErrorBox.svelte";
  import Icon from "./components/Icon.svelte";
  import Login from "./pages/Login.svelte";
  import Overview from "./pages/Overview.svelte";
  import Games from "./pages/Games.svelte";
  import GameEdit from "./pages/game/GameEdit.svelte";
  import GithubPage from "./pages/Github.svelte";
  import Storage from "./pages/Storage.svelte";
  import Jobs from "./pages/Jobs.svelte";
  import AccessKeys from "./pages/AccessKeys.svelte";
  import Users from "./pages/Users.svelte";
  import UserDetail from "./pages/UserDetail.svelte";
  import EarlyAccess from "./pages/EarlyAccess.svelte";
  import EarlyAccessProgram from "./pages/EarlyAccessProgram.svelte";
  import Settings from "./pages/Settings.svelte";
  import Account from "./pages/Account.svelte";
  import Audit from "./pages/Audit.svelte";
  import NotFound from "./pages/NotFound.svelte";
  import { router, match } from "./lib/router.svelte";
  import { session, boot } from "./lib/session.svelte";
  import type { Meta } from "./lib/api";

  type PageProps = { params: Record<string, string> };

  interface RouteDef {
    pattern: string;
    title: string;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    component: Component<any>;
    enabled?: (meta: Meta) => boolean;
  }

  const ROUTES: RouteDef[] = [
    { pattern: "/", title: "Übersicht", component: Overview },
    { pattern: "/games", title: "Spiele", component: Games },
    { pattern: "/games/:id/:tab?", title: "Spiel bearbeiten", component: GameEdit },
    { pattern: "/github", title: "GitHub", component: GithubPage },
    { pattern: "/storage", title: "Speicher", component: Storage },
    { pattern: "/jobs", title: "Jobs", component: Jobs },
    { pattern: "/access-keys", title: "Zugangsschlüssel", component: AccessKeys, enabled: (m) => m.features.accessKeys },
    { pattern: "/users", title: "Nutzer", component: Users, enabled: (m) => m.features.users },
    { pattern: "/users/:id", title: "Nutzer", component: UserDetail, enabled: (m) => m.features.users },
    { pattern: "/early-access", title: "Early Access", component: EarlyAccess },
    { pattern: "/early-access/:id", title: "Early Access", component: EarlyAccessProgram },
    { pattern: "/settings", title: "Source-Einstellungen", component: Settings },
    { pattern: "/account", title: "Konto & Admins", component: Account },
    { pattern: "/audit", title: "Audit-Log", component: Audit },
  ];

  const route = $derived.by(() => {
    for (const r of ROUTES) {
      const params = match(r.pattern, router.path);
      if (params && (!r.enabled || (session.meta && r.enabled(session.meta)))) return { def: r, params };
    }
    return { def: { pattern: "*", title: "Nicht gefunden", component: NotFound } as RouteDef, params: {} };
  });

  $effect(() => {
    const product = session.meta?.productName ?? "Verwaltung";
    const page = !session.admin ? "Anmelden" : route.def.title;
    document.title = `${page} · ${product}`;
  });

  onMount(() => {
    void boot();
  });
</script>

{#if !session.ready}
  <Loading label="Verbinde mit dem Server …" />
{:else if session.bootError}
  <div class="auth-page">
    <div class="auth-card stack">
      <div class="brand-mark"><Icon name="alert" size={20} /></div>
      <h2>Server nicht erreichbar</h2>
      <p class="muted">{session.bootError}</p>
      <button class="btn btn-primary" type="button" onclick={() => window.location.reload()}>Neu laden</button>
    </div>
  </div>
{:else if !session.admin}
  <Login />
{:else}
  {@const Page = route.def.component as Component<PageProps>}
  <Layout>
    {#key route.def.pattern + "|" + (route.params.id ?? "")}
      <!-- Ohne Grenze bliebe bei einem Anzeigefehler einfach der letzte Ladezustand stehen. -->
      <svelte:boundary onerror={(err) => console.error(err)}>
        <Page params={route.params} />
        {#snippet failed(error, reset)}
          <ErrorBox {error} onretry={reset} />
        {/snippet}
      </svelte:boundary>
    {/key}
  </Layout>
{/if}

<ConfirmHost />
<Toasts />
