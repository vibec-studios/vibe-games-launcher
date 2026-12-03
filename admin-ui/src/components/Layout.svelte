<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import { href, router } from "../lib/router.svelte";
  import { session, logout } from "../lib/session.svelte";
  import { theme, cycleTheme } from "../lib/theme.svelte";

  let { children }: { children: Snippet } = $props();

  let navOpen = $state(false);

  interface NavItem {
    path: string;
    label: string;
    icon: string;
  }

  const sections = $derived.by(() => {
    const meta = session.meta;
    const access: NavItem[] = [];
    if (meta?.features.accessKeys) access.push({ path: "/access-keys", label: "Zugangsschlüssel", icon: "key" });
    if (meta?.features.users) access.push({ path: "/users", label: "Nutzer", icon: "users" });
    return [
      {
        title: null,
        items: [
          { path: "/", label: "Übersicht", icon: "home" },
          { path: "/games", label: "Spiele", icon: "gamepad" },
          { path: "/github", label: "GitHub", icon: "github" },
          { path: "/jobs", label: "Jobs", icon: "activity" },
          { path: "/storage", label: "Speicher", icon: "database" },
        ],
      },
      ...(access.length ? [{ title: "Zugang", items: access }] : []),
      {
        title: "Verwaltung",
        items: [
          { path: "/settings", label: "Source-Einstellungen", icon: "settings" },
          { path: "/account", label: "Konto & Admins", icon: "user" },
          { path: "/audit", label: "Audit-Log", icon: "scroll" },
        ],
      },
    ] as { title: string | null; items: NavItem[] }[];
  });

  function isActive(path: string): boolean {
    if (path === "/") return router.path === "/";
    return router.path === path || router.path.startsWith(path + "/");
  }

  $effect(() => {
    void router.path;
    navOpen = false;
  });

  const themeLabel = $derived(
    theme.choice === "system" ? "Design: System" : theme.choice === "light" ? "Design: Hell" : "Design: Dunkel",
  );
  const themeIcon = $derived(theme.choice === "system" ? "monitor" : theme.choice === "light" ? "sun" : "moon");
</script>

<div class="shell" class:nav-open={navOpen}>
  <header class="topbar">
    <button type="button" class="btn btn-ghost btn-icon" onclick={() => (navOpen = true)} aria-label="Navigation öffnen">
      <Icon name="menu" size={18} />
    </button>
    <span class="truncate">{session.meta?.sourceName ?? session.meta?.productName}</span>
  </header>

  <button type="button" class="sidebar-backdrop" aria-label="Navigation schließen" onclick={() => (navOpen = false)}
  ></button>

  <aside class="sidebar" aria-label="Hauptnavigation">
    <div class="sidebar-brand">
      <div class="brand-mark"><Icon name="gamepad" size={17} /></div>
      <div class="brand-text">
        <strong>{session.meta?.sourceName || session.meta?.productName}</strong>
        <span>{session.meta?.productName} {session.meta?.version}</span>
      </div>
    </div>

    {#each sections as section, i (i)}
      {#if section.title}<div class="nav-section">{section.title}</div>{/if}
      <nav class="nav">
        {#each section.items as item (item.path)}
          <a href={href(item.path)} aria-current={isActive(item.path) ? "page" : undefined}>
            <Icon name={item.icon} size={17} />
            {item.label}
          </a>
        {/each}
      </nav>
    {/each}

    <div class="sidebar-footer nav">
      <div class="sidebar-user" title="Angemeldet als {session.admin?.username}">
        Angemeldet als <strong>{session.admin?.username}</strong>
      </div>
      <button type="button" onclick={cycleTheme} title="Zwischen System, Hell und Dunkel wechseln">
        <Icon name={themeIcon} size={17} />
        {themeLabel}
      </button>
      <button type="button" onclick={() => void logout()}>
        <Icon name="logout" size={17} />
        Abmelden
      </button>
    </div>
  </aside>

  <main class="main">
    <div class="content">
      {@render children()}
    </div>
  </main>
</div>
