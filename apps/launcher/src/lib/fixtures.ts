// Testdaten für Vitest.
import type { Job, LibraryGame } from "./api";

export function game(over: Partial<LibraryGame> = {}): LibraryGame {
  return {
    key: "abc:salzwind",
    sourceKey: "abc",
    sourceName: "Vibe Games",
    gameId: "salzwind",
    title: "Salzwind",
    summary: "Piratenabenteuer",
    cover: null,
    banner: null,
    icon: null,
    tags: ["Abenteuer"],
    installedVersion: null,
    targetVersion: "0.3.0",
    updateAvailable: false,
    supported: true,
    listed: true,
    earlyAccess: false,
    needsAuth: false,
    running: false,
    stopping: false,
    job: null,
    playtimeSecs: 0,
    lastPlayed: null,
    ...over,
  };
}

export function job(over: Partial<Job> = {}): Job {
  return {
    key: "abc:salzwind",
    title: "Salzwind",
    kind: "install",
    state: "running",
    phase: "downloading",
    version: "0.3.0",
    progress: { done: 25, total: 100, filesDone: 0, filesTotal: 2, speed: 10, eta: 8 },
    error: null,
    ...over,
  };
}
