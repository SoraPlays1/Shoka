import { bookFileUrl, type OpenBook } from "../lib/api";
import type { BookView as Look } from "../lib/app.svelte";
import { findIn, insideBook, makeSafe, parsePage, textNodes, type Match } from "./book-text";

/** Where the reader is, in terms the interface can show. */
export interface Position {
  spine: number;
  /** Characters from the start of the chapter. Unlike a page number, it survives a change of font size. */
  place: number;
  page: number;
  pages: number;
  percent: number;
  finished: boolean;
}

export type Target = { place: number } | { fragment: string } | "start" | "end";

interface Events {
  moved: (p: Position) => void;
  tapped: (side: "left" | "right" | "middle") => void;
  key: (e: KeyboardEvent) => void;
  web: (url: string) => void;
}

const COLORS = {
  white: { bg: "#ffffff", ink: "#1a1a1a", link: "#a8351f" },
  sepia: { bg: "#f3e7cf", ink: "#43321f", link: "#8f3a1c" },
  black: { bg: "#101413", ink: "#c9d2ce", link: "#f0775d" },
};
const FONTS = {
  book: "",
  serif: `"Sitka Text", Georgia, "Traditional Arabic", "Noto Naskh Arabic", "Yu Mincho", serif`,
  sans: `"Segoe UI Variable Text", "Segoe UI", "Noto Sans Arabic", "Yu Gothic UI", sans-serif`,
};

export function colorsFor(look: Look) {
  if (look.colors !== "app") return COLORS[look.colors];
  const style = getComputedStyle(document.documentElement);
  const read = (name: string) => style.getPropertyValue(name).trim();
  return { bg: read("--panel"), ink: read("--ink"), link: read("--accent") };
}

/**
 * Shows one chapter at a time in a frame where the book's own scripts can never run, cut into pages
 * with CSS columns. Pages run along x, or along y for books written in vertical lines.
 */
export class BookView {
  private frame = document.createElement("iframe");
  private style!: HTMLStyleElement;
  private nodes: Text[] = [];
  private starts: number[] = [];
  private length = 0;
  private spine = -1;
  private page = 0;
  private pages = 1;
  private place = 0;
  private vertical = false;
  private rtl = false;
  private loading = 0;
  private resizer: ResizeObserver;
  private scrollTimer = 0;
  private endPulls = 0;

  constructor(
    private host: HTMLElement,
    private book: OpenBook,
    private look: Look,
    private on: Events,
  ) {
    this.frame.setAttribute("sandbox", "allow-same-origin");
    this.frame.title = book.title;
    this.frame.style.cssText = "display:block;width:100%;height:100%;border:0;background:transparent";
    host.append(this.frame);
    let size = "";
    this.resizer = new ResizeObserver(() => {
      const now = `${host.clientWidth}x${host.clientHeight}`;
      if (size && size !== now && this.spine >= 0) this.arrange({ place: this.place });
      size = now;
    });
    this.resizer.observe(host);
  }

  destroy() {
    this.loading++;
    this.resizer.disconnect();
    clearTimeout(this.scrollTimer);
    this.frame.remove();
  }

  private get doc() {
    return this.frame.contentDocument!;
  }
  private get scrolls() {
    return this.look.layout === "scroll";
  }

  async show(spine: number, target: Target) {
    spine = Math.max(0, Math.min(spine, this.book.spine.length - 1));
    if (spine !== this.spine && !(await this.load(spine))) return;
    this.arrange(target);
  }

  /** Follows a link or a contents entry to another file in the book. */
  async follow(path: string, fragment: string) {
    const spine = this.book.spine.findIndex((s) => s.path === path);
    if (spine >= 0) await this.show(spine, fragment ? { fragment } : "start");
  }

  setLook(look: Look) {
    this.look = look;
    if (this.spine >= 0) this.arrange({ place: this.place });
  }

  async next() {
    if (this.scrolls) {
      if (!this.atScrollEnd()) return this.scrollByScreen(1);
    } else if (this.page < this.pages - 1) {
      return this.turnTo(this.page + 1);
    }
    if (this.spine < this.book.spine.length - 1) await this.show(this.spine + 1, "start");
  }

  async previous() {
    if (this.scrolls) {
      if (this.scrollPosition() > 2) return this.scrollByScreen(-1);
    } else if (this.page > 0) {
      return this.turnTo(this.page - 1);
    }
    if (this.spine > 0) await this.show(this.spine - 1, "end");
  }

  /** Moves to a point in the whole book, from 0 to 1. */
  async goToPercent(percent: number) {
    const total = this.book.spine.reduce((sum, s) => sum + s.size, 0);
    let left = percent * total;
    let spine = 0;
    while (spine < this.book.spine.length - 1 && left >= this.book.spine[spine].size) left -= this.book.spine[spine++].size;
    if (spine !== this.spine && !(await this.load(spine))) return;
    this.arrange({ place: Math.floor((left / this.book.spine[spine].size) * this.length) });
  }

  /** The words at the top of the page, to recognise a bookmark by. */
  excerpt() {
    const i = this.nodeAt(this.place);
    let text = this.nodes[i]?.data.slice(this.place - this.starts[i]) ?? "";
    for (let n = i + 1; n < this.nodes.length && text.length < 140; n++) text += this.nodes[n].data;
    return text.replace(/\s+/g, " ").trim().slice(0, 90);
  }

  async *search(query: string): AsyncGenerator<{ spine: number; matches: Match[] }> {
    for (let spine = 0; spine < this.book.spine.length; spine++) {
      const doc = await this.read(spine);
      const matches = findIn(textNodes(doc.body).map((n) => n.data).join(""), query);
      if (matches.length) yield { spine, matches };
    }
  }

  mark(place: number, length: number) {
    // Highlights live beside the page rather than in it, so places don't shift.
    const view = this.frame.contentWindow as (Window & typeof globalThis) | null;
    if (!view?.CSS?.highlights || !view.Highlight) return;
    const range = this.doc.createRange();
    const a = this.nodeAt(place);
    const b = this.nodeAt(place + length - 1);
    if (!this.nodes[a] || !this.nodes[b]) return;
    range.setStart(this.nodes[a], place - this.starts[a]);
    range.setEnd(this.nodes[b], Math.min(this.nodes[b].length, place + length - this.starts[b]));
    view.CSS.highlights.set("found", new view.Highlight(range));
  }

  private async read(spine: number) {
    const path = this.book.spine[spine].path;
    const response = await fetch(bookFileUrl(this.book.id, path));
    if (!response.ok) throw { code: await response.text(), detail: "" };
    const doc = parsePage(await response.text());
    makeSafe(doc, path, (p) => bookFileUrl(this.book.id, p));
    return doc;
  }

  private async load(spine: number) {
    const ticket = ++this.loading;
    const source = await this.read(spine);
    if (ticket !== this.loading) return false;

    this.frame.style.visibility = "hidden";
    await new Promise<void>((done) => {
      this.frame.onload = () => done();
      this.frame.srcdoc = "<!doctype html><title></title>";
    });
    if (ticket !== this.loading) return false;
    const doc = this.doc;
    doc.replaceChild(doc.adoptNode(source.documentElement), doc.documentElement);
    if (!doc.documentElement.lang && this.book.language) doc.documentElement.lang = this.book.language;
    this.style = doc.createElement("style");
    (doc.querySelector("head") ?? doc.documentElement).append(this.style);

    await this.ready(doc);
    if (ticket !== this.loading) return false;
    this.loosenFontSizes(doc);
    this.nodes = textNodes(doc.body);
    this.starts = [];
    this.length = 0;
    for (const node of this.nodes) {
      this.starts.push(this.length);
      this.length += node.length;
    }
    this.spine = spine;
    this.listen(doc);
    return true;
  }

  /** Waits for styles, fonts and pictures, because all of them change where pages break. */
  private async ready(doc: Document) {
    const loaded = (el: Element) => new Promise((done) => ["load", "error"].forEach((e) => el.addEventListener(e, done, { once: true })));
    const waiting: Promise<unknown>[] = [];
    doc.querySelectorAll<HTMLLinkElement>("link[rel~=stylesheet]").forEach((el) => el.sheet || waiting.push(loaded(el)));
    doc.querySelectorAll("img").forEach((el) => el.complete || waiting.push(loaded(el)));
    const limit = new Promise((done) => setTimeout(done, 4000));
    await Promise.race([Promise.all(waiting).then(() => doc.fonts.ready), limit]);
  }

  /** Font sizes fixed in pixels or points would ignore the reader's size setting, so make them relative. */
  private loosenFontSizes(doc: Document) {
    const visit = (rules: CSSRuleList) => {
      for (const rule of rules) {
        if ("style" in rule) {
          const style = rule.style as CSSStyleDeclaration;
          const size = /^([\d.]+)(px|pt)$/.exec(style.fontSize);
          if (size) style.fontSize = `${(Number(size[1]) * (size[2] === "pt" ? 4 / 3 : 1)) / 16}rem`;
          if (/(px|pt)$/.test(style.lineHeight)) style.lineHeight = "";
        }
        if ("cssRules" in rule) visit(rule.cssRules as CSSRuleList);
        if ("styleSheet" in rule && rule.styleSheet) visitSheet(rule.styleSheet as CSSStyleSheet);
      }
    };
    const visitSheet = (sheet: CSSStyleSheet) => {
      try {
        visit(sheet.cssRules);
      } catch {
        // A stylesheet that failed to load has no rules to read.
      }
    };
    for (const sheet of doc.styleSheets) visitSheet(sheet);
  }

  private arrange(target: Target) {
    const { doc, look } = this;
    const width = this.host.clientWidth;
    const height = this.host.clientHeight;
    const colors = colorsFor(look);
    const font = FONTS[look.font];
    const top = Math.min(look.margin, 44);

    const base = `
      html { font-size: ${(16 * look.size) / 100}px !important; height: 100% !important; margin: 0 !important; padding: 0 !important; background: ${colors.bg} !important; }
      body { color: ${colors.ink} !important; background: none !important; box-sizing: border-box !important; max-width: none !important; min-width: 0 !important;
             margin: 0 !important; line-height: ${look.spacing} !important; overflow-wrap: break-word; ${font ? `font-family: ${font} !important;` : ""} }
      body * { ${look.colors === "white" ? "" : "color: inherit !important; background-color: transparent !important; border-color: currentColor;"} ${font ? "font-family: inherit !important;" : ""} }
      p, li, blockquote, dd { line-height: inherit !important; }
      body a[href] { color: ${colors.link} !important; }
      img, svg, video { max-width: 100% !important; max-height: ${height - top * 2}px !important; object-fit: contain; break-inside: avoid; }
      h1, h2, h3, h4 { break-after: avoid; }
      ::highlight(found) { background: #f5c542; color: #111; }`;
    this.style.textContent = base;
    const direction = getComputedStyleOf(doc.body);
    this.vertical = direction.writingMode.startsWith("vertical");
    this.rtl = direction.direction === "rtl" || direction.writingMode === "vertical-rl";
    doc.body.style.transform = "";

    if (this.scrolls) {
      const side = Math.max(look.margin, (width - 760) / 2);
      this.style.textContent += this.vertical
        ? `html { overflow: auto hidden !important; } body { height: 100% !important; width: max-content !important; padding: ${top}px ${look.margin}px !important; }`
        : `html { overflow: hidden auto !important; } body { height: auto !important; min-height: 100%; padding: ${top}px ${side}px 30vh !important; }`;
      this.pages = 1;
      this.page = 0;
    } else {
      const two = !this.vertical && width >= 1000;
      const side = two || this.vertical ? look.margin : Math.max(look.margin, (width - 720) / 2);
      const column = this.vertical ? height - top * 2 : two ? width / 2 - side * 2 : width - side * 2;
      this.style.textContent += `
        html { overflow: hidden !important; }
        body { width: ${width}px !important; height: ${height}px !important; padding: ${top}px ${side}px !important;
               column-width: ${column}px !important; column-count: auto !important; column-gap: ${(this.vertical ? top : side) * 2}px !important; column-fill: auto !important; }`;
      const extent = this.vertical ? doc.body.scrollHeight : doc.body.scrollWidth;
      this.pages = Math.max(1, Math.ceil((extent - 4) / (this.vertical ? height : width)));
    }

    const place = target === "start" ? 0 : target === "end" ? this.length : "place" in target ? target.place : this.placeOf(target.fragment);
    if (this.scrolls) {
      const offset = target === "end" ? Infinity : place > 0 ? this.offsetOf(place) : 0;
      this.scrollTo(offset);
      this.place = target === "end" ? this.firstPlaceFrom(this.scrollPosition()) : place;
      this.report();
    } else {
      this.page = target === "end" ? this.pages - 1 : place > 0 ? this.pageOf(place) : 0;
      this.turnTo(this.page, target === "end" ? undefined : place);
    }
    this.frame.style.visibility = "";
  }

  private turnTo(page: number, place?: number) {
    this.page = Math.max(0, Math.min(page, this.pages - 1));
    const shift = this.vertical ? -this.page * this.host.clientHeight : this.page * this.host.clientWidth * (this.rtl ? 1 : -1);
    this.doc.body.style.transform = this.vertical ? `translateY(${shift}px)` : `translateX(${shift}px)`;
    this.place = place ?? this.firstPlaceFrom(this.page);
    this.report();
  }

  private report() {
    const total = this.book.spine.reduce((sum, s) => sum + s.size, 0);
    const before = this.book.spine.slice(0, this.spine).reduce((sum, s) => sum + s.size, 0);
    const atEnd = this.scrolls ? this.atScrollEnd() : this.page === this.pages - 1;
    const finished = atEnd && this.spine === this.book.spine.length - 1;
    const through = this.length ? this.place / this.length : 0;
    this.on.moved({
      spine: this.spine,
      place: this.place,
      page: this.page,
      pages: this.pages,
      percent: finished ? 1 : (before + through * this.book.spine[this.spine].size) / total,
      finished,
    });
  }

  /** The text node containing a place. */
  private nodeAt(place: number) {
    let low = 0;
    let high = this.nodes.length - 1;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (this.starts[mid] <= place) low = mid;
      else high = mid - 1;
    }
    return low;
  }

  private rectOf(node: number, from: number, to: number) {
    const range = this.doc.createRange();
    range.setStart(this.nodes[node], from);
    range.setEnd(this.nodes[node], to);
    return range.getClientRects();
  }

  /** How far along the chapter a box is: a page number, or pixels when scrolling. */
  private along(rect: DOMRect) {
    const body = this.doc.body.getBoundingClientRect();
    if (this.scrolls) return this.vertical ? body.right - rect.right : rect.top - body.top;
    if (this.vertical) return Math.floor((rect.top - body.top + 1) / this.host.clientHeight);
    const from = this.rtl ? body.right - rect.right : rect.left - body.left;
    return Math.floor((from + 1) / this.host.clientWidth);
  }

  private offsetOf(place: number) {
    for (let node = this.nodeAt(Math.min(place, this.length - 1)); node < this.nodes.length; node++) {
      const from = Math.max(0, Math.min(place - this.starts[node], this.nodes[node].length - 1));
      const rect = this.rectOf(node, from, this.nodes[node].length)[0];
      if (rect) return this.along(rect);
    }
    return 0;
  }

  private pageOf(place: number) {
    return Math.max(0, Math.min(this.offsetOf(place), this.pages - 1));
  }

  /** The first character at or after a page, or a scroll position. */
  private firstPlaceFrom(position: number) {
    if (position <= 0) return 0;
    let low = 0;
    let high = this.nodes.length - 1;
    // Boxes of text nodes are in reading order, so search by halves. Unseen nodes borrow their neighbour's position.
    const endsBefore = (node: number) => {
      for (let n = node; n >= 0; n--) {
        const rects = this.rectOf(n, 0, this.nodes[n].length);
        if (rects.length) return this.along(rects[rects.length - 1]) < position;
      }
      return true;
    };
    while (low < high) {
      const mid = (low + high) >> 1;
      if (endsBefore(mid)) low = mid + 1;
      else high = mid;
    }
    if (!this.nodes[low]) return 0;
    let from = 0;
    let to = this.nodes[low].length;
    while (from < to) {
      const mid = (from + to) >> 1;
      const rect = this.rectOf(low, mid, mid + 1)[0];
      if (!rect || this.along(rect) < position) from = mid + 1;
      else to = mid;
    }
    return Math.min(this.starts[low] + from, Math.max(0, this.length - 1));
  }

  private placeOf(fragment: string) {
    const el = this.doc.getElementById(fragment) ?? this.doc.getElementsByName(fragment)[0];
    if (!el) return 0;
    const after = this.nodes.findIndex((n) => el.contains(n) || el.compareDocumentPosition(n) & Node.DOCUMENT_POSITION_FOLLOWING);
    return after < 0 ? Math.max(0, this.length - 1) : this.starts[after];
  }

  private scrollPosition() {
    const root = this.doc.documentElement;
    return this.vertical ? Math.abs(root.scrollLeft) : root.scrollTop;
  }

  private scrollTo(offset: number) {
    const root = this.doc.documentElement;
    const far = Math.min(offset, 1e7);
    if (this.vertical) root.scrollLeft = this.rtl ? -far : far;
    else root.scrollTop = far;
  }

  private scrollByScreen(direction: 1 | -1) {
    const screen = this.vertical ? this.host.clientWidth : this.host.clientHeight;
    this.scrollTo(Math.max(0, this.scrollPosition() + direction * screen * 0.88));
  }

  private atScrollEnd() {
    const root = this.doc.documentElement;
    const room = this.vertical ? root.scrollWidth - root.clientWidth : root.scrollHeight - root.clientHeight;
    return this.scrollPosition() >= room - 2;
  }

  private listen(doc: Document) {
    let pressed = { x: 0, y: 0 };
    doc.addEventListener("pointerdown", (e) => (pressed = { x: e.clientX, y: e.clientY }));
    doc.addEventListener("click", (e) => {
      const link = (e.target as Element).closest?.("a[href]");
      if (link) {
        e.preventDefault();
        const href = link.getAttribute("href")!;
        const inside = insideBook(href, this.book.spine[this.spine].path);
        if (inside) this.follow(inside.path, inside.fragment);
        else if (/^https?:/i.test(href)) this.on.web(href);
        return;
      }
      // Selecting text is not a tap.
      const moved = Math.hypot(e.clientX - pressed.x, e.clientY - pressed.y) > 6;
      if (moved || doc.getSelection()?.toString()) return;
      const x = e.clientX / this.host.clientWidth;
      this.on.tapped(x < 0.3 ? "left" : x > 0.7 ? "right" : "middle");
    });
    doc.addEventListener("keydown", (e) => this.on.key(e));
    let turned = 0;
    doc.addEventListener(
      "wheel",
      (e) => {
        const down = e.deltaY > 0;
        if (!this.scrolls) {
          // One notch, one page: trackpads send dozens of these for a single swipe.
          if (e.timeStamp - turned < 220 || Math.abs(e.deltaY) < 8) return;
          turned = e.timeStamp;
          if (down) this.next();
          else this.previous();
        } else if (this.vertical) {
          this.scrollTo(Math.max(0, this.scrollPosition() + e.deltaY));
        } else {
          // Keep scrolling at the end of a chapter to go on to the next.
          this.endPulls = down && this.atScrollEnd() ? this.endPulls + Math.abs(e.deltaY) : 0;
          if (this.endPulls > 500) {
            this.endPulls = 0;
            this.next();
          }
        }
      },
      { passive: true },
    );
    doc.addEventListener("scroll", () => {
      if (!this.scrolls) {
        // The browser scrolls by itself when text is selected past the edge, which would misalign the pages.
        doc.documentElement.scrollTo(0, 0);
        return;
      }
      clearTimeout(this.scrollTimer);
      this.scrollTimer = window.setTimeout(() => {
        this.place = this.firstPlaceFrom(this.scrollPosition());
        this.report();
      }, 150);
    });
  }
}

function getComputedStyleOf(el: Element) {
  return el.ownerDocument.defaultView!.getComputedStyle(el);
}
