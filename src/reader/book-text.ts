/** Turning a book's own files into something safe to show, and finding text in them. */

export interface Match {
  /** Where the match starts, counted in characters from the start of the chapter's text. */
  place: number;
  length: number;
  before: string;
  hit: string;
  after: string;
}

const HTML_ONLY_ENTITY = /&(?!(?:amp|lt|gt|quot|apos);)([a-z][a-z0-9]*);/gi;

/** Books are written in strict XHTML, but plenty of them aren't quite. */
export function parsePage(text: string): Document {
  const decoder = document.createElement("textarea");
  const plain = text.replace(HTML_ONLY_ENTITY, (entity) => {
    decoder.innerHTML = entity;
    return decoder.value === entity ? "" : decoder.value;
  });
  const strict = new DOMParser().parseFromString(plain, "application/xhtml+xml");
  if (!strict.querySelector("parsererror") && strict.querySelector("body")) return strict;
  // HTML has no self-closing tags apart from a few, so <a id="x"/> would swallow the rest of the page.
  const opened = text.replace(/<(a|b|div|em|i|p|script|span|strong|style|title)\b([^>]*)\/>/gi, "<$1$2></$1>");
  return new DOMParser().parseFromString(opened, "text/html");
}

const NEVER = "script, iframe, object, embed, frame, frameset, applet, base, form, meta[http-equiv], link:not([rel~=stylesheet])";

const BLOCKS = "p, div, h1, h2, h3, h4, h5, h6, li, dt, dd, td, th, blockquote, figcaption";

/** Removes everything that could run or reach the internet, and points links at files inside the book. */
export function makeSafe(doc: Document, path: string, fileUrl: (path: string) => string) {
  doc.querySelectorAll(NEVER).forEach((el) => el.remove());
  for (const el of doc.querySelectorAll("*")) {
    for (const attr of [...el.attributes]) {
      const name = attr.localName.toLowerCase();
      if (name.startsWith("on") || name === "srcset" || name === "autoplay") {
        el.removeAttributeNode(attr);
      } else if (name === "src" || name === "poster" || (name === "href" && el.localName !== "a")) {
        const inside = insideBook(attr.value, path);
        if (attr.value.startsWith("data:image/") || (name === "href" && attr.value.startsWith("#"))) continue;
        if (inside) attr.value = fileUrl(inside.path);
        else el.removeAttributeNode(attr);
      }
    }
    if (el.localName === "link") el.setAttribute("crossorigin", "anonymous");
  }
  // Many books leave no space between a heading and its first line, which would run their words together in searches and bookmarks.
  doc.querySelectorAll(BLOCKS).forEach((el) => el.append("\n"));
}

/** Resolves a link in the file at `path`. Null when it leads out of the book. */
export function insideBook(href: string, path: string): { path: string; fragment: string } | null {
  if (/^[a-z][a-z0-9+.-]*:|^\/\//i.test(href)) return null;
  try {
    const url = new URL(href, `http://book/${path.split("/").map(encodeURIComponent).join("/")}`);
    return { path: decodeURIComponent(url.pathname.slice(1)), fragment: decodeURIComponent(url.hash.slice(1)) };
  } catch {
    return null;
  }
}

/** Every piece of text in the page, in order. Places in a book are counted through these. */
export function textNodes(body: Element): Text[] {
  const walker = body.ownerDocument.createTreeWalker(body, NodeFilter.SHOW_TEXT, (node) => {
    const parent = node.parentElement?.localName;
    return parent === "style" || parent === "title" ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT;
  });
  const out: Text[] = [];
  while (walker.nextNode()) out.push(walker.currentNode as Text);
  return out;
}

const SAME_LETTER: Record<string, string> = { ٱ: "ا", ى: "ي", ة: "ه", "’": "'", "‘": "'", "“": '"', "”": '"', "\u00a0": " ", "\n": " ", "\t": " ", "\r": " " };

/**
 * Evens out differences people don't type when searching: capitals, accents, Arabic vowel marks and
 * letter variants, and repeated spaces. `at[i]` is where folded character `i` came from.
 */
export function fold(text: string): { text: string; at: number[] } {
  let out = "";
  const at: number[] = [];
  let index = 0;
  for (const char of text) {
    const plain = char.normalize("NFD").replace(/[\p{M}\u0640\u00ad]/gu, "").toLowerCase();
    for (const c of plain) {
      const letter = SAME_LETTER[c] ?? c;
      if (letter === " " && out.endsWith(" ")) continue;
      out += letter;
      for (let i = 0; i < letter.length; i++) at.push(index);
    }
    index += char.length;
  }
  at.push(index);
  return { text: out, at };
}

export function findIn(text: string, query: string, limit = 200): Match[] {
  const needle = fold(query).text.trim();
  if (!needle) return [];
  const hay = fold(text);
  const out: Match[] = [];
  const tidy = (s: string) => s.replace(/\s+/g, " ");
  for (let i = hay.text.indexOf(needle); i >= 0 && out.length < limit; i = hay.text.indexOf(needle, i + needle.length)) {
    const start = hay.at[i];
    // Up to the next letter, so marks sitting on the last letter are included.
    const end = hay.at[i + needle.length];
    out.push({
      place: start,
      length: end - start,
      before: tidy(text.slice(Math.max(0, start - 40), start)),
      hit: tidy(text.slice(start, end)),
      after: tidy(text.slice(end, end + 60)),
    });
  }
  return out;
}
