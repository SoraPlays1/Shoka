import { app } from "./app.svelte";
import type { Route } from "./trail";

// Both last as long as the page is on the trail or kept as the place to return to in Browse. Opening a page anew starts fresh.
const kept = new WeakMap<Route, unknown>();
const scrolled = new WeakMap<Route, number>();

/** What a page shows, for when the reader comes back to it. Only for pages that are made anew for each route. */
export function keep<T>(make: () => T): T {
  if (!kept.has(app.route)) kept.set(app.route, make());
  return kept.get(app.route) as T;
}

/** Attached to a page, it takes the reader back to where they were on it, as soon as there is something to scroll. */
export function place(ready: boolean) {
  const route = app.route;
  return (page: HTMLElement) => {
    if (!ready) return;
    page.scrollTop = scrolled.get(route) ?? 0;
    const remember = () => scrolled.set(route, page.scrollTop);
    page.addEventListener("scroll", remember, { passive: true });
    return () => page.removeEventListener("scroll", remember);
  };
}
