#!/usr/bin/env node
// Winziger Fixture-Source-Server für lokale Tests des Launchers (kein Ersatz für den Mini-Source-Server).
//
//   node tests/fixtures/fixture-server.mjs [--port 8790] [--throttle 4000] [--auth]
//
// Baut beim Start einen deterministischen Katalog im Speicher (source.json, Manifeste, Dateien, SVG-Medien)
// und liefert ihn mit ETag- und Range-Unterstützung aus. `--throttle` begrenzt Downloads auf KB/s, damit
// sich Fortschritt/Pause/Fortsetzen beobachten lassen. `--auth` schaltet `auth.mode = "account"` mit
// `required = "downloads"` und eine einfache In-Memory-Konto-API (§5.1, ohne echte JWT-Signatur) ein.
import { createHash } from "node:crypto";
import { createServer } from "node:http";

const args = process.argv.slice(2);
const arg = (name, def) => {
  const i = args.indexOf(`--${name}`);
  return i >= 0 ? args[i + 1] : (process.env[`FIXTURE_${name.toUpperCase()}`] ?? def);
};
const PORT = Number(arg("port", "8790"));
const THROTTLE_KBPS = Number(arg("throttle", "0"));
const AUTH = args.includes("--auth") || process.env.FIXTURE_AUTH === "1";

const sha = (buf) => createHash("sha256").update(buf).digest("hex");
const files = new Map(); // Pfad → { body, type }
const put = (path, body, type) => files.set(path, { body: Buffer.isBuffer(body) ? body : Buffer.from(body), type });

/** Deterministische Pseudo-Zufallsdaten (damit SHA-256 stabil bleibt). */
function noise(size, seed) {
  const b = Buffer.alloc(size);
  let x = seed >>> 0 || 1;
  for (let i = 0; i < size; i++) {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    b[i] = x & 0xff;
  }
  return b;
}

// ---- Medien (SVG) ----
function banner(h1, h2, accent, seed) {
  const hills = [0, 1, 2]
    .map((i) => {
      const y = 640 + i * 90;
      const a = 60 + ((seed * (i + 3)) % 80);
      return `<path d="M0 ${y} C 400 ${y - a}, 800 ${y + a}, 1200 ${y - a / 2} S 1700 ${y + a / 3}, 1920 ${y - 20} V1080 H0Z" fill="${h2}" opacity="${0.35 + i * 0.25}"/>`;
    })
    .join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1920 1080" width="1920" height="1080">
<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${h1}"/><stop offset="1" stop-color="${h2}"/></linearGradient></defs>
<rect width="1920" height="1080" fill="url(#g)"/><circle cx="${1300 + (seed % 300)}" cy="360" r="120" fill="${accent}" opacity="0.85"/>${hills}</svg>`;
}
function icon(bg, fg, letter) {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" width="256" height="256"><rect width="256" height="256" rx="56" fill="${bg}"/>
<text x="128" y="160" font-family="Segoe UI, Inter, sans-serif" font-size="120" font-weight="700" text-anchor="middle" fill="${fg}">${letter}</text></svg>`;
}

// ---- Spiele ----
const isWin = process.platform === "win32";
function startScript(name) {
  // Kleines Start-Skript: schreibt die Launcher-Umgebung in eine Datei und wartet ein paar Sekunden.
  return isWin
    ? `@echo off\r\nset > "%~dp0last-launch-env.txt"\r\nping -n 6 127.0.0.1 >nul\r\n`
    : `#!/bin/sh\nenv > "$(dirname "$0")/last-launch-env.txt"\nsleep 5\necho ${name}\n`;
}
const platform = isWin ? "windows-x86_64" : process.platform === "darwin" ? "macos-universal" : "linux-x86_64";
const exe = isWin ? "start.cmd" : "start.sh";

function build(fileList) {
  const entries = fileList.map(([path, body]) => {
    const s = sha(body);
    put(`files/${s}`, body, "application/octet-stream");
    return { path, size: body.length, sha256: s, ...(path === exe && !isWin ? { executable: true } : {}) };
  });
  return {
    platform,
    size: entries.reduce((a, e) => a + e.size, 0),
    files: entries,
    launch: { executable: exe, args: ["--fixture"], env: { FIXTURE_GAME: "1" } },
  };
}

const games = [];
function addGame(g) {
  const base = `media/${g.id}`;
  put(`${base}/banner.svg`, banner(g.colors[0], g.colors[1], g.colors[2], g.seed), "image/svg+xml");
  put(`${base}/icon.svg`, icon(g.colors[1], "#ffffff", g.title[0]), "image/svg+xml");
  const gallery = [];
  for (let i = 1; i <= (g.gallery ?? 0); i++) {
    put(`${base}/shot-${i}.svg`, banner(g.colors[(i + 1) % 3], g.colors[i % 3], g.colors[(i + 2) % 3], g.seed + i * 37), "image/svg+xml");
    gallery.push({ kind: "image", url: `${base}/shot-${i}.svg`, caption: `${g.title} – Szene ${i}`, width: 1920, height: 1080 });
  }
  const manifest = {
    protocol: 1,
    id: g.id,
    title: g.title,
    summary: g.summary,
    description: g.description,
    developer: "Vibe Craft Studios (Fixture)",
    icon: `${base}/icon.svg`,
    banner: `${base}/banner.svg`,
    gallery,
    tags: g.tags,
    links: [{ label: "Projektseite", url: "https://github.com/vibec-studios/vibe-games-launcher" }],
    latest: g.latest,
    versions: g.versions,
  };
  put(`games/${g.id}/manifest.json`, JSON.stringify(manifest, null, 2), "application/json");
  games.push({
    id: g.id,
    title: g.title,
    summary: g.summary,
    icon: `${base}/icon.svg`,
    banner: `${base}/banner.svg`,
    latestVersion: g.latest,
    tags: g.tags,
    platforms: [...new Set(g.versions.flatMap((v) => v.builds.map((b) => b.platform)))],
    manifest: `games/${g.id}/manifest.json`,
  });
}

const world = noise(24 * 1024 * 1024, 7);
addGame({
  id: "salzwind",
  title: "Salzwind – Die Insel Möwenfels",
  summary: "3D-Open-World-Piratenabenteuer für bis zu 8 Leute.",
  description:
    "## Ahoi!\nSegle mit deiner Crew um **Möwenfels**, berge Schätze und lege dich mit der Marine an.\n\n- Offene Welt mit Tag-Nacht-Zyklus\n- Koop für bis zu 8 Leute\n- [Mehr erfahren](https://example.org/salzwind)\n\n<script>alert('kein HTML')</script>",
  tags: ["Abenteuer", "Multiplayer"],
  colors: ["#cfe8ea", "#1d5f73", "#f4c76b"],
  seed: 11,
  gallery: 4,
  latest: "0.3.0",
  versions: [
    { version: "0.4.0-beta", title: "Wetter & Stürme (Beta)", channel: "beta", releasedAt: "2026-12-02T10:00:00Z", changelog: "## Neu\n- Stürme und Wellengang", builds: [build([[exe, startScript("salzwind")], ["data/world.pck", world], ["data/beta.txt", "beta"]])] },
    { version: "0.3.0", title: "Waffen, Nebenmissionen & lebendigere Insel", releasedAt: "2026-12-01T12:33:55Z", changelog: "## Neu\n- Säbel und Pistolen\n- 12 Nebenmissionen\n\n## Behoben\n- Boote sinken nicht mehr grundlos", builds: [build([[exe, startScript("salzwind")], ["data/world.pck", world], ["data/README.txt", "Salzwind 0.3.0"]])] },
    { version: "0.2.0", title: "Erste spielbare Version", releasedAt: "2026-11-10T09:00:00Z", changelog: "- Insel, Schiff, Crew", builds: [build([[exe, startScript("salzwind")], ["data/world.pck", noise(4 * 1024 * 1024, 3)]])] },
  ],
});
addGame({
  id: "kartenhaus",
  title: "Kartenhaus",
  summary: "Ruhiges Kartenlegespiel für zwischendurch.",
  description: "Lege Karten, baue Türme, entspanne.\n\n> Ein kleines Spiel ohne Zeitdruck.",
  tags: ["Puzzle", "Einzelspieler"],
  colors: ["#efe6da", "#8a5a44", "#d9a441"],
  seed: 5,
  gallery: 2,
  latest: "1.0.1",
  versions: [
    { version: "1.0.1", title: "Feinschliff", releasedAt: "2026-11-28T08:00:00Z", changelog: "- Kleinere Korrekturen", builds: [build([[exe, startScript("kartenhaus")], ["cards/deck.dat", noise(3 * 1024 * 1024, 21)], ["cards/rules.txt", "Regeln"]])] },
    { version: "1.0.0", releasedAt: "2026-11-01T08:00:00Z", changelog: "- Erste Version", builds: [build([[exe, startScript("kartenhaus")], ["cards/deck.dat", noise(3 * 1024 * 1024, 20)]])] },
  ],
});
addGame({
  id: "nebelfeuer",
  title: "Nebelfeuer",
  summary: "Leuchtturmwärter-Simulation – nur für macOS.",
  description: "Dieses Spiel gibt es (in der Fixture) nur für macOS.",
  tags: ["Simulation"],
  colors: ["#dde3ee", "#3b4a6b", "#e98a5d"],
  seed: 29,
  latest: "0.1.0",
  versions: [{ version: "0.1.0", builds: [{ platform: "macos-aarch64", size: 1, files: [{ path: "nebel", size: 1, sha256: sha("x") }], launch: { executable: "nebel" } }] }],
});
put("files/" + sha("x"), "x", "application/octet-stream");
put("media/source-icon.svg", icon("#0e7c86", "#ffffff", "F"), "image/svg+xml");
put(
  "source.json",
  JSON.stringify(
    {
      protocol: 1,
      id: "fixture",
      name: "Vibe Fixture",
      description: "Lokale Test-Source für den Launcher",
      icon: "media/source-icon.svg",
      updatedAt: new Date().toISOString(),
      ...(AUTH ? { auth: { mode: "account", required: "downloads", api: "api/v1", registration: true, gameTokens: true } } : {}),
      games,
    },
    null,
    2,
  ),
  "application/json",
);

// ---- HTTP ----
const etagOf = (body) => `"${sha(body).slice(0, 20)}"`;

// ---- Konto-API (nur mit --auth) ----
const accounts = new Map(); // username(lower) → { id, username, email, password }
const access = new Map(); // accessToken → username
const refresh = new Map(); // refreshToken → username
const token = () => createHash("sha256").update(String(Math.random()) + Date.now()).digest("hex").slice(0, 40);
// Ein Demo-Konto zum Ausprobieren.
accounts.set("demo", { id: "00000000-0000-4000-8000-000000000001", username: "demo", email: "demo@example.org", password: "demo-passwort" });

function sendJson(res, status, body) {
  res.writeHead(status, { "Content-Type": "application/json" });
  res.end(body === undefined ? undefined : JSON.stringify(body));
}
const apiError = (res, status, code, message) => sendJson(res, status, { error: { code, message } });
const userDto = (a) => ({ id: a.id, username: a.username, email: a.email, emailVerified: false, createdAt: "2026-01-01T00:00:00Z" });
function issue(a) {
  const at = token();
  const rt = token();
  access.set(at, a.username.toLowerCase());
  refresh.set(rt, a.username.toLowerCase());
  return { accessToken: at, refreshToken: rt, expiresIn: 900, tokenType: "Bearer", user: userDto(a) };
}
function bearerUser(req) {
  const m = /^Bearer (.+)$/.exec(req.headers.authorization ?? "");
  const name = m && access.get(m[1]);
  return name ? accounts.get(name) : null;
}
async function readBody(req) {
  let raw = "";
  for await (const c of req) raw += c;
  try {
    return JSON.parse(raw || "{}");
  } catch {
    return {};
  }
}

async function handleApi(req, res, path) {
  const body = req.method === "POST" ? await readBody(req) : {};
  switch (`${req.method} ${path}`) {
    case "POST auth/register": {
      const { email = "", username = "", password = "" } = body;
      if (!/^[A-Za-z0-9][A-Za-z0-9_.-]{2,23}$/.test(username) || !email.includes("@") || password.length < 10)
        return apiError(res, 400, "validation_failed", "Eingaben ungültig");
      if (accounts.has(username.toLowerCase())) return apiError(res, 409, "username_taken", "Nutzername ist vergeben");
      if ([...accounts.values()].some((a) => a.email === email.toLowerCase())) return apiError(res, 409, "email_taken", "E-Mail ist bereits registriert");
      const a = { id: crypto.randomUUID(), username, email: email.toLowerCase(), password };
      accounts.set(username.toLowerCase(), a);
      return sendJson(res, 201, issue(a));
    }
    case "POST auth/login": {
      const login = String(body.login ?? "").toLowerCase();
      const a = accounts.get(login) ?? [...accounts.values()].find((x) => x.email === login);
      if (!a || a.password !== body.password) return apiError(res, 401, "invalid_credentials", "E-Mail/Nutzername oder Passwort falsch");
      return sendJson(res, 200, issue(a));
    }
    case "POST auth/refresh": {
      const name = refresh.get(body.refreshToken);
      if (!name) return apiError(res, 401, "invalid_refresh_token", "Sitzung abgelaufen");
      refresh.delete(body.refreshToken);
      return sendJson(res, 200, issue(accounts.get(name)));
    }
    case "POST auth/logout":
      refresh.delete(body.refreshToken);
      return sendJson(res, 204);
    case "GET me": {
      const a = bearerUser(req);
      return a ? sendJson(res, 200, userDto(a)) : apiError(res, 401, "invalid_token", "Nicht angemeldet");
    }
    case "POST me/password": {
      const a = bearerUser(req);
      if (!a) return apiError(res, 401, "invalid_token", "Nicht angemeldet");
      if (a.password !== body.currentPassword) return apiError(res, 401, "invalid_credentials", "Aktuelles Passwort falsch");
      if (String(body.newPassword ?? "").length < 10) return apiError(res, 400, "validation_failed", "Passwort zu kurz");
      a.password = body.newPassword;
      return sendJson(res, 204);
    }
    case "POST auth/game-token": {
      const a = bearerUser(req);
      if (!a) return apiError(res, 401, "invalid_token", "Nicht angemeldet");
      return sendJson(res, 200, { token: `fixture-game-token.${a.username}.${body.gameId}`, expiresAt: new Date(Date.now() + 12 * 3600e3).toISOString() });
    }
    default:
      return apiError(res, 404, "not_found", "Nicht gefunden");
  }
}

const server = createServer(async (req, res) => {
  const url = new URL(req.url, `http://${req.headers.host}`);
  const path = decodeURIComponent(url.pathname.replace(/^\/+/, ""));
  const log = (status) => console.log(`${req.method} /${path} ${req.headers.range ?? ""} → ${status}`);
  if (AUTH && path.startsWith("api/v1/")) {
    await handleApi(req, res, path.slice("api/v1/".length));
    return log(res.statusCode);
  }
  if (AUTH && path.startsWith("files/") && !bearerUser(req)) {
    apiError(res, 401, "auth_required", "Anmeldung erforderlich");
    return log(401);
  }
  const f = files.get(path);
  if (!f) {
    res.writeHead(404, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: { code: "not_found", message: "Nicht gefunden" } }));
    return log(404);
  }
  const etag = etagOf(f.body);
  if (req.headers["if-none-match"] === etag) {
    res.writeHead(304, { ETag: etag });
    res.end();
    return log(304);
  }
  let start = 0;
  let end = f.body.length - 1;
  let status = 200;
  const headers = { "Content-Type": f.type, ETag: etag, "Accept-Ranges": "bytes" };
  const m = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range ?? "");
  if (m) {
    start = m[1] ? Number(m[1]) : 0;
    end = m[2] ? Math.min(Number(m[2]), end) : end;
    if (start > end || start >= f.body.length) {
      res.writeHead(416, { "Content-Range": `bytes */${f.body.length}` });
      res.end();
      return log(416);
    }
    status = 206;
    headers["Content-Range"] = `bytes ${start}-${end}/${f.body.length}`;
  }
  const slice = f.body.subarray(start, end + 1);
  headers["Content-Length"] = slice.length;
  if (path.startsWith("files/")) headers["Cache-Control"] = "public, max-age=31536000, immutable";
  res.writeHead(status, headers);
  log(status);
  if (req.method === "HEAD") return res.end();
  if (!THROTTLE_KBPS || !path.startsWith("files/")) return res.end(slice);
  const chunk = Math.max(1024, Math.floor((THROTTLE_KBPS * 1024) / 10));
  for (let o = 0; o < slice.length && !res.destroyed; o += chunk) {
    res.write(slice.subarray(o, o + chunk));
    await new Promise((r) => setTimeout(r, 100));
  }
  res.end();
});

server.listen(PORT, "127.0.0.1", () => {
  console.log(`Fixture-Source läuft auf http://127.0.0.1:${PORT}/ (${files.size} Dateien${THROTTLE_KBPS ? `, gedrosselt auf ${THROTTLE_KBPS} KB/s` : ""}${AUTH ? ", mit Konto-API (Demo: demo / demo-passwort)" : ""})`);
});
