import { expect, test } from "vitest";
import { browsedIn, follow, type Route } from "./trail";

const list: Route = { page: "browse" };
const source: Route = { page: "source", id: "1", name: "One" };
const other: Route = { page: "source", id: "2", name: "Two" };
const details: Route = { page: "manga-details", id: 5 };
const library: Route = { page: "manga" };
const all: Route = { page: "search-all" };

test("Browse opens at the last source again", () => {
  const browsed = browsedIn([list, source, details]);
  expect(browsed).toEqual([list, source]);
  for (const from of [[library], [library, details], [list, source, details]]) expect(follow(from, { page: "browse" }, browsed)).toBe(browsed);
});

test("from a source, Browse leads to the list", () => {
  for (const from of [[list, source], [list], [list, all], [list, all, other]]) expect(follow(from, { page: "browse" }, [list, source])).toEqual([list]);
});

test("without a last source, or with a tab of its own, Browse opens as it is", () => {
  expect(follow([library], { page: "browse" }, null)).toEqual([list]);
  expect(follow([library], { page: "browse", tab: "extensions" }, [list, source])).toEqual([{ page: "browse", tab: "extensions" }]);
});

test("only what was opened from Browse counts", () => {
  expect(browsedIn([library, details, source])).toBeNull();
  expect(browsedIn([list])).toBeNull();
  expect(browsedIn([list, all, other, details])).toEqual([list, all, other]);
  expect(browsedIn([list, all, details])).toEqual([list, all]);
});

test("going where the reader already is changes nothing", () => {
  const trail = [library];
  expect(follow(trail, { page: "manga" }, null)).toBe(trail);
  expect(follow([{ page: "browse", tab: "extensions" }], { page: "browse" }, null)).toEqual([list]);
});

test("a comic opens on top of its section", () => {
  const comics: Route = { page: "comics" };
  expect(follow([library], comics, null)).toEqual([comics]);
  expect(follow([comics], { page: "read-comic", id: 3 }, null)).toEqual([comics, { page: "read-comic", id: 3 }]);
});

test("other places work as before", () => {
  expect(follow([library], details, null)).toEqual([library, details]);
  expect(follow([library, details], { page: "settings" }, [list, source])).toEqual([{ page: "settings" }]);
});
