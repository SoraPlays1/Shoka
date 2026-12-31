import { expect, it } from "vitest";
import { spreads } from "./spreads";

it("shows one page at a time unless asked for two", () => {
  expect(spreads(3, false, new Set())).toEqual([[0], [1], [2]]);
});

it("keeps the first page and wide pages on their own", () => {
  expect(spreads(6, true, new Set())).toEqual([[0], [1, 2], [3, 4], [5]]);
  expect(spreads(6, true, new Set([2]))).toEqual([[0], [1], [2], [3, 4], [5]]);
  expect(spreads(1, true, new Set())).toEqual([[0]]);
  expect(spreads(0, true, new Set())).toEqual([]);
});
