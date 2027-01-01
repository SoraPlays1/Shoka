import { invoke } from "@tauri-apps/api/core";

export type ReadingMode = "rtl" | "ltr" | "vertical";
export type GroupKind = "shelf" | "comic_shelf" | "category";
export type FileKind = "book" | "comic";

export interface AppError {
  code: string;
  detail: string;
  /** Set if all that is needed is passing this site's check. */
  site?: string | null;
}

export interface Group {
  id: number;
  name: string;
  count: number;
}

/** A book or a comic: one file that Shoka keeps its own copy of. */
export interface LibraryFile {
  id: number;
  title: string;
  author: string;
  series: string;
  series_index: number | null;
  language: string;
  cover: string | null;
  added_at: number;
  percent: number;
  finished: boolean;
  read_at: number | null;
  shelves: number[];
}

export interface Bookmark {
  id: number;
  spine: number;
  place: number;
  percent: number;
  excerpt: string;
  created_at: number;
}

export interface TocEntry {
  label: string;
  path: string;
  fragment: string;
  depth: number;
}

export interface OpenBook {
  id: number;
  title: string;
  author: string;
  language: string;
  rtl: boolean;
  spine: { path: string; size: number }[];
  toc: TocEntry[];
  at_spine: number;
  at_place: number;
  bookmarks: Bookmark[];
}

export interface Issue {
  id: number;
  title: string;
}

export interface OpenComic {
  id: number;
  title: string;
  series: string;
  reading_mode: ReadingMode | null;
  pages: number;
  page: number;
  previous: Issue | null;
  next: Issue | null;
}

export interface ImportReport {
  added: number[];
  duplicates: number;
  failed: { file: string; code: string }[];
}

export interface Manga {
  id: number;
  source_id: string;
  source_name: string;
  key: string;
  title: string;
  author: string;
  description: string;
  status: string;
  genres: string[];
  cover: string | null;
  in_library: boolean;
  added_at: number | null;
  refreshed_at: number | null;
  reading_mode: ReadingMode | null;
  chapters: number;
  unread: number;
  downloaded: number;
  read_at: number | null;
  categories: number[];
}

export interface Chapter {
  id: number;
  manga_id: number;
  key: string;
  name: string;
  number: number | null;
  scanlator: string;
  uploaded_at: number | null;
  found_at: number | null;
  last_page: number;
  page_count: number | null;
  read: boolean;
  downloaded: boolean;
  download_state: "queued" | "running" | "failed" | null;
}

export interface Update {
  manga_id: number;
  title: string;
  cover: string | null;
  chapter: Chapter;
}

export interface Download {
  chapter_id: number;
  manga_id: number;
  title: string;
  chapter: string;
  state: "queued" | "running" | "failed";
  done: number;
  total: number;
  error: string | null;
}

export interface HistoryEntry {
  id: number;
  kind: "manga" | FileKind;
  item_id: number;
  chapter_id: number | null;
  title: string;
  detail: string;
  cover: string | null;
  percent: number;
  read_at: number;
}

export interface EngineStatus {
  installed: boolean;
  running: boolean;
  download_bytes: number;
  supported: boolean;
}

/** `mixed` is a general site that also carries some 18+ manga. */
export type Rating = "everyone" | "mixed" | "adult";

export interface Extension {
  id: string;
  name: string;
  lang: string;
  version: string;
  icon: string;
  installed: boolean;
  has_update: boolean;
  rating: Rating;
  all_adult: boolean;
}

export interface Source {
  id: string;
  name: string;
  lang: string;
  rating: Rating;
  /** Goes by its name too, because many extension repos call such a source `mixed`. */
  all_adult: boolean;
  has_latest: boolean;
  icon: string;
}

export interface BrowseEntry {
  key: string;
  title: string;
  thumbnail: string | null;
  in_library: boolean;
  /** It may be 18+ although the reader wants none of that, so `lookAt` has to clear it before it is shown. */
  unknown: boolean;
}

/** `name` is what the site calls them, such as "Genre" or "Theme". */
export interface GenreGroup {
  name: string;
  genres: string[];
}

/** What a source can list by genre. `latest` and `search` say whether a genre goes together with those. */
export interface Genres {
  groups: GenreGroup[];
  latest: boolean;
  search: boolean;
}

/** `unsaid` is when its source doesn't say. */
export type Verdict = "fine" | "adult" | "unsaid";

/** What Discord may show. `line` says how far the reader is. */
export interface Reading {
  manga?: number;
  book?: number;
  comic?: number;
  line: string;
}

export interface AniListStatus {
  available: boolean;
  account: { id: number; name: string; url: string; picture: string | null; manga: number; chapters: number; volumes: number } | null;
  signed_out: boolean;
  waiting: number;
  off_manga: number;
  off_books: number;
  unmatched: { manga_id: number; title: string; cover: string | null }[];
}

/** `new` is waiting to be sent, `off` is being kept out. */
export interface AniListListing {
  state: "new" | "on" | "unmatched" | "off";
  title: string;
  url: string | null;
}

export interface AniListCandidate {
  id: number;
  title: string;
  other_title: string;
  author: string;
  year: number | null;
  format: string;
  cover: string | null;
  adult: boolean;
}

export interface NewRelease {
  version: string;
  url: string;
  /** If not, it has to be downloaded from its web page. */
  installable: boolean;
}

export type OnlineEvent =
  | { type: "downloads"; chapter_id: number | null }
  | { type: "checking"; done: number; total: number }
  | { type: "checked"; new_chapters: number; failed: number };

export const api = {
  settings: () => invoke<Record<string, string>>("settings"),
  setSetting: (key: string, value: string | null) => invoke<void>("set_setting", { key, value }),
  moveFilesDir: (parent: string) => invoke<string>("move_files_dir", { parent }),
  setLocalMangaDir: (dir: string | null) => invoke<number>("set_local_manga_dir", { dir }),
  scanLocalManga: () => invoke<number>("scan_local_manga"),
  restoreHiddenLocalManga: () => invoke<number>("restore_hidden_local_manga"),
  openFolder: (which: "files" | "logs") => invoke<void>("open_folder", { which }),

  groups: (of: GroupKind) => invoke<Group[]>("groups", { of }),
  createGroup: (of: GroupKind, name: string) => invoke<number>("create_group", { of, name }),
  renameGroup: (of: GroupKind, id: number, name: string) => invoke<void>("rename_group", { of, id, name }),
  deleteGroup: (of: GroupKind, id: number) => invoke<void>("delete_group", { of, id }),
  setGroups: (of: GroupKind, item: number, groups: number[]) => invoke<void>("set_groups", { of, item, groups }),

  history: () => invoke<HistoryEntry[]>("history"),
  deleteHistory: (id: number | null) => invoke<void>("delete_history", { id }),

  files: (of: FileKind) => invoke<LibraryFile[]>("files", { of }),
  /** In bytes. */
  filesSize: (of: FileKind, paths: string[]) => invoke<number>("files_size", { of, paths }),
  addFiles: (of: FileKind, paths: string[]) => invoke<ImportReport>("add_files", { of, paths }),
  editFile: (of: FileKind, id: number, edit: { title: string; author: string; series: string; series_index: number | null }) => invoke<void>("edit_file", { of, id, edit }),
  setFileCover: (of: FileKind, id: number, image: string | null) => invoke<void>("set_file_cover", { of, id, image }),
  removeFile: (of: FileKind, id: number) => invoke<void>("remove_file", { of, id }),

  openComic: (id: number) => invoke<OpenComic>("open_comic", { id }),
  saveComicProgress: (id: number, page: number, pageCount: number) => invoke<void>("save_comic_progress", { id, page, pageCount }),
  setComicMode: (id: number, mode: ReadingMode | null) => invoke<void>("set_comic_mode", { id, mode }),

  openBook: (id: number) => invoke<OpenBook>("open_book", { id }),
  closeBook: () => invoke<void>("close_book"),
  saveBookProgress: (id: number, spine: number, place: number, percent: number, finished: boolean) =>
    invoke<void>("save_book_progress", { id, spine, place, percent, finished }),
  addBookmark: (book: number, spine: number, place: number, percent: number, excerpt: string) =>
    invoke<Bookmark[]>("add_bookmark", { book, spine, place, percent, excerpt }),
  deleteBookmark: (book: number, id: number) => invoke<Bookmark[]>("delete_bookmark", { book, id }),

  mangaList: () => invoke<Manga[]>("manga_list"),
  manga: (id: number) => invoke<{ manga: Manga; chapters: Chapter[] }>("manga", { id }),
  refreshManga: (id: number) => invoke<number>("refresh_manga", { id }),
  setInLibrary: (id: number, inLibrary: boolean, deleteDownloads = false) => invoke<void>("set_in_library", { id, inLibrary, deleteDownloads }),
  setReadingMode: (id: number, mode: ReadingMode | null) => invoke<void>("set_reading_mode", { id, mode }),
  pageCount: (chapter: number) => invoke<number>("page_count", { chapter }),
  saveChapterProgress: (id: number, page: number, pageCount: number) => invoke<void>("save_chapter_progress", { id, page, pageCount }),
  markRead: (chapters: number[], read: boolean) => invoke<void>("mark_read", { chapters, read }),

  updates: () => invoke<Update[]>("updates"),
  checkForChapters: (ifDue: boolean) => invoke<boolean>("check_for_chapters", { ifDue }),
  isChecking: () => invoke<boolean>("is_checking"),
  downloads: () => invoke<Download[]>("downloads"),
  queueDownloads: (chapters: number[]) => invoke<void>("queue_downloads", { chapters }),
  cancelDownloads: (chapters: number[]) => invoke<void>("cancel_downloads", { chapters }),
  deleteDownloads: (chapters: number[]) => invoke<void>("delete_downloads", { chapters }),

  engineStatus: () => invoke<EngineStatus>("engine_status"),
  installEngine: () => invoke<void>("install_engine"),
  repos: () => invoke<{ url: string; name: string }[]>("repos"),
  addRepo: (address: string) => invoke<void>("add_repo", { address }),
  removeRepo: (url: string) => invoke<void>("remove_repo", { url }),
  extensions: () => invoke<Extension[]>("extensions"),
  changeExtensions: (ids: string[], action: "install" | "update" | "uninstall") => invoke<void>("change_extensions", { ids, action }),
  sources: () => invoke<Source[]>("sources"),
  browse: (source: string, kind: "popular" | "latest" | "search", query: string, genre: string, page: number) =>
    invoke<{ items: BrowseEntry[]; has_next: boolean; unsaid: number }>("browse", { source, kind, query, genre: genre || null, page }),
  genres: (source: string) => invoke<Genres>("genres", { source }),
  lookAt: (source: string, item: BrowseEntry) => invoke<Verdict>("look_at", { source, key: item.key, title: item.title }),
  passSiteCheck: (site: string, title: string, browser: string) => invoke<boolean>("pass_site_check", { site, title, browser }),
  openSourceManga: (source: string, sourceName: string, key: string, title: string) =>
    invoke<number>("open_source_manga", { source, sourceName, key, title }),

  anilistStatus: () => invoke<AniListStatus>("anilist_status"),
  anilistLink: (page: { lang: string; rtl: boolean; done: string; failed: string }) => invoke<boolean>("anilist_link", { page }),
  anilistCancelLink: () => invoke<void>("anilist_cancel_link"),
  anilistUnlink: () => invoke<void>("anilist_unlink"),
  showReading: (reading: Reading | null) => invoke<void>("show_reading", { reading }),
  anilistRefresh: () => invoke<void>("anilist_refresh"),
  anilistAddAll: () => invoke<void>("anilist_add_all"),
  anilistListing: (of: { manga: number } | { book: number }) => invoke<AniListListing | null>("anilist_listing", of),
  anilistSearch: (text: string) => invoke<AniListCandidate[]>("anilist_search", { text }),
  anilistChoose: (manga: number, media: number, title: string) => invoke<void>("anilist_choose", { manga, media, title }),
  anilistSetSending: (manga: number, on: boolean) => invoke<void>("anilist_set_sending", { manga, on }),

  newRelease: () => invoke<NewRelease | null>("new_release"),
  downloadUpdate: () => invoke<void>("download_update"),
  installUpdate: () => invoke<void>("install_update"),
  openLink: (url: string) => invoke<void>("open_link", { url }),
};

/** Windows reaches custom protocols through a made-up web address, other systems directly. */
const FILES = navigator.userAgent.includes("Windows") ? "http://shoka.localhost" : "shoka://localhost";
const encodePath = (path: string) => path.split("/").map(encodeURIComponent).join("/");

export const coverUrl = (name: string) => `${FILES}/cover/${encodeURIComponent(name)}`;
/** A page of a chapter, or of a comic. `retry` only has to be different each time. */
export const pageUrl = (of: "page" | "comic", id: number, page: number, retry = 0) => `${FILES}/${of}/${id}/${page}${retry ? `?retry=${retry}` : ""}`;
export const bookFileUrl = (book: number, path: string) => `${FILES}/book/${book}/${encodePath(path)}`;
export const remoteImageUrl = (reference: string) => `${FILES}/remote/${encodeURIComponent(reference)}`;
