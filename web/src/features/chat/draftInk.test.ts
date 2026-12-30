import { describe, expect, it } from "vitest";

import { draftInk, INK } from "./draftInk";

/** What of `text` shows with all of `bits`. */
function inked(text: string, bits: number): string {
  const { ink } = draftInk(text, []);
  return Array.from(text, (char, at) =>
    ((ink[at] ?? 0) & bits) === bits ? char : " ",
  )
    .join("")
    .trim();
}

describe("draftInk", () => {
  it.each([
    [
      "bold beside Korean",
      "앞 **코덱스(Codex)**는",
      INK.strong,
      "코덱스(Codex)",
    ],
    ["italic", "a *b* c", INK.slant, "b"],
    ["strikethrough", "a ~~b~~ ~c~", INK.struck, "b"],
    ["inline code", "a `*b*` c", INK.code, "`*b*`"],
    ["a link's text", "[문서](https://example.com)", INK.link, "문서"],
    ["an address", "https://example.com/a", INK.link, "https://example.com/a"],
    ["a heading", "# 제목\n글", INK.strong, "제목"],
    ["its mark", "# 제목\n글", INK.faint, "#"],
    ["a nested bullet", "- a\n  - b", INK.bullet, "-     -"],
    ["a number", "1. a", INK.faint, "1."],
    ["a task", "- [ ] a", INK.box, "[ ]"],
    ["a done one", "- [x] a", INK.done, "[x]"],
    ["a quote", "> a\nb", INK.hidden, ">"],
  ])("shows %s", (_, text, bits, shown) => {
    expect(inked(text, bits)).toBe(shown);
  });

  it("shows an item about to be written, not a heading", () => {
    const text = "할 일:\n- ";
    expect(inked(text, INK.bullet)).toBe("-");
    expect(inked(text, INK.strong)).toBe("");
    expect(inked("- [ ] ", INK.box)).toBe("[ ]");
  });

  it.each([
    "-",
    "-5",
    "1.5배",
    "a * b * c",
    "2 > 1",
    "[x](javascript:a)",
    "a_b_c",
  ])("leaves %s as written", (text) => {
    expect(draftInk(text, []).formatted).toBe(false);
  });

  it("leaves a draft too long or too deep to read as written", () => {
    expect(draftInk("- a\n".repeat(4000), []).formatted).toBe(false);
    expect(draftInk(`${"> ".repeat(8000)}a`, []).formatted).toBe(false);
    expect(draftInk(`${"> ".repeat(3000)}a`, []).formatted).toBe(false);
  });

  it("reads a mention as a name, whatever its characters are", () => {
    const text = "@*a* *b*";
    const { ink } = draftInk(text, [{ start: 0, end: 4 }]);
    expect([...ink]).toEqual([
      ...[1, 2, 3, 4].map(() => INK.mention),
      0,
      INK.faint,
      INK.slant,
      INK.faint,
    ]);
  });

  it("tells the lines of code and quotes", () => {
    const { lines } = draftInk("> a\n\n```js\n- a\n```\nb", []);
    expect(lines.map(({ code, quote }) => [code, quote])).toEqual([
      [false, true],
      [false, false],
      [true, false],
      [true, false],
      [true, false],
      [false, false],
    ]);
  });
});
