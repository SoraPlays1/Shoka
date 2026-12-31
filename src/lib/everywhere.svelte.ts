import { api, type BrowseEntry, type Source } from "./api";
import { app, errorText, siteOf } from "./app.svelte";
import { sift } from "./sift";

/** Enough to be quick without flooding the reader's connection. */
const AT_ONCE = 6;
/** One row on a wide screen. */
const ROW = 14;

/** One search across many sources. It lives outside its page, so the results are still there after opening a manga and coming back. */
class Everywhere {
  /** What the results are for. Empty shows what's popular. */
  query = $state("");
  asked = $state<Source[]>([]);
  answered = $state(0);
  /** In the order they answered, so nothing moves once it's on screen. */
  found = $state<{ source: Source; items: BrowseEntry[]; more: boolean }[]>([]);
  /** `site` is set if its check has to be passed first. */
  failed = $state<{ source: Source; text: string; site: string }[]>([]);
  /** Whether 18+ titles were left out. */
  clean = false;
  busy = $derived(this.answered < this.asked.length);
  scroll = 0;
  private ticket = 0;

  search(query: string, sources: Source[]) {
    this.query = query;
    this.asked = sources;
    this.answered = 0;
    this.found = [];
    this.failed = [];
    this.scroll = 0;
    this.clean = app.hideAdult;
    this.ask(sources, ++this.ticket);
  }

  /** Asks the ones that failed again, or just one of them. */
  retry(only?: Source) {
    const again = this.failed.filter((f) => !only || f.source.id === only.id);
    this.failed = this.failed.filter((f) => !again.includes(f));
    this.answered -= again.length;
    this.ask(again.map((f) => f.source), this.ticket);
  }

  private ask(sources: Source[], ticket: number) {
    const waiting = [...sources];
    const query = this.query;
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
        const result = await api.browse(source.id, query ? "search" : "popular", query, 1);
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
    for (let i = 0; i < AT_ONCE; i++) askNext();
  }
}

export const everywhere = new Everywhere();
