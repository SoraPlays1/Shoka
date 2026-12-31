import { api, type BrowseEntry, type Source } from "./api";
import { errorText } from "./app.svelte";

/** Enough to be quick without flooding the reader's connection. */
const AT_ONCE = 6;

/** One search across many sources. It lives outside its page, so the results are still there after opening a manga and coming back. */
class Everywhere {
  /** What the results are for. Empty shows what's popular. */
  query = $state("");
  asked = $state<Source[]>([]);
  answered = $state(0);
  /** In the order they answered, so nothing moves once it's on screen. */
  found = $state<{ source: Source; items: BrowseEntry[]; more: boolean }[]>([]);
  failed = $state<{ source: Source; text: string }[]>([]);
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
    this.ask(sources);
  }

  retry() {
    const sources = this.failed.map((f) => f.source);
    this.answered -= sources.length;
    this.failed = [];
    this.ask(sources);
  }

  private ask(sources: Source[]) {
    const ticket = ++this.ticket;
    const waiting = [...sources];
    const query = this.query;
    const askNext = async () => {
      const source = waiting.shift();
      if (!source || ticket !== this.ticket) return;
      const result = await api.browse(source.id, query ? "search" : "popular", query, 1).catch((e) => errorText(e));
      if (ticket !== this.ticket) return;
      if (typeof result === "string") this.failed.push({ source, text: result });
      else if (result.items.length) this.found.push({ source, items: [...new Map(result.items.map((i) => [i.key, i])).values()], more: result.has_next });
      this.answered++;
      await askNext();
    };
    for (let i = 0; i < AT_ONCE; i++) askNext();
  }
}

export const everywhere = new Everywhere();
