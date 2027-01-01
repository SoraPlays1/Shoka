import { api, type BrowseEntry, type Genres } from "./api";
import { app, errorCode, errorText, siteOf } from "./app.svelte";
import { sift } from "./sift";
import type { Route } from "./trail";

export type Kind = "popular" | "latest" | "search";

/** How many titles to look at before waiting for the reader to scroll. */
const STEP = 12;
/** After this many steps without anything to show, the reader decides whether to go on. */
const DRY = 3;

/** What a source lists. It lives outside its page, so all of it is still there after opening a manga and coming back. */
export class Listing {
  readonly id: string;
  hasLatest = $state(false);
  kind = $state<Kind>("popular");
  text = $state("");
  genre = $state("");
  genres = $state.raw<Genres>({ groups: [], latest: false, search: false });
  items = $state<BrowseEntry[]>([]);
  loading = $state(false);
  /** What went wrong, if something did. */
  failed = $state("");
  /** Set if all that is needed is passing this site's check. */
  site = $state("");
  noGenre = $state(false);
  /** Left out because the source doesn't say whether they're 18+, or because that couldn't be found out. */
  unsaid = $state(0);
  unchecked = $state.raw<BrowseEntry[]>([]);
  /** Goes up with every step, so that the page can ask for another one if there is still room. */
  steps = $state(0);
  /** Titles from the last page that haven't been gone through yet. */
  private queue = $state.raw<BrowseEntry[]>([]);
  private more = $state(true);
  private dry = $state(0);
  left = $derived(this.more || this.queue.length > 0);
  stuck = $derived(this.dry >= DRY);
  private page = 0;
  private seen = new Set<string>();
  private ticket = 0;
  private clean: boolean | null = null;

  constructor({ id, hasLatest, query = "", genre = "" }: Extract<Route, { page: "source" }>) {
    this.id = id;
    this.hasLatest = hasLatest ?? false;
    if (hasLatest === undefined) {
      const find = async () => (this.hasLatest = (await api.sources()).some((s) => s.id === id && s.has_latest));
      find().catch(() => {});
    }
    this.start(query ? "search" : "popular", query, genre);
  }

  private start(kind: Kind, text: string, genre: string) {
    this.ticket++;
    Object.assign(this, { kind, text, genre });
    this.items = [];
    this.queue = [];
    this.unchecked = [];
    this.seen = new Set();
    this.unsaid = this.page = this.dry = 0;
    this.more = true;
    this.loading = false;
    if (this.clean !== app.hideAdult) {
      this.clean = app.hideAdult;
      this.genres = { groups: [], latest: false, search: false };
      this.loadGenres();
    }
    this.next();
  }
  show(kind: "popular" | "latest") {
    this.start(kind, "", this.genre);
  }
  search(text: string) {
    this.start(text ? "search" : "popular", text, text && !this.genres.search ? "" : this.genre);
  }
  pick(genre: string) {
    const text = genre && !this.genres.search ? "" : this.text;
    this.start(text ? "search" : this.kind === "latest" && (!genre || this.genres.latest) ? "latest" : "popular", text, genre);
  }
  /** For when the reader comes back, perhaps from changing what they want to see. */
  reopen() {
    if (this.clean !== app.hideAdult) this.start(this.kind, this.text, this.genre);
  }

  private async loadGenres() {
    const clean = this.clean;
    // Without them there is nothing to choose from, which is no reason to bother the reader.
    const genres = await api.genres(this.id).catch(() => null);
    if (genres && clean === this.clean) this.genres = genres;
  }

  async next() {
    if (this.loading || !this.left) return;
    this.loading = true;
    this.failed = this.site = "";
    this.noGenre = false;
    const mine = this.ticket;
    const stopped = () => mine !== this.ticket;
    const before = this.items.length;
    try {
      if (!this.queue.length) {
        const result = await api.browse(this.id, this.kind, this.text, this.genre, this.page + 1);
        if (stopped()) return;
        this.page++;
        this.more = result.has_next;
        this.unsaid += result.unsaid;
        this.queue = result.items.filter((i) => !this.seen.has(i.key) && this.seen.add(i.key));
        // Some sources only know their genres once something has been fetched from them.
        if (!this.genres.groups.length && this.page < 3) this.loadGenres();
      }
      const show = (i: BrowseEntry) => this.items.push(i);
      const result = await sift(this.queue, (i) => api.lookAt(this.id, i), show, { wanted: STEP, stopped, fatal: (e) => !!siteOf(e) });
      if (stopped()) return;
      this.queue = result.rest;
      this.unsaid += result.unsaid;
      this.unchecked = [...this.unchecked, ...result.failed];
      if (result.error) throw result.error;
    } catch (e) {
      if (stopped()) return;
      this.site = siteOf(e);
      this.noGenre = errorCode(e) === "no_genre";
      this.failed = errorText(e);
    } finally {
      if (!stopped()) {
        this.loading = false;
        this.dry = this.items.length > before ? 0 : this.dry + 1;
        this.steps++;
      }
    }
  }
  checkAgain() {
    this.queue = [...this.unchecked, ...this.queue];
    this.unchecked = [];
    this.next();
  }
  goOn() {
    this.dry = 0;
    this.next();
  }
}
