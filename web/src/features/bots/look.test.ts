import { describe, expect, it } from "vitest";

import { botFigure, figureParts } from "./botFigure";
import glazes from "./glazes.json";
import { choose, chosen, PARTS } from "./look";

describe("chosen", () => {
  it("finds the part in a slot among words it does not know", () => {
    const look = "jetpack heart mint beret";
    expect(chosen(look, "shape")?.label).toBe("Heart");
    expect(chosen(look, "glaze")?.label).toBe("Mint");
    expect(chosen(look, "head")?.label).toBe("Beret");
    expect(chosen(look, "eyes")).toBeUndefined();
    expect(chosen("", "shape")).toBeUndefined();
  });
});

describe("choose", () => {
  it("replaces what was in the slot and leaves the others", () => {
    const look = "waffle sky sunglasses crown scarf";
    expect(choose(look, "shape", "twist")).toBe(
      "twist sky sunglasses crown scarf",
    );
    expect(choose(look, "glaze", null)).toBe("waffle sunglasses crown scarf");
    expect(choose(look, "head", "beret")).toBe(
      "waffle sky sunglasses beret scarf",
    );
    expect(choose("crown", "head", null)).toBe("");
  });

  it("puts a personality after the words of looks saved before there was one", () => {
    const look = "waffle sky sunglasses crown scarf";
    expect(choose(look, "temper", "shy")).toBe(`${look} shy`);
    expect(choose(`${look} shy`, "temper", null)).toBe(look);
    expect(choose(look, "temper", null)).toBe(look);
  });

  it("gives the same string whatever the order of the choices", () => {
    const look = "bite lemon eyepatch ribbon scarf quirky";
    const parts = look
      .split(" ")
      .flatMap((id) => PARTS.filter((part) => part.id === id));
    const pick = (look: string, { slot, id }: (typeof parts)[number]) =>
      choose(look, slot, id);
    expect(parts.reduce(pick, "")).toBe(look);
    expect(parts.reduceRight(pick, "")).toBe(look);
  });

  it("keeps unknown words last, while there is room for them", () => {
    expect(choose("jetpack crown", "glaze", "berry")).toBe(
      "berry crown jetpack",
    );
    expect(choose("a b c d e f", "head", "crown")).toBe("crown a b c d e");
    expect(
      choose("jetpack round mint sunglasses crown cool", "neck", "scarf"),
    ).toBe("round mint sunglasses crown scarf cool");
  });
});

describe("the picture of a bot", () => {
  it("differs with every part, at every size", () => {
    for (const detail of ["low", "medium", "high"] as const) {
      const own = figureParts("Bot");
      const others = PARTS.filter(
        ({ id }) => id !== own.shape && id !== own.glaze && id !== own.temper,
      );
      const pictures = others.map(({ id }) => botFigure("Bot", detail, id));
      expect(others).toHaveLength(PARTS.length - 3);
      expect(new Set([botFigure("Bot", detail), ...pictures]).size).toBe(
        others.length + 1,
      );
      expect(pictures).not.toContain("");
    }
  });

  it("offers every glaze there is", () => {
    const offered = PARTS.filter(({ slot }) => slot === "glaze");
    expect(offered.map(({ id }) => id)).toEqual(glazes.map(({ name }) => name));
  });

  it("follows the name only where the look leaves it open", () => {
    expect(figureParts("Bot")).not.toEqual(figureParts("크로플"));
    expect(botFigure("Bot", "high", "heart mint beret shy")).toBe(
      botFigure("크로플", "high", "heart mint beret shy"),
    );
    const { shape, glaze, temper } = figureParts("크로플");
    expect({ shape, glaze }).toEqual({ shape: "crescent", glaze: "caramel" });
    expect(botFigure("Bot", "high", `${shape} ${glaze} ${temper}`)).toBe(
      botFigure("크로플", "high"),
    );
  });

  it("is the same with words that name no part", () => {
    expect(botFigure("Bot", "high", "jetpack")).toBe(botFigure("Bot", "high"));
    expect(botFigure("Bot", "high", "jetpack beret")).toBe(
      botFigure("Bot", "high", "beret"),
    );
  });
});
