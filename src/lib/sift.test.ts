import { expect, test } from "vitest";
import type { BrowseEntry, Verdict } from "./api";
import { sift } from "./sift";

const item = (key: string, unknown = true): BrowseEntry => ({ key, title: key, thumbnail: null, in_library: false, unknown });
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** Answers by the first letter of the key, slower ones first. */
function site(answers: Record<string, Verdict | "error">) {
  const asked: string[] = [];
  const look = async (i: BrowseEntry) => {
    asked.push(i.key);
    await wait(12 - asked.length * 2);
    const answer = answers[i.key[0]];
    if (answer === "error") throw { code: "network" };
    return answer;
  };
  return { asked, look };
}
const all = { f: "fine", a: "adult", u: "unsaid", x: "error" } as const;
const keys = (items: BrowseEntry[]) => items.map((i) => i.key);

test("only fine titles are shown, in their own order", async () => {
  const { look } = site(all);
  const shown: string[] = [];
  const result = await sift(["f1", "a1", "f2", "u1", "f3", "a2", "f4"].map((k) => item(k)), look, (i) => shown.push(i.key));
  expect(shown).toEqual(["f1", "f2", "f3", "f4"]);
  expect(result).toEqual({ rest: [], unsaid: 1, failed: [] });
});

test("nothing is shown before its answer is there", async () => {
  const shown: string[] = [];
  let answer!: (v: Verdict) => void;
  const done = sift([item("slow"), item("f")], (i) => (i.key === "slow" ? new Promise((r) => (answer = r)) : Promise.resolve("fine")), (i) => shown.push(i.key));
  await wait(5);
  expect(shown).toEqual([]);
  answer("adult");
  await done;
  expect(shown).toEqual(["f"]);
});

test("known titles need no look and don't count towards a limit", async () => {
  const { asked, look } = site(all);
  const shown: string[] = [];
  const result = await sift(["f1", "f2", "f3"].map((k) => item(k, false)), look, (i) => shown.push(i.key), { wanted: 1 });
  expect([shown, asked, result.rest]).toEqual([["f1", "f2", "f3"], [], []]);
});

test("stops looking once there are enough, and goes on past those left out", async () => {
  const { asked, look } = site(all);
  const shown: string[] = [];
  const items = ["a1", "a2", "f1", "a3", "f2", "f3", "f4", "f5", "f6"].map((k) => item(k));
  const result = await sift(items, look, (i) => shown.push(i.key), { wanted: 2 });
  expect(shown).toEqual(["f1", "f2"]);
  expect(asked.length).toBeLessThanOrEqual(6);
  expect(keys(result.rest)).toEqual(["f3", "f4", "f5", "f6"]);
});

test("a title that can't be looked at is left out, not shown", async () => {
  const { look } = site(all);
  const shown: string[] = [];
  const result = await sift(["f1", "x1", "f2"].map((k) => item(k)), look, (i) => shown.push(i.key));
  expect(shown).toEqual(["f1", "f2"]);
  expect(keys(result.failed)).toEqual(["x1"]);
  expect(result.error).toBeUndefined();
});

test("stops when the site doesn't answer at all, and keeps the titles for later", async () => {
  const { asked, look } = site(all);
  const items = Array.from({ length: 20 }, (_, i) => item(`x${i}`));
  const result = await sift(items, look, () => expect.unreachable());
  expect(asked.length).toBeLessThan(12);
  expect(keys(result.rest).toSorted()).toEqual(keys(items).toSorted());
  expect(result.error).toEqual({ code: "network" });
});

test("stops at once when the site wants something first", async () => {
  const shown: string[] = [];
  const look = async (i: BrowseEntry): Promise<Verdict> => {
    if (i.key === "x1") throw { code: "site_check" };
    return i.key === "a1" ? "adult" : "fine";
  };
  const result = await sift(["f1", "x1", "a1", "f2", "f3", "f4"].map((k) => item(k)), look, (i) => shown.push(i.key), { atOnce: 3, fatal: () => true });
  expect(result.error).toEqual({ code: "site_check" });
  expect([...shown, ...keys(result.rest)].filter((k) => k !== "a1")).toEqual(["f1", "x1", "f2", "f3", "f4"]);
});

test("does nothing more once the reader has left", async () => {
  let left = false;
  const shown: string[] = [];
  const asked: string[] = [];
  const look = async (i: BrowseEntry): Promise<Verdict> => {
    asked.push(i.key);
    await wait(5);
    left = true;
    return "fine";
  };
  await sift(["1", "2", "3", "4", "5"].map((k) => item(k)), look, (i) => shown.push(i.key), { atOnce: 2, stopped: () => left });
  expect([shown, asked]).toEqual([[], ["1", "2"]]);
});
