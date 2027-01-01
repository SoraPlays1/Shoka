import { expect, test } from "vitest";
import { countGenres, findGenre, genreKey } from "./genres";

test("the same genre is recognised however it is written", () => {
  expect(new Set(["Sci-Fi", "sci fi", "SciFi"].map(genreKey)).size).toBe(1);
  expect(genreKey("Boys’ Love")).toBe(genreKey("Boy's Love"));
  expect(genreKey("Género")).toBe("genero");
  expect(genreKey("أكشن")).toBe("أكشن".normalize("NFD"));
  expect(genreKey("Shoujo")).not.toBe(genreKey("Shoujo Ai"));
});

test("finds a genre the way the list writes it", () => {
  const groups = [{ name: "Genre", genres: ["Action"] }, { name: "Theme", genres: ["School Life"] }];
  expect(findGenre(groups, "school-life")).toBe("School Life");
  expect(findGenre(groups, "Drama")).toBeUndefined();
});

test("counts lists, not mentions", () => {
  const counted = new Map(countGenres([["Action", "action", "Drama", "—"], ["ACTION"], []]).map((g) => [g.name, g.count]));
  expect(counted).toEqual(new Map([["Action", 2], ["Drama", 1]]));
});
