import { listen } from "@tauri-apps/api/event";
import { api, type AniListStatus, type AppError, type FileKind, type NewRelease, type OnlineEvent, type Reading } from "./api";
import { ask, asking } from "./ask.svelte";
import { fileWords } from "./file-words";
import { i18n, t, type Key } from "./i18n.svelte";
import { browsedIn, follow, type Route } from "./trail";

export interface BookView {
  layout: "pages" | "scroll";
  font: "book" | "serif" | "sans";
  size: number;
  spacing: number;
  margin: number;
  colors: "app" | "white" | "sepia" | "black";
}

export interface MangaView {
  mode: "rtl" | "ltr" | "vertical";
  double: boolean;
}

export interface LibraryView {
  mangaSort: "title" | "added" | "read" | "unread";
  bookSort: "title" | "author" | "added" | "read" | "series";
  comicSort: LibraryView["bookSort"];
  /** Empty for every language. */
  sourceLang: string;
  /** The same for searching every source at once, or null until the reader chooses. */
  searchLang: string | null;
}

export interface AutoScroll {
  on: boolean;
  every: number;
  unit: "seconds" | "minutes";
}

/** From this many gigabytes on, adding files asks first. */
const MANY_GIGABYTES = 2;

export interface Toast {
  id: number;
  text: string;
  bad: boolean;
}

class AppState {
  settings = $state<Record<string, string>>({});
  /** Routes are never changed, only replaced, so that pages can keep things by them. */
  trail = $state.raw<Route[]>([{ page: "manga" }]);
  /** Where the reader last was in Browse. */
  private browsed: Route[] | null = null;
  toasts = $state<Toast[]>([]);
  /** How many books or comics have been copied so far, while that goes on. */
  adding = $state<{ done: number; total: number } | null>(null);
  checking = $state<{ done: number; total: number } | null>(null);
  /** Goes up whenever downloads move, so pages showing them can reload. */
  downloadsTick = $state(0);
  /** Goes up whenever the library changes in the background. */
  libraryTick = $state(0);
  anilist = $state<AniListStatus | null>(null);
  /** Waiting for the reader to come back from their browser. */
  linking = $state(false);
  release = $state<NewRelease | null>(null);
  /** How far the new version's download is, or that it only needs a restart. */
  update = $state<{ done: number; total: number } | "ready" | null>(null);
  ready = $state(false);

  bookView = $state<BookView>({ layout: "pages", font: "book", size: 100, spacing: 1.6, margin: 56, colors: "app" });
  mangaView = $state<MangaView>({ mode: "rtl", double: false });
  libraryView = $state<LibraryView>({ mangaSort: "title", bookSort: "title", comicSort: "title", sourceLang: "", searchLang: null });
  autoScroll = $state<AutoScroll>({ on: false, every: 15, unit: "seconds" });
  /** Only until the reader opens something else to read. */
  autoScrollPaused = $state(false);
  /** Also only until then. `strip` is how much wider a vertical strip is made. */
  magnifier = $state({ on: false, strip: 1 });
  /** What is open in the reader, which sets it. Stays while going from one chapter to the next. */
  reading = $state.raw<Reading | null>(null);

  route = $derived(this.trail[this.trail.length - 1]);
  hideAdult = $derived(this.settings.hide_adult === "yes");
  showAdult = $derived(this.settings.show_adult === "yes" && !this.hideAdult);

  async start() {
    this.settings = await api.settings();
    i18n.use(this.settings.language === "ar" ? "ar" : "en");
    this.applyTheme();
    Object.assign(this.bookView, parse(this.settings.book_view));
    Object.assign(this.mangaView, parse(this.settings.manga_view));
    Object.assign(this.libraryView, parse(this.settings.library_view));
    Object.assign(this.autoScroll, parse(this.settings.auto_scroll));
    this.trail = parseTrail(this.settings.last_place) ?? this.trail;
    this.browsed = browsedIn(this.trail) ?? parseTrail(this.settings.last_browse);
    await listen<OnlineEvent>("online", ({ payload }) => this.onOnline(payload));
    await listen("anilist", () => this.loadAniList());
    await this.loadAniList();
    this.ready = true;

    api.anilistRefresh().catch(() => {});
    if (this.settings.local_manga_dir) {
      api
        .scanLocalManga()
        .then(() => this.libraryTick++)
        .catch(() => this.say(t("localFolderMissing"), true));
    }
    api.checkForChapters(true).catch(() => {});
    api.newRelease().then((r) => (this.release = r)).catch(() => {});
  }

  private onOnline(e: OnlineEvent) {
    if (e.type === "downloads") {
      this.downloadsTick++;
    } else if (e.type === "checking") {
      this.checking = { done: e.done, total: e.total };
    } else {
      this.checking = null;
      this.libraryTick++;
      if (e.new_chapters) this.say(t("foundChapters", { n: e.new_chapters }));
      if (e.failed) this.say(t("checkFailed", { n: e.failed }), true);
    }
  }

  /** Copies books or comics into the library and says how that went. Returns how many are new. */
  async addFiles(of: FileKind, paths: string[]): Promise<number> {
    const words = fileWords[of];
    try {
      const gigabytes = (await api.filesSize(of, paths)) / 1e9;
      if (gigabytes >= MANY_GIGABYTES && !(await ask({ title: t("addMany", { n: Math.round(gigabytes) }), text: t("addManyText"), yes: t("add") }))) return 0;
    } catch (e) {
      this.fail(e);
      return 0;
    }
    this.adding = { done: 0, total: 0 };
    try {
      const stop = await listen<[number, number]>("adding", ({ payload: [done, total] }) => (this.adding = { done, total }));
      const report = await api.addFiles(of, paths).finally(stop);
      if (report.added.length) this.say(t(words.added, { n: report.added.length }));
      if (report.duplicates) this.say(t(words.known, { n: report.duplicates }));
      for (const f of report.failed.slice(0, 4)) this.say(`${f.file}: ${codeText(f.code)}`, true);
      if (report.failed.length > 4) this.say(t("filesFailed", { n: report.failed.length - 4 }), true);
      if (!report.added.length && !report.duplicates && !report.failed.length) this.say(t(words.notFound), true);
      return report.added.length;
    } catch (e) {
      this.fail(e);
      return 0;
    } finally {
      this.adding = null;
      this.libraryTick++;
    }
  }

  private async loadAniList() {
    try {
      this.anilist = await api.anilistStatus();
    } catch (e) {
      this.fail(e);
    }
  }

  async linkAniList() {
    this.linking = true;
    try {
      const page = { lang: i18n.lang, rtl: i18n.rtl, done: t("anilistPageDone"), failed: t("anilistPageFailed") };
      if (!(await api.anilistLink(page))) return;
      await this.loadAniList();
    } catch (e) {
      return this.fail(e);
    } finally {
      this.linking = false;
    }
    const { account, off_manga, off_books } = this.anilist!;
    this.say(t("anilistLinked", { name: account?.name ?? "" }));
    if (!off_manga && !off_books) return;
    const answer = await ask({
      title: off_manga ? t("anilistAddOld", { n: off_manga }) : t("anilistAddOldBooks"),
      text: t(off_manga ? "anilistAddOldText" : "anilistAddOldBooksText"),
      yes: t("anilistAddThem"),
      no: t("notNow"),
    });
    if (answer) await api.anilistAddAll().catch((e) => this.fail(e));
  }

  /** Fetches the new version, then offers to restart into it. */
  async getUpdate() {
    const { version, url, installable } = this.release!;
    try {
      if (!installable) return await api.openLink(url);
      if (this.update !== "ready") {
        this.update = { done: 0, total: 1 };
        const stop = await listen<[number, number]>("update-progress", ({ payload: [done, total] }) => (this.update = { done, total }));
        await api.downloadUpdate().finally(stop);
        this.update = "ready";
        // The button stays, so there's no need to interrupt.
        if (this.route.page.startsWith("read-") || asking.question) return;
      }
      if (await ask({ title: t("updateReady", { version }), text: t("updateReadyText"), yes: t("updateRestart"), no: t("notNow") })) await api.installUpdate();
    } catch (e) {
      this.update = null;
      this.fail(e);
    }
  }

  go(route: Route) {
    this.autoScrollPaused = false;
    this.magnifier = { on: false, strip: 1 };
    this.reading = null;
    this.trail = follow(this.trail, route, this.browsed);
    this.rememberPlace();
  }

  /** Swaps the current page, as when moving on to the next chapter. */
  replace(route: Route) {
    this.trail = [...this.trail.slice(0, -1), route];
    this.rememberPlace();
  }

  back() {
    this.reading = null;
    this.trail = this.trail.length > 1 ? this.trail.slice(0, -1) : [{ page: "manga" }];
    this.rememberPlace();
  }

  private rememberPlace() {
    api.setSetting("last_place", JSON.stringify(this.trail)).catch(() => {});
    const browsed = browsedIn(this.trail);
    if (browsed && browsed.at(-1) !== this.browsed?.at(-1)) this.rememberBrowsed(browsed);
  }

  private rememberBrowsed(trail: Route[] | null) {
    this.browsed = trail;
    api.setSetting("last_browse", trail && JSON.stringify(trail)).catch(() => {});
  }

  /** Lets Browse open at its list again if the source it would open at is gone. */
  sourcesLeft(ids: string[]) {
    if (this.browsed?.some((r) => r.page === "source" && !ids.includes(r.id))) this.rememberBrowsed(null);
  }

  async set(key: string, value: string | null) {
    if (value === null) delete this.settings[key];
    else this.settings[key] = value;
    if (key === "language") i18n.use(value === "ar" ? "ar" : "en");
    if (key === "theme") this.applyTheme();
    // The last source may be one the reader doesn't want to see any more.
    if (key === "hide_adult" || key === "show_adult") this.rememberBrowsed(null);
    await api.setSetting(key, value);
  }

  saveView(which: "book" | "manga" | "library") {
    const value = { book: this.bookView, manga: this.mangaView, library: this.libraryView }[which];
    api.setSetting(`${which}_view`, JSON.stringify(value)).catch((e) => this.fail(e));
  }

  setAutoScroll(change: Partial<AutoScroll>) {
    Object.assign(this.autoScroll, change);
    api.setSetting("auto_scroll", JSON.stringify(this.autoScroll)).catch((e) => this.fail(e));
  }

  private applyTheme() {
    const theme = this.settings.theme;
    if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
    else delete document.documentElement.dataset.theme;
  }

  say(text: string, bad = false) {
    const id = Date.now() + Math.random();
    this.toasts.push({ id, text, bad });
    setTimeout(() => this.dismiss(id), bad ? 9000 : 4500);
  }

  dismiss(id: number) {
    this.toasts = this.toasts.filter((x) => x.id !== id);
  }

  fail(error: unknown) {
    this.say(errorText(error), true);
  }

  /** Opens a site so the reader can pass its check. Returns whether they did. */
  async passCheck(site: string) {
    try {
      return await api.passSiteCheck(site, t("siteCheckWindow"), navigator.userAgent);
    } catch (e) {
      this.fail(e);
      return false;
    }
  }

  /** Says what went wrong. If a site only wants its check passed, offers that instead, and returns whether to try again. */
  async recover(error: unknown) {
    const site = siteOf(error);
    if (!site) {
      this.fail(error);
      return false;
    }
    const answer = await ask({ title: t("siteCheck"), text: t("siteCheckText", { site }), yes: t("siteCheckOpen"), no: t("notNow") });
    return !!answer && this.passCheck(site);
  }
}

/** The site whose check has to be passed, if that is what the error is about. */
export const siteOf = (error: unknown): string => (error as AppError)?.site ?? "";

export function errorCode(error: unknown): string {
  return (error as AppError)?.code ?? "other";
}

export function codeText(code: string): string {
  const key = `error_${code}`;
  return i18n.has(key) ? t(key as Key) : t("error_other");
}

export function errorText(error: unknown): string {
  const code = errorCode(error);
  // What a source or the engine said is often the only clue, so pass it on.
  const detail = (error as AppError)?.detail?.split(": ").slice(1).join(": ");
  return ["source", "engine_start"].includes(code) && detail ? `${codeText(code)} (${detail})` : codeText(code);
}

function parse(json: string | undefined) {
  try {
    return json ? JSON.parse(json) : null;
  } catch {
    return null;
  }
}

function parseTrail(json: string | undefined): Route[] | null {
  const trail = parse(json);
  return Array.isArray(trail) && trail.length && trail.every((r) => r && typeof r.page === "string") ? trail : null;
}

export const app = new AppState();
