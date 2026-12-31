import { expect, it } from "vitest";
import { allowed, inside, resized, WHOLE } from "./zoom";

const seen = { width: 1000, height: 800 };
/** A tall page in the middle of a wide window. */
const page = { left: 250, top: 0, width: 500, height: 800 };

it("keeps what is under the mouse in place", () => {
  const view = resized(resized(WHOLE, 2, { x: 300, y: 200 }), 3, { x: 300, y: 200 });
  expect(view).toEqual({ scale: 3, x: -600, y: -400 });
});

it("brings a clicked panel to the middle", () => {
  const { scale, x, y } = resized(WHOLE, 2, { x: 400, y: 300 }, { x: 500, y: 400 });
  expect([400 * scale + x, 300 * scale + y]).toEqual([500, 400]);
});

it("doesn't move past the edges of the page", () => {
  expect(inside({ scale: 4, x: 900, y: 900 }, page, seen)).toEqual({ scale: 4, x: -1000, y: -0 });
  expect(inside({ scale: 4, x: -9000, y: -9000 }, page, seen)).toEqual({ scale: 4, x: -2000, y: -2400 });
});

it("keeps a page in the middle while it is narrower than the window", () => {
  const { x } = inside({ scale: 1.5, x: 77, y: 0 }, page, seen);
  expect(page.left * 1.5 + x).toBe((seen.width - page.width * 1.5) / 2);
});

it("only gets bigger than the whole page, up to a limit", () => {
  expect([0.4, 1.02, 2, 50].map(allowed)).toEqual([1, 1, 2, 6]);
  expect(inside({ scale: 1, x: 40, y: 40 }, page, seen)).toEqual(WHOLE);
});
