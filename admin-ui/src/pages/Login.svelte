<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import { api, ApiError, errorMessage } from "../lib/api";
  import { session } from "../lib/session.svelte";
  import { router } from "../lib/router.svelte";

  let username = $state("");
  let password = $state("");
  let totp = $state("");
  let step = $state<"password" | "totp">("password");
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    error = null;
    busy = true;
    try {
      const res = await api.auth.login(username.trim(), password, step === "totp" ? totp.replace(/\s+/g, "") : undefined);
      session.admin = res.admin;
      const next = router.query.get("next");
      const target = next && next.startsWith("/") && !next.startsWith("//") && next !== "/login" ? next : "/";
      await router.navigate(target, { replace: true, force: true });
    } catch (err) {
      if (err instanceof ApiError && err.code === "totp_required") {
        step = "totp";
        totp = "";
      } else {
        error = errorMessage(err);
        if (err instanceof ApiError && err.code === "invalid_totp") totp = "";
      }
    } finally {
      busy = false;
    }
  }

  function back() {
    step = "password";
    totp = "";
    error = null;
  }
</script>

<div class="auth-page">
  <form class="auth-card stack" onsubmit={submit}>
    <div>
      <div class="brand-mark"><Icon name="gamepad" size={20} /></div>
      <h2>{session.meta?.productName ?? "Verwaltung"}</h2>
      <p class="muted" style:margin-top="4px">
        {#if step === "password"}
          Melde dich an, um {session.meta?.sourceName ? `„${session.meta.sourceName}“` : "die Source"} zu verwalten.
        {:else}
          Gib den 6-stelligen Code aus deiner Authenticator-App ein.
        {/if}
      </p>
    </div>

    {#if error}
      <div class="alert alert-danger" role="alert">
        <Icon name="alert" />
        <span>{error}</span>
      </div>
    {/if}

    {#if step === "password"}
      <div class="field">
        <label class="field-label" for="login-user">Benutzername</label>
        <!-- svelte-ignore a11y_autofocus -->
        <input id="login-user" class="input" bind:value={username} autocomplete="username" required autofocus />
      </div>
      <div class="field">
        <label class="field-label" for="login-pass">Passwort</label>
        <input
          id="login-pass"
          class="input"
          type="password"
          bind:value={password}
          autocomplete="current-password"
          required
        />
      </div>
    {:else}
      <div class="field">
        <label class="field-label" for="login-totp">Bestätigungscode</label>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          id="login-totp"
          class="input mono"
          bind:value={totp}
          inputmode="numeric"
          autocomplete="one-time-code"
          pattern={"[0-9 ]{6,8}"}
          maxlength="8"
          placeholder="123456"
          required
          autofocus
        />
      </div>
    {/if}

    <button class="btn btn-primary" type="submit" disabled={busy}>
      {#if busy}<span class="spinner"></span>{/if}
      {step === "password" ? "Anmelden" : "Bestätigen"}
    </button>
    {#if step === "totp"}
      <button type="button" class="btn btn-ghost" onclick={back}>Zurück</button>
    {/if}
  </form>
</div>
