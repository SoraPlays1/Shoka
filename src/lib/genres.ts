import type { GenreGroup } from "./api";

/** Sites don't agree on "Sci-Fi" and "Sci fi", or on "Boys' Love" and "Boy's Love". */
export const genreKey = (genre: string) =>
  genre
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[^\p{L}\p{N}\p{M}]/gu, "")
    .toLowerCase();

/** How a list writes a genre, if it's in there. */
export const findGenre = (groups: GenreGroup[], genre: string) => groups.flatMap((g) => g.genres).find((g) => genreKey(g) === genreKey(genre));

/** Every genre in the lists once, with how many of them it is in. */
export function countGenres(lists: string[][]) {
  const out = new Map<string, { name: string; count: number }>();
  for (const list of lists) {
    for (const [key, name] of new Map(list.toReversed().map((g) => [genreKey(g), g]))) {
      const known = out.get(key);
      if (known) known.count++;
      else if (key) out.set(key, { name, count: 1 });
    }
  }
  return [...out.values()];
}
