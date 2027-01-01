import { api, type BrowseEntry, type Genres, type Source } from "./api";
import { app, errorText, siteOf } from "./app.svelte";
import { countGenres, findGenre } from "./genres";
import { sift } from "./sift";

/** Enough to be quick without flooding the reader's connection. */
const AT_ONCE = 6;
/** One row on a wide screen. */
const ROW = 14;

/** One search across many sources. It lives outside its page, so the results are still there after opening a manga and coming back. */
class Everywhere {
  /** What the results are for. Empty shows what's popular. */
  query = $state("");
  genre = $state("");
  /** The sources the reader wants, of which only the ones that can list the chosen genre are asked. */
  wanted = $state.raw<Source[]>([]);
  asked = $state<Source[]>([]);
  answered = $state(0);
  /** In the order they answered, so nothing moves once it's on screen. */
  found = $state<{ source: Source; items: BrowseEntry[]; more: boolean }[]>([]);
  /** `site` is set if its check has to be passed first. */
  failed = $state<{ source: Source; text: string; site: string }[]>([]);
  /** Whether 18+ titles were left out. */
  clean = false;
  private preparing = $state(false);
  busy = $derived(this.preparing || this.answered < this.asked.length);
  scroll = 0;
  private ticket = 0;

  private genres = $state.raw(new Map<string, Genres>());
  /** Of all wanted sources. The ones that several have come first, as some sites have hundreds of their own. */
  genreGroups = $derived.by(() => {
    // One extension can bring the same site in many languages, which then still counts as one.
    const sites = Object.groupBy(this.wanted, (s) => s.name.replace(/ \([^()]*\)$/, ""));
    const counted = countGenres(Object.values(sites).map((list = []) => list.flatMap((s) => this.genres.get(s.id)?.groups.flatMap((g) => g.genres) ?? [])));
    const names = (shared: boolean) => counted.filter((g) => g.count > 1 === shared).map((g) => g.name);
    return { shared: names(true), others: names(false) };
  });

  async search(query: string, sources: Source[], genre = this.genre) {
    const ticket = ++this.ticket;
    if (this.clean !== app.hideAdult) this.genres = new Map();
    Object.assign(this, { query, genre, wanted: sources, asked: [], answered: 0, found: [], failed: [], scroll: 0, clean: app.hideAdult });
    const known = this.loadGenres();
    this.preparing = !!genre;
    if (genre) {
      await known;
      if (ticket !== this.ticket) return;
      this.preparing = false;
      sources = sources.filter((s) => {
        const genres = this.genres.get(s.id);
        return genres && (!query || genres.search) && findGenre(genres.groups, genre);
      });
    }
    this.asked = sources;
    this.ask(sources, ticket);
  }

  /** Asks the sources for their genres. Some only know them once something has been fetched from them, so those are asked again. */
  async loadGenres() {
    const clean = this.clean;
    const missing = this.wanted.filter((s) => !this.genres.get(s.id)?.groups.length);
    const found = await Promise.all(missing.map(async (s) => [s.id, await api.genres(s.id).catch(() => null)] as const));
    if (clean !== this.clean) return;
    this.genres = new Map([...this.genres, ...found.filter((f): f is [string, Genres] => !!f[1])]);
  }

  /** Asks the ones that failed again, or just one of them. */
  retry(only?: Source) {
    const again = this.failed.filter((f) => !only || f.source.id === only.id);
    this.failed = this.failed.filter((f) => !again.includes(f));
    this.answered -= again.length;
    this.ask(again.map((f) => f.source), this.ticket);
  }

  private async ask(sources: Source[], ticket: number) {
    const waiting = [...sources];
    const { query, genre } = this;
    const stopped = () => ticket !== this.ticket;
    const askNext = async () => {
      const source = waiting.shift();
      if (!source || stopped()) return;
      let row: (typeof this.found)[number] | undefined;
      const show = (item: BrowseEntry) => {
        // Through the list, so that what is added later shows up too.
        row ??= this.found[this.found.push({ source, items: [], more: false }) - 1];
        row.items.push(item);
      };
      try {
        const result = await api.browse(source.id, query ? "search" : "popular", query, genre, 1);
        const items = [...new Map(result.items.map((i) => [i.key, i])).values()];
        if (stopped()) return;
        const { rest, error } = await sift(items, (i) => api.lookAt(source.id, i), show, { wanted: ROW, atOnce: 3, stopped, fatal: (e) => !!siteOf(e) });
        if (stopped()) return;
        if (row) row.more = result.has_next || rest.length > 0;
        else if (error) throw error;
      } catch (e) {
        if (stopped()) return;
        this.failed.push({ source, text: errorText(e), site: siteOf(e) });
      }
      this.answered++;
      await askNext();
    };
    await Promise.all(Array.from({ length: AT_ONCE }, askNext));
    if (!stopped()) this.loadGenres();
  }
}

export const everywhere = new Everywhere();
