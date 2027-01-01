export type Route =
  | { page: "manga" }
  | { page: "comics" }
  | { page: "books" }
  | { page: "browse"; tab?: "sources" | "extensions" }
  | { page: "updates" }
  | { page: "history" }
  | { page: "downloads" }
  | { page: "anilist" }
  | { page: "settings" }
  | { page: "manga-details"; id: number }
  | { page: "search-all" }
  | { page: "source"; id: string; name: string; hasLatest?: boolean; query?: string; genre?: string }
  | { page: "read-manga"; manga: number; chapter: number }
  | { page: "read-comic"; id: number }
  | { page: "read-book"; id: number };

/** Sidebar sections. Going to one starts a new trail for the back button. */
const TOP = ["manga", "comics", "books", "browse", "updates", "history", "downloads", "anilist", "settings"];

const listsManga = (r: Route) => r.page === "source" || r.page === "search-all";

/** The trail after going somewhere. `browsed` is where the reader last was in Browse, which opens there again instead of at its list of sources. */
export function follow(trail: Route[], to: Route, browsed: Route[] | null): Route[] {
  if (!TOP.includes(to.page)) return [...trail, to];
  // Already there. A new route would make the page forget what it keeps by the old one.
  if (trail.length === 1 && JSON.stringify(trail[0]) === JSON.stringify(to)) return trail;
  if (to.page !== "browse" || to.tab || !browsed) return [to];
  // From there itself, Browse leads to the list. Otherwise only the back button would.
  const here = trail[trail.length - 1];
  return trail[0].page === "browse" && (here.page === "browse" || listsManga(here)) ? [to] : browsed;
}

/** The trail up to the last source that was opened from Browse, or the search in all of them. */
export function browsedIn(trail: Route[]): Route[] | null {
  const last = trail[0].page === "browse" ? trail.findLastIndex(listsManga) : -1;
  return last > 0 ? trail.slice(0, last + 1) : null;
}
