import { expect, it } from "vitest";

import { botFigure, figureParts, figureWords } from "./botFigure";
import { PARTS } from "./look";
import type { Mood } from "./mood";

const DETAILS = ["low", "medium", "high"] as const;
const MOODS: readonly Mood[] = [
  "idle",
  "thinking",
  "working",
  "asking",
  "waiting",
  "blocked",
  "done",
  "stopped",
  "offline",
];

it("keeps what a name has always given", () => {
  const given = {
    크로플: "crescent caramel meticulous",
    Scout: "waffle berry quirky",
    Maple: "round berry shy",
    Bot: "twist berry relaxed",
    Research: "waffle coral relaxed",
    "🥐": "triangle berry lively",
  };
  for (const [name, words] of Object.entries(given)) {
    expect(figureWords(name)).toBe(words);
  }
});

it("gives names every temperament, whatever their shape and glaze", () => {
  const tempers = PARTS.filter(({ slot }) => slot === "temper");
  const names = Array.from({ length: 2000 }, (_, index) =>
    figureParts(`Bot ${String(index)}`),
  );
  const caramel = names.filter(
    ({ shape, glaze }) => shape === "waffle" && glaze === "caramel",
  );
  expect(new Set(caramel.map(({ temper }) => temper))).toEqual(
    new Set(tempers.map(({ id }) => id)),
  );
});

it("names all parts in one order, without words it does not know", () => {
  const own = figureParts("Scout");
  expect(figureWords("Scout")).toBe(`${own.shape} ${own.glaze} ${own.temper}`);
  expect(figureWords("Scout", "shy scarf jetpack beret heart mint")).toBe(
    "heart mint beret scarf shy",
  );
});

it("has another picture for every mood and temperament at every size", () => {
  const tempers = PARTS.filter(({ slot }) => slot === "temper");
  for (const detail of DETAILS) {
    const pictures = tempers.flatMap(({ id }) =>
      MOODS.map((mood) => botFigure("Scout", detail, id, mood)),
    );
    expect(new Set(pictures).size).toBe(tempers.length * MOODS.length);
    expect(botFigure("Scout", detail)).toBe(
      botFigure("Scout", detail, "", "idle"),
    );
  }
});

it("draws images a browser can read, with all they refer to", () => {
  const looks = PARTS.map(({ id }) => id);
  for (const detail of DETAILS) {
    for (const [index, look] of looks.entries()) {
      const mood = MOODS[index % MOODS.length];
      const address = botFigure("Scout", detail, look, mood);
      const svg = decodeURIComponent(address.slice(address.indexOf(",") + 1));
      const picture = new DOMParser().parseFromString(svg, "image/svg+xml");
      expect(picture.querySelector("parsererror")).toBeNull();
      expect(svg).not.toMatch(/NaN|Infinity|undefined/u);
      const used = Array.from(
        svg.matchAll(/(?:url\(|href=")#([^)"]+)/gu),
        (match) => match[1],
      );
      const ids = Array.from(picture.querySelectorAll("[id]"), ({ id }) => id);
      expect(new Set(ids).size).toBe(ids.length);
      expect(ids).toEqual(expect.arrayContaining([...new Set(used)]));
    }
  }
});
