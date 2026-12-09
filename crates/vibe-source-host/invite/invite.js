// Einladungsseite für Early-Access-Programme: anmelden (Konto-API der Source) und Zugang anfragen.
"use strict";

(function () {
  const STORE_KEY = "vibe-invite-session";
  const $ = (id) => document.getElementById(id);
  const show = (id, on = true) => { $(id).hidden = !on; };

  const code = decodeURIComponent(location.pathname.replace(/\/+$/, "").split("/").pop() || "");
  let apiBase = null; // z. B. "/api/v1/"
  let session = null; // { accessToken, refreshToken, expiresAt, user }
  let inviteActive = false;

  // ---- Hilfen ----

  async function readError(res) {
    try {
      const body = await res.json();
      if (body && body.error && body.error.message) return body.error.message;
    } catch (_) { /* kein JSON */ }
    return "Etwas ist schiefgelaufen (" + res.status + ").";
  }

  function loadSession() {
    try {
      const raw = sessionStorage.getItem(STORE_KEY);
      session = raw ? JSON.parse(raw) : null;
    } catch (_) { session = null; }
  }

  function saveSession(tokens) {
    session = {
      accessToken: tokens.accessToken,
      refreshToken: tokens.refreshToken,
      expiresAt: Date.now() + Math.max(0, (tokens.expiresIn || 0) - 30) * 1000,
      user: tokens.user,
    };
    try { sessionStorage.setItem(STORE_KEY, JSON.stringify(session)); } catch (_) { /* privat */ }
  }

  function clearSession() {
    session = null;
    try { sessionStorage.removeItem(STORE_KEY); } catch (_) { /* privat */ }
  }

  async function api(path, body) {
    return fetch(apiBase + path, {
      method: "POST",
      headers: { "Content-Type": "application/json", Accept: "application/json" },
      body: JSON.stringify(body),
      credentials: "omit",
    });
  }

  async function accessToken() {
    if (!session) return null;
    if (session.expiresAt > Date.now()) return session.accessToken;
    const res = await api("auth/refresh", { refreshToken: session.refreshToken });
    if (!res.ok) { clearSession(); return null; }
    saveSession(await res.json());
    return session.accessToken;
  }

  async function authed(path, init = {}) {
    let token = await accessToken();
    if (!token) return null;
    const call = (t) => fetch(path, {
      ...init,
      headers: { ...(init.headers || {}), Accept: "application/json", Authorization: "Bearer " + t },
      credentials: "omit",
    });
    let res = await call(token);
    if (res.status === 401 && session) {
      session.expiresAt = 0; // einmal erneuern
      token = await accessToken();
      if (!token) return null;
      res = await call(token);
    }
    return res;
  }

  function busy(button, on, label) {
    button.disabled = on;
    if (label) button.textContent = label;
  }

  // ---- Anzeige ----

  function renderGames(games) {
    const list = $("games");
    list.textContent = "";
    for (const g of games) {
      const li = document.createElement("li");
      if (g.icon) {
        const img = document.createElement("img");
        img.src = g.icon;
        img.alt = "";
        li.appendChild(img);
      } else {
        const ph = document.createElement("div");
        ph.className = "ph";
        li.appendChild(ph);
      }
      const text = document.createElement("div");
      const title = document.createElement("strong");
      title.textContent = g.title;
      text.appendChild(title);
      if (g.summary) {
        const s = document.createElement("span");
        s.textContent = g.summary;
        text.appendChild(s);
      }
      li.appendChild(text);
      list.appendChild(li);
    }
    show("games", games.length > 0);
  }

  function setStatus(status) {
    show("request-form", status === "none" && inviteActive);
    show("status-pending", status === "pending");
    show("status-approved", status === "approved");
    show("status-rejected", status === "rejected");
    show("inactive", status === "none" && !inviteActive);
  }

  async function refreshState() {
    if (!session) {
      show("signed-in", false);
      show("auth", true);
      return;
    }
    const res = await authed("/api/early-access/invites/" + encodeURIComponent(code) + "/status");
    if (!res || res.status === 401) {
      clearSession();
      show("signed-in", false);
      show("auth", true);
      return;
    }
    if (!res.ok) {
      $("request-error").textContent = await readError(res);
      show("request-error", true);
      return;
    }
    const data = await res.json();
    show("auth", false);
    show("signed-in", true);
    $("user-name").textContent = (session.user && session.user.username) || data.name || "";
    setStatus(data.status);
  }

  function switchTab(register) {
    $("tab-login").classList.toggle("active", !register);
    $("tab-register").classList.toggle("active", register);
    $("tab-login").setAttribute("aria-selected", String(!register));
    $("tab-register").setAttribute("aria-selected", String(register));
    show("login-form", !register);
    show("register-form", register);
  }

  // ---- Aktionen ----

  async function onLogin(ev) {
    ev.preventDefault();
    const btn = $("login-submit");
    show("login-error", false);
    const login = $("login-name").value.trim();
    const password = $("login-password").value;
    if (!login || !password) {
      $("login-error").textContent = "Bitte Nutzername oder E-Mail und Passwort eingeben.";
      show("login-error", true);
      return;
    }
    busy(btn, true, "Melde an …");
    try {
      const res = await api("auth/login", { login, password, device: "Early-Access-Einladung (Browser)" });
      if (!res.ok) throw new Error(await readError(res));
      saveSession(await res.json());
      $("login-password").value = "";
      await refreshState();
    } catch (e) {
      $("login-error").textContent = e.message || String(e);
      show("login-error", true);
    } finally {
      busy(btn, false, "Anmelden");
    }
  }

  async function onRegister(ev) {
    ev.preventDefault();
    const btn = $("register-submit");
    show("register-error", false);
    const email = $("reg-email").value.trim();
    const username = $("reg-name").value.trim();
    const password = $("reg-password").value;
    let problem = null;
    if (!email || email.indexOf("@") < 1) problem = "Bitte eine gültige E-Mail-Adresse eingeben.";
    else if (!/^[A-Za-z0-9_.-]{3,24}$/.test(username)) problem = "Der Nutzername braucht 3 bis 24 Zeichen (Buchstaben, Ziffern, . _ -).";
    else if (password.length < 10) problem = "Das Passwort braucht mindestens 10 Zeichen.";
    if (problem) {
      $("register-error").textContent = problem;
      show("register-error", true);
      return;
    }
    busy(btn, true, "Erstelle Konto …");
    try {
      const res = await api("auth/register", { email, username, password });
      if (!res.ok) throw new Error(await readError(res));
      saveSession(await res.json());
      $("reg-password").value = "";
      await refreshState();
    } catch (e) {
      $("register-error").textContent = e.message || String(e);
      show("register-error", true);
    } finally {
      busy(btn, false, "Konto erstellen");
    }
  }

  async function onRequest(ev) {
    ev.preventDefault();
    const btn = $("request-submit");
    show("request-error", false);
    busy(btn, true, "Sende …");
    try {
      const res = await authed("/api/early-access/invites/" + encodeURIComponent(code) + "/request", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ message: $("message").value.trim() || null }),
      });
      if (!res) { await refreshState(); return; }
      if (!res.ok) throw new Error(await readError(res));
      const data = await res.json();
      setStatus(data.status);
    } catch (e) {
      $("request-error").textContent = e.message || String(e);
      show("request-error", true);
    } finally {
      busy(btn, false, "Zugang anfragen");
    }
  }

  async function onLogout() {
    const rt = session && session.refreshToken;
    clearSession();
    if (rt && apiBase) {
      try { await api("auth/logout", { refreshToken: rt }); } catch (_) { /* egal */ }
    }
    await refreshState();
  }

  // ---- Start ----

  async function init() {
    $("login-form").addEventListener("submit", onLogin);
    $("register-form").addEventListener("submit", onRegister);
    $("request-form").addEventListener("submit", onRequest);
    $("logout").addEventListener("click", onLogout);
    $("tab-login").addEventListener("click", () => switchTab(false));
    $("tab-register").addEventListener("click", () => switchTab(true));
    $("source-url").textContent = location.origin + "/";

    let source = null;
    try {
      const res = await fetch("/source.json", { headers: { Accept: "application/json" }, credentials: "omit" });
      if (res.ok) source = await res.json();
    } catch (_) { /* ohne Source-Infos weiter */ }
    if (source) {
      $("source-name").textContent = source.name || "";
      if (source.icon) {
        $("source-icon").src = "/" + String(source.icon).replace(/^\/+/, "");
        show("source-icon", true);
      }
      show("source", true);
      const auth = source.auth || {};
      if (auth.mode === "account") {
        let base = String(auth.api || "api/v1").trim();
        if (!base.endsWith("/")) base += "/";
        const url = new URL(base, location.origin + "/");
        if (url.origin === location.origin) apiBase = url.pathname;
        show("tab-register", !!auth.registration);
        if (auth.accountUrl) {
          $("forgot").href = auth.accountUrl;
          show("forgot", true);
        }
      }
    }

    let info;
    try {
      const res = await fetch("/api/early-access/invites/" + encodeURIComponent(code), {
        headers: { Accept: "application/json" },
        credentials: "omit",
      });
      if (!res.ok) {
        if (res.status !== 404) $("error-text").textContent = await readError(res);
        show("loading", false);
        show("error", true);
        return;
      }
      info = await res.json();
    } catch (_) {
      $("error-text").textContent = "Der Server ist gerade nicht erreichbar. Versuch es später noch einmal.";
      show("loading", false);
      show("error", true);
      return;
    }

    document.title = info.program.name + " – Early Access";
    $("program-name").textContent = info.program.name;
    if (info.program.description) {
      $("program-description").textContent = info.program.description;
      show("program-description", true);
    }
    renderGames(info.games || []);
    inviteActive = !!info.active;
    $("inactive").textContent = info.reasonText || "";
    show("loading", false);
    show("invite", true);

    if (!apiBase) {
      show("no-accounts", true);
      return;
    }
    loadSession();
    if (!inviteActive && !session) show("inactive", true);
    await refreshState();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
