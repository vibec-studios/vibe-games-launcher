import { describe, expect, it } from "vitest";
import { filterGames, sortGames } from "./filter";
import { game, job } from "./fixtures";

const games = [
  game({ key: "a:1", title: "Salzwind – Die Insel Möwenfels", tags: ["Abenteuer"] }),
  game({ key: "a:2", title: "Kartenhaus", installedVersion: "1.0", sourceName: "Andere", tags: ["Puzzle"] }),
  game({ key: "a:3", title: "Zeppelin", job: job({ key: "a:3" }) }),
];

describe("filterGames", () => {
  it("filtert installierte (inkl. laufender Downloads)", () => {
    expect(filterGames(games, "installed", "").map((g) => g.key)).toEqual(["a:2", "a:3"]);
    expect(filterGames(games, "all", "")).toHaveLength(3);
  });

  it("sucht ohne Umlaute/Groß-Klein über Titel, Source und Tags", () => {
    expect(filterGames(games, "all", "mowenfels").map((g) => g.key)).toEqual(["a:1"]);
    expect(filterGames(games, "all", "PUZZLE").map((g) => g.key)).toEqual(["a:2"]);
    expect(filterGames(games, "all", "andere karten").map((g) => g.key)).toEqual(["a:2"]);
    expect(filterGames(games, "all", "nichts")).toHaveLength(0);
  });
});

describe("sortGames", () => {
  it("Downloads, dann installierte, dann alphabetisch", () => {
    expect(sortGames(games).map((g) => g.key)).toEqual(["a:3", "a:2", "a:1"]);
  });
});
