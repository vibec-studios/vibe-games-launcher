import { describe, expect, it } from "vitest";
import { isSafeLink, renderMarkdown } from "./markdown";

describe("renderMarkdown", () => {
  it("rendert normales Markdown", () => {
    const html = renderMarkdown("## Neu\n- **Waffen**\n- Nebenmissionen");
    expect(html).toContain("<h2>Neu</h2>");
    expect(html).toContain("<strong>Waffen</strong>");
    expect(html).toContain("<li>Nebenmissionen</li>");
  });

  it("interpretiert kein Roh-HTML", () => {
    const html = renderMarkdown('Hallo <script>alert(1)</script> <img src=x onerror="alert(2)">');
    expect(html).not.toContain("<script");
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;script&gt;");
  });

  it("lässt nur sichere Links zu", () => {
    expect(renderMarkdown("[Web](https://example.org)")).toContain('<a href="https://example.org">Web</a>');
    const js = renderMarkdown("[böse](javascript:alert(1))");
    expect(js).not.toContain("javascript:");
    expect(js).not.toContain("<a");
    const data = renderMarkdown("[x](data:text/html,hi)");
    expect(data).not.toContain("<a");
  });

  it("macht aus Bildern Links", () => {
    const html = renderMarkdown("![Screenshot](https://example.org/a.png)");
    expect(html).not.toContain("<img");
    expect(html).toContain('<a href="https://example.org/a.png">Screenshot</a>');
  });

  it("isSafeLink", () => {
    expect(isSafeLink("https://a.de")).toBe(true);
    expect(isSafeLink("mailto:a@b.de")).toBe(true);
    expect(isSafeLink("file:///etc/passwd")).toBe(false);
    expect(isSafeLink("relative/path")).toBe(false);
    expect(isSafeLink(null)).toBe(false);
  });
});
