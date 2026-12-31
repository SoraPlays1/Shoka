import { expect, test } from "vitest";
import type { Source } from "./api";
import { allowedSources, sourcesIn } from "./sources";

const source = (name: string, lang: string, rating: Source["rating"] = "everyone"): Source => ({ id: name, name, lang, rating, has_latest: true, icon: "" });
const sources = [source("Zeta", "en"), source("Beta", "fr"), source("Multi", "all"), source("Alif", "ar"), source("Alpha", "en", "mixed"), source("Late", "en", "adult")];
const names = (list: Source[]) => list.map((s) => s.name);

test("18+ sources need the setting", () => {
  expect(names(allowedSources(sources, false))).not.toContain("Late");
  expect(allowedSources(sources, true)).toHaveLength(6);
});

test("the reader's language comes first, then English", () => {
  expect(names(sourcesIn(sources, "", "ar"))).toEqual(["Alif", "Alpha", "Late", "Zeta", "Multi", "Beta"]);
});

test("a language also shows sources that cover every language", () => {
  expect(names(sourcesIn(sources, "fr", "en"))).toEqual(["Multi", "Beta"]);
});
