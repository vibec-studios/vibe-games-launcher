// Markdown sicher rendern: marked (ohne Roh-HTML) + DOMPurify (Whitelist). Links öffnen im System-Browser.
import DOMPurify from "dompurify";
import { Marked, type Tokens } from "marked";

function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

/** Nur Web- und Mail-Links sind erlaubt. */
export function isSafeLink(href: string | null | undefined): boolean {
  if (!href) return false;
  try {
    const u = new URL(href);
    return u.protocol === "https:" || u.protocol === "http:" || u.protocol === "mailto:";
  } catch {
    return false;
  }
}

const md = new Marked({
  gfm: true,
  breaks: false,
  async: false,
  renderer: {
    // Roh-HTML wird nicht interpretiert, sondern als Text angezeigt.
    html(token: Tokens.HTML | Tokens.Tag) {
      return escapeHtml(token.text);
    },
    // Bilder werden zu Links (externe Bilder lädt der Launcher nicht).
    image(token: Tokens.Image) {
      const label = escapeHtml(token.text || token.href);
      return isSafeLink(token.href) ? `<a href="${escapeHtml(token.href)}">${label}</a>` : label;
    },
    link(token: Tokens.Link) {
      const text = this.parser.parseInline(token.tokens);
      if (!isSafeLink(token.href)) return text;
      const title = token.title ? ` title="${escapeHtml(token.title)}"` : "";
      return `<a href="${escapeHtml(token.href)}"${title}>${text}</a>`;
    },
  },
});

const ALLOWED_TAGS = [
  "p", "br", "hr", "strong", "em", "del", "code", "pre", "blockquote",
  "ul", "ol", "li", "a", "h1", "h2", "h3", "h4", "h5", "h6",
  "table", "thead", "tbody", "tr", "th", "td", "input",
];

export function renderMarkdown(src: string | null | undefined): string {
  if (!src) return "";
  const html = md.parse(src) as string;
  return DOMPurify.sanitize(html, {
    ALLOWED_TAGS,
    ALLOWED_ATTR: ["href", "title", "type", "checked", "disabled", "align"],
    ALLOWED_URI_REGEXP: /^(?:https?:|mailto:)/i,
  });
}
