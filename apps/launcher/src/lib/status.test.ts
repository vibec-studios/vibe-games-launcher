import { describe, expect, it } from "vitest";
import { game, job } from "./fixtures";
import type { SourceInfo } from "./api";
import { loginMissing, primaryAction, tileStatus } from "./status";

describe("primaryAction", () => {
  it("leitet die Hauptaktion ab", () => {
    expect(primaryAction(game(), null)).toBe("install");
    expect(primaryAction(game({ installedVersion: "0.3.0" }), null)).toBe("play");
    expect(primaryAction(game({ installedVersion: "0.2.0", updateAvailable: true }), null)).toBe("update");
    expect(primaryAction(game({ installedVersion: "0.3.0", running: true }), null)).toBe("running");
    expect(primaryAction(game({ supported: false }), null)).toBe("unsupported");
    expect(primaryAction(game({ needsAuth: true }), null)).toBe("login");
    expect(primaryAction(game({ listed: false }), null)).toBe("unavailable");
  });

  it("verlangt eine Anmeldung, wenn die Source sie für Downloads braucht", () => {
    expect(primaryAction(game(), null, true)).toBe("login");
    expect(primaryAction(game({ supported: false }), null, true)).toBe("unsupported");
    expect(primaryAction(game({ installedVersion: "0.3.0" }), null, true)).toBe("play");
    const src = (auth: Partial<SourceInfo["auth"]>, extra: Partial<SourceInfo> = {}) =>
      ({ auth: { mode: "account", required: "downloads", ...auth }, account: null, hasKey: false, ...extra }) as SourceInfo;
    expect(loginMissing(undefined)).toBe(false);
    expect(loginMissing(src({ mode: "none", required: "none" }))).toBe(false);
    expect(loginMissing(src({ required: "none" }))).toBe(false);
    expect(loginMissing(src({}))).toBe(true);
    expect(loginMissing(src({}, { account: { id: "1", username: "a", email: "a@b.c" } as SourceInfo["account"] }))).toBe(false);
    expect(loginMissing(src({ mode: "key", required: "all" }))).toBe(true);
    expect(loginMissing(src({ mode: "key", required: "all" }, { hasKey: true }))).toBe(false);
  });

  it("Jobs haben Vorrang", () => {
    expect(primaryAction(game(), job())).toBe("downloading");
    expect(primaryAction(game(), job({ state: "paused" }))).toBe("paused");
    expect(primaryAction(game(), job({ state: "queued" }))).toBe("queued");
    expect(primaryAction(game(), job({ state: "failed" }))).toBe("failed");
  });
});

describe("tileStatus", () => {
  it("zeigt Fortschritt und Zustände", () => {
    expect(tileStatus(game(), null)).toBeNull();
    expect(tileStatus(game(), job())).toEqual({ text: "Wird heruntergeladen · 25 %", tone: "accent", progress: 25 });
    expect(tileStatus(game(), job({ state: "paused" }))?.text).toBe("Pausiert · 25 %");
    expect(tileStatus(game({ installedVersion: "1", updateAvailable: true }), null)?.text).toBe("Update verfügbar");
    expect(tileStatus(game({ installedVersion: "1" }), null)?.text).toBe("Installiert");
  });
});
