import { describe, expect, it } from "vitest";
import { findIn, fold, insideBook } from "./book-text";

describe("finding text", () => {
  it("ignores capitals, accents and line breaks", () => {
    const [match] = findIn("She ordered a Café\n  Crème, twice.", "cafe creme");
    expect(match.hit).toBe("Café Crème");
    expect(match.place).toBe(14);
  });

  it("matches Arabic typed without vowel marks", () => {
    const text = "ظلّ المصباح مضيئًا أربعين عامًا";
    const matches = findIn(text, "ظل المصباح");
    expect(matches).toHaveLength(1);
    expect(text.slice(matches[0].place, matches[0].place + matches[0].length)).toBe("ظلّ المصباح");
    expect(findIn(text, "اربعين")).toHaveLength(1);
    expect(findIn("مدينة", "مدينه")).toHaveLength(1);
  });

  it("finds every match and nothing for a blank search", () => {
    expect(findIn("one two one", "one").map((m) => m.place)).toEqual([0, 8]);
    expect(findIn("anything", "  ")).toEqual([]);
  });

  it("keeps places right after characters outside the basic range", () => {
    expect(findIn("😀😀 end", "end")[0].place).toBe(5);
    expect(fold("a").at).toEqual([0, 1]);
  });
});

describe("links inside a book", () => {
  it("resolves them against the page they are on", () => {
    expect(insideBook("../img/a%20b.png#x", "OEBPS/text/1.xhtml")).toEqual({ path: "OEBPS/img/a b.png", fragment: "x" });
    expect(insideBook("#note", "a b/1.xhtml")).toEqual({ path: "a b/1.xhtml", fragment: "note" });
  });

  it("refuses anything outside", () => {
    for (const href of ["https://example.org/x", "//example.org/x", "javascript:alert(1)", "file:///c:/x"]) expect(insideBook(href, "1.xhtml")).toBeNull();
  });
});
