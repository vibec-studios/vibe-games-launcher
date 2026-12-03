# Admin-UI (`@vibe/admin-ui`)

Web-Oberfläche zur Verwaltung einer Vibe-Games-Source. Sie wird vom Server unter `/admin/` ausgeliefert
und spricht ausschließlich die Admin-API an ([docs/ADMIN-API.md](../docs/ADMIN-API.md)).

Svelte 5 · Vite · TypeScript. Eigenständiges pnpm-Paket (kein Workspace).

## Entwicklung

```sh
pnpm install
pnpm dev
```

Der Dev-Server (Standard <http://localhost:5174/admin/>) leitet `/admin/api`, `/media`, `/files`,
`/source.json`, `/games` und `/health` an einen laufenden Server auf `http://localhost:8080` weiter.
Ein anderes Ziel lässt sich mit `VIBE_ADMIN_API=http://host:port pnpm dev` setzen.

## Prüfen & Bauen

```sh
pnpm check   # svelte-check, bricht auch bei Warnungen ab
pnpm build   # → dist/ (base: /admin/)
```

`dist/` wird nicht eingecheckt. Der Server liefert `dist/` unter `/admin/` aus und beantwortet unbekannte
Pfade unter `/admin/…` mit `index.html` (History-Routing).

## Hinweise

- Strenge CSP: keine externen Ressourcen, keine Inline-Skripte. Die Schrift (Inter) wird über
  `@fontsource-variable/inter` mitgebündelt.
- Mutierende Requests senden immer `X-Vibe-Admin: 1` (CSRF-Schutz).
- Große Builds werden gestückelt hochgeladen (`chunkBytes` aus `/admin/api/meta`); der SHA-256 wird
  parallel dazu in einem Web-Worker berechnet, ohne die Datei komplett in den Speicher zu laden.
- Design-Tokens (Farben, Schrift, Radius) stehen in `src/styles/tokens.css`.
