<script lang="ts">
  // Konto (auth.mode = account) bzw. Zugangsschlüssel (auth.mode = key) einer Source.
  import Icon from "../../components/Icon.svelte";
  import { api, errorMessage, type SourceInfo } from "../../lib/api";
  import { app } from "../../lib/state.svelte";

  let { source }: { source: SourceInfo } = $props();

  let mode = $state<"login" | "register">("login");
  let login = $state("");
  let email = $state("");
  let username = $state("");
  let password = $state("");
  let error = $state<string | null>(null);
  let busy = $state(false);
  let showPw = $state(false);
  let current = $state("");
  let next = $state("");
  let pwError = $state<string | null>(null);
  let key = $state("");

  async function submit(e: Event) {
    e.preventDefault();
    error = null;
    busy = true;
    try {
      if (mode === "login") {
        const u = await api.login(source.key, login, password);
        app.toast("success", `Angemeldet als ${u.username}`);
      } else {
        const u = await api.register(source.key, email, username, password);
        app.toast("success", `Konto „${u.username}“ wurde erstellt`);
      }
      password = "";
      await app.loadSources();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }

  async function changePassword(e: Event) {
    e.preventDefault();
    pwError = null;
    busy = true;
    try {
      await api.changePassword(source.key, current, next);
      app.toast("success", "Passwort geändert – andere Geräte wurden abgemeldet");
      current = next = "";
      showPw = false;
    } catch (err) {
      pwError = errorMessage(err);
    } finally {
      busy = false;
    }
  }

  async function saveKey(e: Event) {
    e.preventDefault();
    error = null;
    busy = true;
    try {
      await api.setAccessKey(source.key, key);
      key = "";
      app.toast("success", "Zugangsschlüssel gespeichert");
      await app.loadSources();
    } catch (err) {
      error = errorMessage(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="panel card" data-testid="account-panel" data-source-url={source.url} data-auth-mode={source.auth.mode}>
  <div class="head">
    <div>
      <div class="name">{source.name}</div>
      <div class="faint url">{source.url}</div>
    </div>
    {#if source.auth.mode === "account" && source.account}
      <span class="chip accent">Angemeldet</span>
    {:else if source.auth.mode === "key" && source.hasKey}
      <span class="chip accent">Schlüssel gespeichert</span>
    {:else if source.auth.required !== "none"}
      <span class="chip warning">Anmeldung nötig</span>
    {/if}
  </div>

  {#if source.auth.mode === "account"}
    {#if source.account}
      <div class="user" data-testid="account-user">
        <span class="avatar"><Icon name="user" size={16} /></span>
        <div>
          <div class="uname" data-testid="account-username">{source.account.username}</div>
          <div class="faint">{source.account.email}</div>
        </div>
        <div class="user-actions">
          <button class="btn quiet" type="button" onclick={() => (showPw = !showPw)} data-testid="password-toggle">Passwort ändern</button>
          <button class="btn" type="button" onclick={() => app.run(async () => { await api.logout(source.key); mode = "login"; error = null; }, "Abgemeldet")} data-testid="account-logout">
            <Icon name="logout" size={15} /> Abmelden
          </button>
        </div>
      </div>
      {#if showPw}
        <form class="form" onsubmit={changePassword} data-testid="password-form">
          <label class="field"><span>Aktuelles Passwort</span>
            <input class="input" type="password" bind:value={current} autocomplete="current-password" required data-testid="password-current" />
          </label>
          <label class="field"><span>Neues Passwort</span>
            <input class="input" type="password" bind:value={next} autocomplete="new-password" minlength="10" required data-testid="password-new" />
          </label>
          {#if pwError}<p class="error-text" data-testid="password-error">{pwError}</p>{/if}
          <div class="row">
            <button class="btn primary" type="submit" disabled={busy} data-testid="password-submit">Passwort ändern</button>
          </div>
        </form>
      {/if}
    {:else}
      {#if source.auth.registration}
        <div class="switch" role="tablist">
          <button type="button" role="tab" aria-selected={mode === "login"} class:active={mode === "login"} onclick={() => ((mode = "login"), (error = null))} data-testid="auth-tab-login">Anmelden</button>
          <button type="button" role="tab" aria-selected={mode === "register"} class:active={mode === "register"} onclick={() => ((mode = "register"), (error = null))} data-testid="auth-tab-register">Registrieren</button>
        </div>
      {/if}
      {#if mode === "login"}
        <form class="form" onsubmit={submit} data-testid="login-form">
          <label class="field"><span>E-Mail oder Nutzername</span>
            <input class="input" type="text" bind:value={login} autocomplete="username" required spellcheck="false" data-testid="login-identifier" />
          </label>
          <label class="field"><span>Passwort</span>
            <input class="input" type="password" bind:value={password} autocomplete="current-password" required data-testid="login-password" />
          </label>
          {#if error}<p class="error-text" data-testid="login-error">{error}</p>{/if}
          <div class="row">
            <button class="btn primary" type="submit" disabled={busy} data-testid="login-submit">{busy ? "Anmelden …" : "Anmelden"}</button>
            {#if source.auth.accountUrl}
              <button class="btn quiet" type="button" onclick={() => api.openExternal(source.auth.accountUrl!)}>Passwort vergessen?</button>
            {/if}
          </div>
        </form>
      {:else}
        <form class="form" onsubmit={submit} data-testid="register-form">
          <label class="field"><span>E-Mail</span>
            <input class="input" type="email" bind:value={email} autocomplete="email" required data-testid="register-email" />
          </label>
          <label class="field"><span>Nutzername</span>
            <input class="input" type="text" bind:value={username} autocomplete="username" minlength="3" maxlength="24" required spellcheck="false" data-testid="register-username" />
            <small class="faint">3–24 Zeichen: Buchstaben, Ziffern, _ . -</small>
          </label>
          <label class="field"><span>Passwort</span>
            <input class="input" type="password" bind:value={password} autocomplete="new-password" minlength="10" required data-testid="register-password" />
            <small class="faint">Mindestens 10 Zeichen</small>
          </label>
          {#if error}<p class="error-text" data-testid="register-error">{error}</p>{/if}
          <div class="row">
            <button class="btn primary" type="submit" disabled={busy} data-testid="register-submit">{busy ? "Konto wird erstellt …" : "Konto erstellen"}</button>
          </div>
        </form>
      {/if}
    {/if}
  {:else if source.auth.mode === "key"}
    <form class="form" onsubmit={saveKey} data-testid="access-key-form">
      <label class="field"><span>{source.hasKey ? "Neuen Zugangsschlüssel eingeben" : "Zugangsschlüssel"}</span>
        <input class="input" type="password" bind:value={key} autocomplete="off" required spellcheck="false" data-testid="access-key-input" />
      </label>
      {#if error}<p class="error-text" data-testid="access-key-error">{error}</p>{/if}
      <div class="row">
        <button class="btn primary" type="submit" disabled={busy || !key.trim()} data-testid="access-key-save">
          <Icon name="key" size={15} /> Speichern
        </button>
        {#if source.hasKey}
          <button class="btn quiet danger" type="button" onclick={() => app.run(() => api.clearAccessKey(source.key), "Zugangsschlüssel entfernt")} data-testid="access-key-clear">Entfernen</button>
        {/if}
      </div>
    </form>
  {/if}
</div>

<style>
  .panel {
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
  }
  .name {
    font-weight: 600;
  }
  .url {
    font-size: 12.5px;
  }
  .user {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .avatar {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .uname {
    font-weight: 500;
  }
  .user .faint {
    font-size: 12.5px;
  }
  .user-actions {
    margin-left: auto;
    display: flex;
    gap: 6px;
  }
  .switch {
    display: inline-flex;
    gap: 4px;
    align-self: flex-start;
    padding: 3px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--bg-subtle);
  }
  .switch button {
    border: 0;
    background: none;
    height: 28px;
    padding: 0 12px;
    border-radius: 5px;
    color: var(--text-muted);
    font-weight: 500;
    cursor: pointer;
  }
  .switch button.active {
    background: var(--surface);
    color: var(--text);
    box-shadow: 0 0 0 1px var(--border);
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-width: 420px;
  }
  small {
    font-size: 12px;
  }
  .row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
</style>
