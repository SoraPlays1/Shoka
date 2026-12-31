import type { Source } from "./api";

export const allowedSources = (sources: Source[], adult: boolean) => sources.filter((s) => adult || s.rating !== "adult");

/** Sources in a language, or in every language if it's empty. The likely ones come first, because one extension can bring a source for every language it covers. */
export function sourcesIn(sources: Source[], lang: string, mine: string) {
  const rank = (s: Source) => (s.lang === mine ? 0 : s.lang === "en" ? 1 : s.lang === "all" ? 2 : 3);
  return sources.filter((s) => !lang || s.lang === lang || s.lang === "all").sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name, mine));
}
