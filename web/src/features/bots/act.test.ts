import { expect, it } from "vitest";

import { Act, type Part, type Role } from "./act";
import { figureWords } from "./botFigure";
import { drawFigure } from "./figure";
import type { Mood } from "./mood";

const PARTS: readonly Part[] = [
  "stance",
  "rig",
  "squash",
  "head",
  "drift",
  "gaze",
];

function role(temper: string, mood: Mood, live = true): Role {
  const figure = drawFigure("t", figureWords("Scout", temper), "high");
  if (!figure) throw new Error("no such figure");
  return { figure, mood, live, crowd: false };
}

/** How far anything about a figure is from one moment to a later one. */
function step(act: Act, at: number, later: Act, then: number): number {
  const places = PARTS.flatMap((part) => {
    const [a, b] = [act.place(part, at), later.place(part, then)];
    // Percent, degrees, and factors as percent of its size.
    return [a.x - b.x, a.y - b.y, a.r - b.r, (a.sx - b.sx) * 100].concat(
      (a.sy - b.sy) * 100,
    );
  });
  const [a, b] = [act.pose(at), later.pose(then)];
  // A face is a third as wide as the 64 units it is drawn on.
  const face = (["left", "right", "rest"] as const).flatMap((part) => {
    const other = new Map(Object.entries(b[part]));
    return Object.entries(a[part])
      .filter(([key]) => key !== "tilt" && key !== "browA")
      .map(([key, value]) => value - (other.get(key) ?? 0));
  });
  return Math.max(...[...places, ...face].map(Math.abs));
}

const FRAME = 1000 / 60;

/** The largest step while an act goes on alone. */
function usual(act: Act, from: number): number {
  let most = 0;
  for (let at = from; at < from + 8000; at += FRAME) {
    most = Math.max(most, step(act, at, act, at + FRAME));
  }
  return most;
}

it.each(["lively", "relaxed", "quirky", "cool"])(
  "turns from mood to mood without a jump, however often it is cut short: %s",
  (temper) => {
    const moods: readonly (readonly [Mood, live: boolean, forMs: number])[] = [
      ["working", true, 1400],
      ["thinking", true, 150],
      ["working", true, 90],
      ["blocked", true, 220],
      ["done", true, 700],
      ["idle", false, 60],
      ["done", true, 35],
      ["offline", false, 300],
    ];
    let act = new Act(role(temper, "idle"), 0);
    const calm = Math.max(
      usual(new Act(role(temper, "working"), 0), 0),
      usual(new Act(role(temper, "done"), 0), 0),
    );
    let at = 900;
    for (const [mood, live, time] of moods) {
      const next = new Act(role(temper, mood, live), at, act);
      expect(step(act, at, next, at)).toBeLessThan(1e-9);
      act = next;
      for (const end = at + time; at < end; at += FRAME) {
        expect(step(act, at, act, at + FRAME)).toBeLessThan(calm * 1.5);
      }
    }
  },
);

it("lets a figure in the air come down instead of holding it there", () => {
  const working = new Act(role("lively", "working"), 0);
  const height = (act: Act, at: number) => -act.place("rig", at).y;
  let top = 0;
  while (
    height(working, top) < 9.9 ||
    height(working, top + 1) > height(working, top)
  ) {
    top += 1;
  }
  const idle = new Act(role("lively", "idle", false), top, working);
  expect(height(idle, top + 90)).toBeLessThan(height(idle, top) - 1);
  expect(height(idle, top + 200)).toBeLessThan(2);
  expect(height(idle, idle.until)).toBeCloseTo(0);
});

it("goes on with what it did when a mood comes back at once", () => {
  const working = new Act(role("lively", "working"), 0);
  const thinking = new Act(role("lively", "thinking"), 1200, working);
  const again = new Act(role("lively", "working"), 1350, thinking);
  for (let at = again.until; at < again.until + 3000; at += 50) {
    expect(again.place("rig", at)).toEqual(working.place("rig", at));
  }
});

it("hops for joy once, not again for one who looks later", () => {
  const highest = (act: Act) => {
    let most = 0;
    for (let at = act.from; at < act.from + 4000; at += 20) {
      most = Math.max(most, -act.place("rig", at).y);
    }
    return most;
  };
  const thinking = new Act(role("lively", "thinking"), 0);
  expect(
    highest(new Act(role("lively", "done"), 50, thinking)),
  ).toBeGreaterThan(9);
  const rests = new Act(role("lively", "done", false), 0);
  expect(highest(new Act(role("lively", "done"), 50, rests))).toBe(0);
});
