<script lang="ts">
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import ErrorBox from "../components/ErrorBox.svelte";
  import DateTime from "../components/DateTime.svelte";
  import Dialog from "../components/Dialog.svelte";
  import Field from "../components/Field.svelte";
  import CopyButton from "../components/CopyButton.svelte";
  import { api, errorMessage, type Admin } from "../lib/api";
  import { Resource } from "../lib/resource.svelte";
  import { session } from "../lib/session.svelte";
  import { confirmDialog } from "../lib/confirm.svelte";
  import { toast } from "../lib/toast.svelte";

  const MIN_PASSWORD = 10;

  const admins = new Resource(async () => (await api.admins.list()).items);
  const me = $derived(session.admin);
  const totpAvailable = $derived(session.meta?.features.totp ?? false);

  // ------------------------------------------------------------ Passwort
  let currentPw = $state("");
  let newPw = $state("");
  let repeatPw = $state("");
  let pwBusy = $state(false);
  let pwError = $state<string | null>(null);

  const newPwError = $derived(
    newPw && newPw.length < MIN_PASSWORD
      ? `Mindestens ${MIN_PASSWORD} Zeichen.`
      : repeatPw && newPw !== repeatPw
        ? "Die Passwörter stimmen nicht überein."
        : null,
  );

  async function changePassword(e: SubmitEvent) {
    e.preventDefault();
    if (!currentPw || !newPw || newPwError || newPw !== repeatPw) return;
    pwBusy = true;
    pwError = null;
    try {
      await api.auth.changePassword(currentPw, newPw);
      currentPw = newPw = repeatPw = "";
      toast.success("Passwort geändert. Andere Sitzungen wurden beendet.");
    } catch (err) {
      pwError = errorMessage(err);
    } finally {
      pwBusy = false;
    }
  }

  // ---------------------------------------------------------------- 2FA
  let totpSetup = $state<{ secret: string; otpauthUrl: string; qrPng: string } | null>(null);
  let totpCode = $state("");
  let totpBusy = $state(false);
  let totpError = $state<string | null>(null);
  let disablePw = $state("");

  async function startTotp() {
    totpBusy = true;
    totpError = null;
    try {
      totpSetup = await api.auth.totpSetup();
      totpCode = "";
    } catch (err) {
      totpError = errorMessage(err);
    } finally {
      totpBusy = false;
    }
  }

  async function enableTotp(e: SubmitEvent) {
    e.preventDefault();
    totpBusy = true;
    totpError = null;
    try {
      const res = await api.auth.totpEnable(totpCode.replace(/\s+/g, ""));
      session.admin = res.admin;
      totpSetup = null;
      totpCode = "";
      toast.success("Zwei-Faktor-Anmeldung ist aktiv.");
      void admins.reload();
    } catch (err) {
      totpError = errorMessage(err);
    } finally {
      totpBusy = false;
    }
  }

  async function disableTotp(e: SubmitEvent) {
    e.preventDefault();
    if (!disablePw) return;
    totpBusy = true;
    totpError = null;
    try {
      const res = await api.auth.totpDisable(disablePw);
      session.admin = res.admin;
      disablePw = "";
      toast.success("Zwei-Faktor-Anmeldung deaktiviert.");
      void admins.reload();
    } catch (err) {
      totpError = errorMessage(err);
    } finally {
      totpBusy = false;
    }
  }

  // ------------------------------------------------------------- Admins
  let createOpen = $state(false);
  let newUser = $state("");
  let newUserPw = $state("");
  let createBusy = $state(false);
  let createError = $state<string | null>(null);

  function openCreate() {
    newUser = "";
    newUserPw = "";
    createError = null;
    createOpen = true;
  }

  async function createAdmin(e: SubmitEvent) {
    e.preventDefault();
    if (!newUser.trim() || newUserPw.length < MIN_PASSWORD) return;
    createBusy = true;
    createError = null;
    try {
      const a = await api.admins.create(newUser.trim(), newUserPw);
      admins.data = [...(admins.data ?? []), a];
      createOpen = false;
      toast.success(`Admin „${a.username}“ angelegt.`);
    } catch (err) {
      createError = errorMessage(err);
    } finally {
      createBusy = false;
    }
  }

  let resetOpen = $state(false);
  let resetFor = $state<Admin | null>(null);
  let resetPw = $state("");
  let resetTotp = $state(false);
  let resetBusy = $state(false);
  let resetError = $state<string | null>(null);

  function openReset(a: Admin) {
    resetFor = a;
    resetPw = "";
    resetTotp = false;
    resetError = null;
    resetOpen = true;
  }

  async function doReset(e: SubmitEvent) {
    e.preventDefault();
    if (!resetFor || resetPw.length < MIN_PASSWORD) return;
    resetBusy = true;
    resetError = null;
    try {
      await api.admins.resetPassword(resetFor.id, resetPw, resetTotp);
      resetOpen = false;
      toast.success(`Passwort von „${resetFor.username}“ zurückgesetzt.`);
      void admins.reload();
    } catch (err) {
      resetError = errorMessage(err);
    } finally {
      resetBusy = false;
    }
  }

  async function removeAdmin(a: Admin) {
    const ok = await confirmDialog({
      title: "Admin löschen?",
      message: `„${a.username}“ verliert sofort den Zugang zur Verwaltung.`,
      confirmLabel: "Löschen",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.admins.remove(a.id);
      admins.data = (admins.data ?? []).filter((x) => x.id !== a.id);
      toast.success("Admin gelöscht.");
    } catch (err) {
      toast.error(err);
    }
  }
</script>

<div class="page-header">
  <div>
    <h1>Konto &amp; Admins</h1>
    <p>Angemeldet als <strong>{me?.username}</strong>.</p>
  </div>
</div>

<div class="stack-lg">
  <div class="grid-2" style:align-items="start">
    <section class="card stack">
      <h3 class="section-title">Passwort ändern</h3>
      <form class="stack" onsubmit={changePassword}>
        {#if pwError}
          <div class="alert alert-danger"><Icon name="alert" /><span>{pwError}</span></div>
        {/if}
        <!-- verstecktes Benutzerfeld für Passwortmanager -->
        <input type="text" autocomplete="username" value={me?.username ?? ""} hidden readonly />
        <Field label="Aktuelles Passwort" id="pw-cur">
          <input id="pw-cur" class="input" type="password" bind:value={currentPw} autocomplete="current-password" required />
        </Field>
        <Field label="Neues Passwort" id="pw-new" hint="Mindestens {MIN_PASSWORD} Zeichen." error={newPw.length && newPw.length < MIN_PASSWORD ? newPwError : null}>
          <input id="pw-new" class="input" type="password" bind:value={newPw} autocomplete="new-password" required minlength={MIN_PASSWORD} />
        </Field>
        <Field label="Neues Passwort wiederholen" id="pw-rep" error={repeatPw && newPw !== repeatPw ? "Die Passwörter stimmen nicht überein." : null}>
          <input id="pw-rep" class="input" type="password" bind:value={repeatPw} autocomplete="new-password" required />
        </Field>
        <div class="form-actions">
          <button type="submit" class="btn btn-primary" disabled={pwBusy || !currentPw || !newPw || !!newPwError || newPw !== repeatPw}>
            {#if pwBusy}<span class="spinner"></span>{/if}
            Passwort ändern
          </button>
        </div>
      </form>
    </section>

    <section class="card stack">
      <div class="row-between">
        <h3 class="section-title">Zwei-Faktor-Anmeldung</h3>
        {#if me?.totpEnabled}
          <span class="badge badge-success"><span class="dot"></span>Aktiv</span>
        {:else}
          <span class="badge"><span class="dot"></span>Aus</span>
        {/if}
      </div>
      {#if totpError}
        <div class="alert alert-danger"><Icon name="alert" /><span>{totpError}</span></div>
      {/if}

      {#if !totpAvailable}
        <p class="muted small">Dieser Server unterstützt keine Zwei-Faktor-Anmeldung.</p>
      {:else if me?.totpEnabled}
        <p class="small muted">Bei der Anmeldung wird zusätzlich ein Code aus deiner Authenticator-App abgefragt.</p>
        <form class="stack" onsubmit={disableTotp}>
          <Field label="Passwort zum Deaktivieren" id="totp-off-pw">
            <input id="totp-off-pw" class="input" type="password" bind:value={disablePw} autocomplete="current-password" required />
          </Field>
          <div class="form-actions">
            <button type="submit" class="btn btn-danger-ghost" disabled={totpBusy || !disablePw}>Deaktivieren</button>
          </div>
        </form>
      {:else if totpSetup}
        <form class="stack" onsubmit={enableTotp}>
          <ol class="small" style:margin="0" style:padding-left="1.2em">
            <li>QR-Code mit einer Authenticator-App scannen (z. B. Aegis, 2FAS, Google Authenticator).</li>
            <li>Den angezeigten 6-stelligen Code eingeben.</li>
          </ol>
          <div class="row" style:align-items="flex-start" style:gap="16px">
            <img
              src={totpSetup.qrPng}
              alt="QR-Code für die Authenticator-App"
              width="168"
              height="168"
              style:background="#fff"
              style:padding="8px"
              style:border-radius="8px"
              style:border="1px solid var(--border)"
            />
            <div class="stack-sm grow">
              <span class="small muted">Oder den Schlüssel manuell eingeben:</span>
              <div class="secret-box"><code>{totpSetup.secret}</code><CopyButton text={totpSetup.secret} label="Schlüssel kopieren" /></div>
            </div>
          </div>
          <Field label="Code aus der App" id="totp-code">
            <input
              id="totp-code"
              class="input mono"
              bind:value={totpCode}
              inputmode="numeric"
              autocomplete="one-time-code"
              maxlength="8"
              placeholder="123456"
              required
            />
          </Field>
          <div class="form-actions">
            <button type="button" class="btn" onclick={() => (totpSetup = null)}>Abbrechen</button>
            <button type="submit" class="btn btn-primary" disabled={totpBusy || totpCode.replace(/\s+/g, "").length < 6}>
              {#if totpBusy}<span class="spinner"></span>{/if}
              Aktivieren
            </button>
          </div>
        </form>
      {:else}
        <p class="small muted">
          Schützt dein Konto zusätzlich mit einem Code aus einer Authenticator-App – empfohlen, wenn die Verwaltung aus
          dem Internet erreichbar ist.
        </p>
        <div>
          <button type="button" class="btn btn-primary" onclick={startTotp} disabled={totpBusy}>
            {#if totpBusy}<span class="spinner"></span>{:else}<Icon name="shield" />{/if}
            Einrichten
          </button>
        </div>
      {/if}
    </section>
  </div>

  <section class="card-flush">
    <div class="card-header">
      <div>
        <h3 class="section-title">Admins</h3>
        <p>Alle Admins haben dieselben Rechte.</p>
      </div>
      <button type="button" class="btn" onclick={openCreate}><Icon name="plus" /> Admin anlegen</button>
    </div>
    {#if admins.loading && !admins.data}
      <Loading />
    {:else if admins.error && !admins.data}
      <div style:padding="16px"><ErrorBox error={admins.error} onretry={() => admins.load()} /></div>
    {:else if admins.data}
      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>Benutzername</th>
              <th>2FA</th>
              <th>Angelegt</th>
              <th>Letzte Anmeldung</th>
              <th class="actions-cell"><span class="visually-hidden">Aktionen</span></th>
            </tr>
          </thead>
          <tbody>
            {#each admins.data as a (a.id)}
              <tr>
                <td>
                  <strong>{a.username}</strong>
                  {#if a.isSelf}<span class="badge badge-accent">Du</span>{/if}
                </td>
                <td>
                  {#if a.totpEnabled}
                    <span class="badge badge-success">Aktiv</span>
                  {:else}
                    <span class="badge">Aus</span>
                  {/if}
                </td>
                <td class="small"><DateTime value={a.createdAt} dateOnly /></td>
                <td class="small"><DateTime value={a.lastLoginAt} relative empty="noch nie" /></td>
                <td class="actions-cell">
                  {#if !a.isSelf}
                    <div class="row">
                      <button type="button" class="btn btn-sm" onclick={() => openReset(a)}>Passwort zurücksetzen</button>
                      <button type="button" class="btn btn-sm btn-danger-ghost btn-icon" onclick={() => removeAdmin(a)} aria-label="Admin löschen" title="Löschen">
                        <Icon name="trash" size={14} />
                      </button>
                    </div>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </section>
</div>

<Dialog bind:open={createOpen} title="Admin anlegen">
  <form id="create-admin" class="stack" onsubmit={createAdmin}>
    {#if createError}
      <div class="alert alert-danger"><Icon name="alert" /><span>{createError}</span></div>
    {/if}
    <Field label="Benutzername" id="na-user">
      <!-- svelte-ignore a11y_autofocus -->
      <input id="na-user" class="input" bind:value={newUser} autocomplete="off" required maxlength="64" autofocus />
    </Field>
    <Field
      label="Passwort"
      id="na-pw"
      hint="Mindestens {MIN_PASSWORD} Zeichen. Teile es auf sicherem Weg mit."
      error={newUserPw && newUserPw.length < MIN_PASSWORD ? `Mindestens ${MIN_PASSWORD} Zeichen.` : null}
    >
      <input id="na-pw" class="input" type="password" bind:value={newUserPw} autocomplete="new-password" required />
    </Field>
  </form>
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => (createOpen = false)}>Abbrechen</button>
    <button type="submit" form="create-admin" class="btn btn-primary" disabled={createBusy || !newUser.trim() || newUserPw.length < MIN_PASSWORD}>
      {#if createBusy}<span class="spinner"></span>{/if}
      Anlegen
    </button>
  {/snippet}
</Dialog>

<Dialog bind:open={resetOpen} title="Passwort zurücksetzen{resetFor ? ` – ${resetFor.username}` : ''}">
  <form id="reset-admin" class="stack" onsubmit={doReset}>
    {#if resetError}
      <div class="alert alert-danger"><Icon name="alert" /><span>{resetError}</span></div>
    {/if}
    <p class="small muted">Alle Sitzungen dieses Admins werden beendet.</p>
    <Field
      label="Neues Passwort"
      id="ra-pw"
      error={resetPw && resetPw.length < MIN_PASSWORD ? `Mindestens ${MIN_PASSWORD} Zeichen.` : null}
    >
      <input id="ra-pw" class="input" type="password" bind:value={resetPw} autocomplete="new-password" required />
    </Field>
    {#if resetFor?.totpEnabled}
      <label class="checkbox">
        <input type="checkbox" bind:checked={resetTotp} />
        <span>
          Zwei-Faktor-Anmeldung zurücksetzen
          <small>Z. B. wenn das Handy verloren ging. Der Admin kann sie danach neu einrichten.</small>
        </span>
      </label>
    {/if}
  </form>
  {#snippet footer()}
    <button type="button" class="btn" onclick={() => (resetOpen = false)}>Abbrechen</button>
    <button type="submit" form="reset-admin" class="btn btn-primary" disabled={resetBusy || resetPw.length < MIN_PASSWORD}>
      {#if resetBusy}<span class="spinner"></span>{/if}
      Zurücksetzen
    </button>
  {/snippet}
</Dialog>
