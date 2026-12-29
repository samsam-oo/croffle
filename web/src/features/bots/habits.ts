import type { Mood } from "./mood";
import { breathe, glance, hops, type Moves } from "./motion";

/** How each temperament moves in a mood, instead of what everyone does. */
export const HABITS: Readonly<
  Record<string, Readonly<Partial<Record<Mood, Moves>>>>
> = {
  // Slow and heavy: hardly leaves the ground, and lands with all its weight.
  relaxed: {
    idle: {
      squash: breathe(0.984, 1.036, 3700),
      rig: {
        keys: [
          [0, {}],
          [0.27, { r: -2.4 }],
          [0.75, { r: 2.4 }],
          [1, {}],
        ],
        time: 7400,
      },
    },
    working: hops(
      4000,
      [
        { at: 420, up: 4.5, air: 360 },
        { at: 1420, up: 4.5, air: 360 },
      ],
      { weight: 1.5 },
    ),
    waiting: hops(4400, [{ at: 460, up: 5, air: 370 }], {
      weight: 1.4,
      turns: [
        [1500, 0],
        [1950, 6],
        [2900, 6],
        [3350, 0],
      ],
      lean: [1950, 2900, 0.05],
    }),
    done: hops(
      1900,
      [
        { at: 480, up: 10, air: 460 },
        { at: 1130, up: 2, air: 220 },
      ],
      { once: true, weight: 1.5 },
    ),
  },
  // Highest of all, and cannot stop at one.
  lively: {
    idle: hops(4200, [
      { at: 300, up: 3, air: 230, r: -2 },
      { at: 640, up: 3, air: 230, r: 2 },
    ]),
    working: hops(3000, [
      { at: 230, up: 10, air: 340, r: -3 },
      { at: 690, up: 10, air: 340, r: 3 },
      { at: 1150, up: 10, air: 340, r: -3 },
      { at: 1610, up: 5, air: 240 },
    ]),
    waiting: hops(
      3400,
      [
        { at: 260, up: 15, air: 430 },
        { at: 830, up: 10, air: 350 },
      ],
      { lean: [1620, 2350, 0.06] },
    ),
    done: hops(
      2100,
      [
        { at: 250, up: 23, air: 560, r: -5 },
        { at: 940, up: 13, air: 420, r: 5 },
        { at: 1480, up: 4, air: 220 },
      ],
      { once: true },
    ),
  },
  // Crisp and even, straight up and straight down.
  meticulous: {
    // Checks left, checks right.
    idle: {
      squash: breathe(0.99, 1.022, 3800),
      ...glance(
        5600,
        [0.3, -1.9, 0.3],
        [0.44, 0, 0.3],
        [0.56, 1.9, 0.3],
        [0.72, 0, 0],
      ),
    },
    working: {
      ...hops(
        3000,
        [
          { at: 240, up: 4.5, air: 240 },
          { at: 600, up: 4.5, air: 240 },
          { at: 960, up: 4.5, air: 240 },
          { at: 1320, up: 4.5, air: 240 },
        ],
        { weight: 0.8 },
      ),
      ...glance(3000, [0.6, -1.8, 0.4], [0.75, 1.8, 0.4], [0.9, 0, 0]),
    },
    waiting: hops(
      3600,
      [
        { at: 250, up: 7, air: 300 },
        { at: 670, up: 7, air: 300 },
      ],
      { weight: 0.8 },
    ),
    done: hops(
      1500,
      [
        { at: 220, up: 12, air: 400 },
        { at: 740, up: 4, air: 230 },
      ],
      { once: true, weight: 0.8 },
    ),
  },
  // Small quick hops.
  shy: {
    // Looks up at you for a moment, then away again.
    idle: {
      squash: breathe(0.988, 1.022, 3400),
      ...glance(5200, [0.42, 1.7, -1.7], [0.6, -0.5, 0.4], [0.86, 0, 0]),
    },
    working: hops(3000, [
      { at: 230, up: 3.5, air: 180 },
      { at: 530, up: 3.5, air: 180 },
      { at: 830, up: 3.5, air: 180 },
      { at: 1130, up: 3.5, air: 180 },
    ]),
    waiting: {
      ...hops(
        3800,
        [
          { at: 240, up: 5, air: 210 },
          { at: 570, up: 5, air: 210 },
        ],
        {
          turns: [
            [1300, 0],
            [1600, 6],
            [2500, 6],
            [2850, 0],
          ],
        },
      ),
      ...glance(3800, [0.45, -1.8, 1.4], [0.68, 0, 0]),
    },
    done: hops(
      2100,
      [
        { at: 230, up: 8, air: 270 },
        { at: 620, up: 8, air: 270 },
        { at: 1010, up: 5, air: 210 },
      ],
      {
        once: true,
        turns: [
          [1500, -5],
          [1780, 3],
        ],
      },
    ),
  },
  // Does it, but would rather not be seen doing it.
  cool: {
    idle: {
      squash: breathe(0.993, 1.016, 4400),
      ...glance(7600, [0.5, 1.9, 0], [0.78, 0, 0]),
    },
    // Nods along to something only it hears.
    working: {
      rig: {
        keys: [
          [0, {}],
          [0.08, { r: 6, y: 1.2 }],
          [0.2, {}],
          [0.28, { r: 6, y: 1.2 }],
          [0.4, {}],
          [0.48, { r: 6, y: 1.2 }],
          [0.62, {}],
          [1, {}],
        ],
        time: 3000,
      },
      squash: {
        keys: [
          [0, {}],
          [0.08, { sx: 1.04, sy: 0.94 }],
          [0.2, {}],
          [0.28, { sx: 1.04, sy: 0.94 }],
          [0.4, {}],
          [0.48, { sx: 1.04, sy: 0.94 }],
          [0.62, {}],
          [1, {}],
        ],
        time: 3000,
      },
    },
    waiting: hops(4200, [], {
      turns: [
        [500, 0],
        [760, -8],
        [900, -7],
        [2300, -7],
        [2700, 0],
      ],
      lean: [820, 2300, 0.045],
    }),
    done: hops(1700, [{ at: 280, up: 7, air: 330 }], {
      once: true,
      weight: 0.8,
      turns: [
        [900, 0],
        [1120, 9],
        [1420, 7],
      ],
    }),
  },
  // Off the beat, and with a twist.
  quirky: {
    idle: {
      squash: breathe(0.986, 1.028, 2900),
      rig: {
        keys: [
          [0, {}],
          [0.52, {}],
          [0.57, { r: -7 }],
          [0.63, { r: 5 }],
          [0.69, { r: -4 }],
          [0.75, { r: 2 }],
          [0.82, {}],
          [1, {}],
        ],
        time: 5300,
      },
      ...glance(6700, [0.14, -2.4, -1.6], [0.3, 1.6, 1.2], [0.42, 0, 0]),
    },
    working: hops(3500, [
      { at: 230, up: 4, air: 240, r: -5 },
      { at: 860, up: 9, air: 360, r: 9 },
      { at: 1350, up: 4, air: 220, r: -6 },
    ]),
    waiting: hops(
      3900,
      [
        { at: 260, up: 4, air: 230, r: 6 },
        { at: 940, up: 12, air: 400, r: -10 },
      ],
      { lean: [1900, 2600, 0.05] },
    ),
    done: hops(
      2200,
      [
        { at: 220, up: 5, air: 230, r: 6 },
        { at: 760, up: 19, air: 520, r: -9 },
      ],
      {
        once: true,
        turns: [
          [1620, 7],
          [1800, -4],
        ],
      },
    ),
  },
};
