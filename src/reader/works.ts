import { api, pageUrl, type Reading, type ReadingMode } from "../lib/api";
import { app } from "../lib/app.svelte";
import type { Key } from "../lib/i18n.svelte";
import type { Route } from "../lib/trail";

/** What can be read from here next. */
export interface Part {
  name: string;
  route: Route;
}

/** Anything that is read page by page: a chapter of a manga, or a comic. */
export interface Work {
  title: string;
  subtitle: string;
  /** What the reader has finished at its end. */
  name: string;
  /** For Discord, which already shows the title. */
  place: string;
  reading: Omit<Reading, "line">;
  mode: ReadingMode;
  previous?: Part;
  next?: Part;
  /** `last` is for when there is no next one, and left out if there can't be one. */
  words: { next: Key; previous: Key; last?: Key };
  /** How many pages there are, and which one to begin on. */
  start: () => Promise<{ count: number; page: number }>;
  url: (page: number, retry?: number) => string;
  save: (page: number, count: number) => Promise<void>;
  setMode: (mode: ReadingMode) => Promise<void>;
}

export type WorkRoute = Extract<Route, { page: "read-manga" | "read-comic" }>;
export const openWork = (route: WorkRoute) => (route.page === "read-comic" ? openComic(route.id) : openChapter(route.manga, route.chapter));

async function openChapter(mangaId: number, id: number): Promise<Work> {
  const { manga, chapters } = await api.manga(mangaId);
  const at = chapters.findIndex((c) => c.id === id);
  const chapter = at < 0 ? undefined : chapters[at];
  const part = (c: (typeof chapters)[number] | undefined): Part | undefined => c && { name: c.name, route: { page: "read-manga", manga: mangaId, chapter: c.id } };
  return {
    title: manga.title,
    subtitle: chapter?.name ?? "",
    name: chapter?.name ?? "",
    place: chapter?.name ?? "",
    reading: { manga: mangaId },
    mode: manga.reading_mode ?? app.mangaView.mode,
    previous: part(chapters[at - 1]),
    next: part(chapters[at + 1]),
    words: { next: "nextChapter", previous: "previousChapter", last: "lastChapter" },
    async start() {
      const count = await api.pageCount(id);
      return { count, page: chapter && !chapter.read ? Math.min(chapter.last_page, count - 1) : 0 };
    },
    url: (page, retry) => pageUrl("page", id, page, retry),
    save: (page, count) => api.saveChapterProgress(id, page, count),
    setMode: (mode) => api.setReadingMode(mangaId, mode),
  };
}

async function openComic(id: number): Promise<Work> {
  const comic = await api.openComic(id);
  const part = (c: typeof comic.next): Part | undefined => (c ? { name: c.title, route: { page: "read-comic", id: c.id } } : undefined);
  return {
    title: comic.title,
    subtitle: "",
    name: comic.title,
    place: comic.series && comic.title,
    reading: { comic: id },
    mode: comic.reading_mode ?? "ltr",
    previous: part(comic.previous),
    next: part(comic.next),
    words: { next: "nextComic", previous: "previousComic", last: comic.series ? "lastComic" : undefined },
    start: async () => ({ count: comic.pages, page: comic.page }),
    url: (page, retry) => pageUrl("comic", id, page, retry),
    save: (page, count) => api.saveComicProgress(id, page, count),
    setMode: (mode) => api.setComicMode(id, mode),
  };
}
