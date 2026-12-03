import { describe, expect, it } from "vitest";
import { formatBytes, formatDate, formatEta, formatPlaytime, formatSpeed, percent, platformLabel } from "./format";

describe("format", () => {
  it("formatiert Bytes deutsch", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(999)).toBe("999 B");
    expect(formatBytes(1500)).toBe("1,5 KB");
    expect(formatBytes(251_658_240)).toBe("252 MB");
    expect(formatBytes(2_500_000_000)).toBe("2,5 GB");
    expect(formatBytes(-1)).toBe("–");
    expect(formatBytes(null)).toBe("–");
  });

  it("formatiert Geschwindigkeit und Restzeit", () => {
    expect(formatSpeed(0)).toBe("–");
    expect(formatSpeed(12_300_000)).toBe("12,3 MB/s");
    expect(formatEta(null)).toBe("–");
    expect(formatEta(0.2)).toBe("1 Sek.");
    expect(formatEta(45)).toBe("45 Sek.");
    expect(formatEta(180)).toBe("3 Min.");
    expect(formatEta(3600)).toBe("1 Std.");
    expect(formatEta(3900)).toBe("1 Std. 5 Min.");
  });

  it("berechnet Prozent begrenzt", () => {
    expect(percent(50, 200)).toBe(25);
    expect(percent(5, 0)).toBe(0);
    expect(percent(300, 200)).toBe(100);
  });

  it("formatiert Datum, Spielzeit und Plattform", () => {
    expect(formatDate("2026-12-03T12:33:55Z")).toBe("3. Dezember 2026");
    expect(formatDate("kaputt")).toBe("");
    expect(formatPlaytime(0)).toBe("noch nicht gespielt");
    expect(formatPlaytime(30)).toBe("unter 1 Min.");
    expect(formatPlaytime(600)).toBe("10 Min.");
    expect(formatPlaytime(5400)).toBe("1,5 Std.");
    expect(platformLabel("windows-x86_64")).toBe("Windows (x64)");
    expect(platformLabel("plan9")).toBe("plan9");
  });
});
