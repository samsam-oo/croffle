import { describe, expect, it } from "vitest";

import { botLabels } from "./labels";

/** The labels of bots with these names, in order; their IDs never match. */
function labelsOf(...names: string[]): string[] {
  const bots = names.map((name, index) => ({ id: 70 + index * 7, name }));
  const labels = botLabels(bots);
  return bots.map((bot) => labels.get(bot.id) ?? "");
}

describe("botLabels", () => {
  it("numbers only shared names, each name on its own, in list order", () => {
    expect(labelsOf("Ada", "Bo", "Ada", "Cy", "Bo", "Ada")).toEqual([
      "Ada (1)",
      "Bo (1)",
      "Ada (2)",
      "Cy",
      "Bo (2)",
      "Ada (3)",
    ]);
  });

  it("skips a number that is another bot's own name, wherever it is listed", () => {
    expect(labelsOf("Ada", "Ada", "Ada (1)")).toEqual([
      "Ada (2)",
      "Ada (3)",
      "Ada (1)",
    ]);
  });

  it("stays unambiguous when a numbered name is shared too", () => {
    expect(labelsOf("Ada (1)", "Ada", "Ada (1)", "Ada")).toEqual([
      "Ada (1) (1)",
      "Ada (2)",
      "Ada (1) (2)",
      "Ada (3)",
    ]);
  });
});
