import { describe, expect, it } from "vitest";

import { plainCanvas } from "../../test/canvas";
import type { Step } from "./lifecycle";
import { MAX_SHOTS, StepShots } from "./shots";

const step = (cursor: number, turn = 1, botId: number | null = null): Step => ({
  cursor: BigInt(cursor),
  turn: BigInt(turn),
  botId: 1n,
  target: { nodeId: 4, botId },
  last: false,
});

const canvas = () => document.createElement("canvas");
const cursors = (shots: StepShots) =>
  shots.get().shots.map(({ cursor }) => Number(cursor));

describe("StepShots", () => {
  it("keeps only the newest ones", () => {
    plainCanvas();
    const shots = new StepShots();
    shots.start(0n);
    for (let turn = 1; turn <= MAX_SHOTS + 2; turn += 1) {
      shots.settle(step(turn, turn), "Studio", canvas());
    }
    expect(cursors(shots)).toHaveLength(MAX_SHOTS);
    expect(cursors(shots).at(0)).toBe(3);
    expect(cursors(shots).at(-1)).toBe(MAX_SHOTS + 2);
  });

  it("skips a screen still black and one seen before in the same turn and view", () => {
    const picture = plainCanvas();
    const shots = new StepShots();
    shots.start(0n);
    const take = (shade: number, of: Step) => {
      picture.shade = shade;
      shots.settle(of, "Studio", canvas());
    };
    take(0, step(1));
    take(40, step(2));
    take(120, step(3));
    take(45, step(4));
    // The bot's browser, then another turn: neither showed it yet.
    take(40, step(5, 1, 1));
    take(40, step(6, 2));
    expect(cursors(shots)).toEqual([2, 3, 5, 6]);
  });

  it("answers a step once, and none that ended before it was turned on", () => {
    const picture = plainCanvas();
    const shots = new StepShots();
    shots.settle(step(1), "Studio", canvas());
    shots.start(2n);
    shots.settle(step(2), "Studio", canvas());
    shots.settle(step(3), "Studio", null);
    picture.shade = 120;
    shots.settle(step(3), "Studio", canvas());
    expect(cursors(shots)).toEqual([]);
  });
});
