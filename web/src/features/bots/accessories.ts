import materials from "./accessories.json";
import type { Detail } from "./body";
import type { Slot } from "./look";
import {
  blurs,
  contact,
  seam,
  shaded,
  text,
  tone,
  type Box,
  type Point,
} from "./material";
import type { Shape } from "./shapes";

/**
 * How the accessories look: small solids shaded the way the pastries are. As
 * in the pastries' pictures there is no token to read, so their colors are in
 * accessories.json.
 */

/** One accessory of a look. */
export interface Accessory {
  readonly id: string;
  readonly slot: Exclude<Slot, "shape" | "glaze" | "temper">;
}

type Material = keyof typeof materials;

/** A place on a pastry, in its grid, and how far it is turned. */
type Anchor = readonly [x: number, y: number, turn?: number, size?: number];

/** Where a pastry wears what is not on its face. */
export interface Fit {
  /** The middle of a hat's lower edge. */
  readonly head: Anchor;
  /** For what is pinned on, beside the middle. */
  readonly side: Anchor;
  /** Below the mouth. */
  readonly neck: Anchor;
  readonly scarf: Anchor;
  /** Between the ears. */
  readonly ears: Anchor;
  /** Half the way across the pastry at the scarf. */
  readonly wrap: number;
  /** How far the ears are from their middle, and the band's upper edge. */
  readonly band: { readonly away: number; readonly top: number };
  /** What the pastry itself takes. */
  readonly room: Box;
}

/** Paths here have absolute points only, so a pair of numbers is a point. */
const POINT = /(-?[\d.]+) (-?[\d.]+)/g;

function at(d: string, x: number, y: number, sx = 1, sy = sx): string {
  return d.replace(
    POINT,
    (_, px: string, py: string) =>
      text`${Number(px) * sx + x} ${Number(py) * sy + y}`,
  );
}

/** The other side's; its outline runs the other way around, so it can cut. */
const flip = (d: string) => at(d, 0, 0, -1, 1);

const CIRCLE =
  "M0 -1C0.55 -1 1 -0.55 1 0C1 0.55 0.55 1 0 1C-0.55 1 -1 0.55 -1 0C-1 -0.55 -0.55 -1 0 -1Z";
const SQUARE =
  "M0 -1C0.8 -1 1 -0.8 1 0C1 0.8 0.75 1 0 1C-0.75 1 -1 0.8 -1 0C-1 -0.8 -0.8 -1 0 -1Z";
const HEART =
  "M0 -0.62C0.18 -0.92 0.5 -1.02 0.74 -0.9C1.06 -0.74 1.12 -0.36 0.94 -0.02C0.74 0.36 0.38 0.68 0 0.98C-0.38 0.68 -0.74 0.36 -0.94 -0.02C-1.12 -0.36 -1.06 -0.74 -0.74 -0.9C-0.5 -1.02 -0.18 -0.92 0 -0.62Z";

const oval = (x: number, y: number, rx: number, ry = rx) =>
  at(CIRCLE, x, y, rx, ry);

/** The points a path is drawn by. No part of it is outside of them. */
export const pointsOf = (d: string): readonly Point[] =>
  Array.from(d.matchAll(POINT), (point) => [
    Number(point[1]),
    Number(point[2]),
  ]);

export function bounds(points: readonly Point[]): Box {
  const xs = points.map((point) => point[0]);
  const ys = points.map((point) => point[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}

/** Draws one picture's accessories, and gathers what they refer to. */
class Easel {
  readonly detail: Detail;
  /** Under the face and what else is worn, around its center. */
  beneath = "";
  /** Like `beneath`, but over the face and only on the pastry. */
  strap = "";
  /** Leads every id. */
  readonly #ids: string;
  readonly #glaze: string;
  readonly #mixed = new Set<Material>();
  #defs: string;
  #count = 0;
  /** The solids of the accessory being drawn, for its shadow and size. */
  #solids: { readonly id: string; readonly points: readonly Point[] }[] = [];

  constructor(ids: string, glaze: string, detail: Detail) {
    this.#ids = ids;
    this.#glaze = glaze;
    this.detail = detail;
    this.#defs = detail === "low" ? "" : blurs(ids);
  }

  get defs(): string {
    return this.#defs;
  }

  /** The first that stands out from the glaze. */
  pick(...from: readonly [Material, ...Material[]]): Material {
    return (
      from.find(
        (each) =>
          !(materials[each].near as readonly string[]).includes(this.#glaze),
      ) ?? from[0]
    );
  }

  /** The paint of a material. */
  #mix(name: Material): string {
    const id = this.#ids + name;
    if (!this.#mixed.has(name)) {
      this.#mixed.add(name);
      this.#defs += tone(id, materials[name]);
    }
    return id;
  }

  /** A rounded solid; `print` is on it and follows its shading. */
  solid(d: string, material: Material, print = ""): string {
    const paint = this.#mix(material);
    const id = text`${this.#ids}wear${this.#count++}`;
    const points = pointsOf(d);
    this.#solids.push({ id, points });
    this.#defs += `<path id="${id}" d="${d}"/><clipPath id="${id}-in"><use href="#${id}"/></clipPath>`;
    return shaded({
      ids: this.#ids,
      shape: id,
      d,
      box: bounds(points),
      paint,
      colors: materials[material],
      print,
      low: this.detail === "low",
    });
  }

  /** A soft fold or seam. */
  fold(d: string, material: Material, width = 1): string {
    return this.detail === "low"
      ? ""
      : seam(this.#ids, d, materials[material].deep, width);
  }

  /** A flat mark, for prints. */
  mark(d: string, material: Material, opacity = 1): string {
    return text`<path d="${d}" fill="${materials[material].upper}" fill-opacity="${opacity}"/>`;
  }

  /** A stripe, for prints. */
  line(d: string, material: Material, width: number): string {
    return text`<path d="${d}" stroke="${materials[material].upper}" stroke-width="${width}"/>`;
  }

  /** Ends an accessory: its shadow, and the points it is drawn by. */
  finish(shade: string): {
    readonly shadow: string;
    readonly points: readonly Point[];
  } {
    const solids = this.#solids;
    this.#solids = [];
    const uses = solids.map(({ id }) => `<use href="#${id}"/>`).join("");
    return {
      shadow: contact(this.#ids, uses, shade, this.detail === "low"),
      points: solids.flatMap(({ points }) => points),
    };
  }
}

/** Draws around its slot's anchor; a hat stands on it. */
type Art = (easel: Easel, fit: Fit) => string;

/** Rims with the eyes in view, and arms to where the ears would be. */
function glasses(
  easel: Easel,
  material: Material,
  lens: string,
  rx: number,
  ry: number,
): string {
  const low = easel.detail === "low";
  const [x, y] = [low ? 8.3 : 7.7, -0.3];
  const [w, h] = low ? [rx + 0.6, ry + 0.8] : [rx, ry];
  const thick = low ? 2.4 : easel.detail === "medium" ? 1.9 : 1.6;
  const right =
    at(lens, x, y, w, h) + flip(at(lens, -x, y, w - thick, h - thick));
  const pane = at(lens, x, y, w - 1, h - 1);
  easel.beneath += easel.mark(
    pane + flip(pane),
    lens === HEART ? "pink" : "white",
    low ? 0.7 : lens === HEART ? 0.36 : 0.14,
  );
  const end = x + w;
  const arm = text`M${end - 1} -3.8C${end + 1} -4 ${end + 2} -3.7 ${end + 2.6} -2.9C${end + 2.8} -2.2 ${end + 2.2} -1.8 ${end + 1.2} -1.8L${end - 1} -1.4Z`;
  const bridge =
    "M-2.4 -2.8C-1.2 -4.1 1.2 -4.1 2.4 -2.8L2.4 -0.9C1 -2 -1 -2 -2.4 -0.9Z";
  return [...(low ? [] : [arm, flip(arm)]), bridge, right, flip(right)]
    .map((d) => easel.solid(d, material))
    .join("");
}

const arts: Readonly<Record<string, Art>> = {
  "round-glasses": (easel) => glasses(easel, "black", CIRCLE, 7, 7),
  "square-glasses": (easel) => glasses(easel, "cocoa", SQUARE, 7.1, 6.2),
  "heart-glasses": (easel) =>
    glasses(easel, easel.pick("red", "white"), HEART, 7.6, 7.6),
  sunglasses: (easel) => {
    const lens =
      "M1 -4.4C1 -5.8 1.8 -6.2 3.2 -6.4C6.6 -6.9 10.4 -6.9 13.4 -6.4C15.2 -6.1 15.8 -5.4 15.6 -3.6C15.1 2.4 12.6 5.8 8.2 5.8C3.8 5.8 1.3 2.4 1 -4.4Z";
    const arm =
      "M14 -5.6C16.5 -5.8 18.2 -5.6 18.8 -5C19.3 -4.2 18.9 -3.2 17.8 -3L14 -2.2Z";
    const bridge =
      "M-2.6 -5.4C-1 -6.2 1 -6.2 2.6 -5.4L2.6 -2.8C1.2 -3.8 -1.2 -3.8 -2.6 -2.8Z";
    return [arm, flip(arm), bridge, lens, flip(lens)]
      .map((d) => easel.solid(d, "black"))
      .join("");
  },
  eyepatch: (easel) => {
    const strap =
      "M-36 -17.8C-22 -12.4 -4 -7.4 7 -4.6C16 -2.4 27 0.6 36 3.4L36 5.8C27 3 16 0.2 7 -2C-4 -4.8 -22 -9.8 -36 -15.2Z";
    const patch =
      "M0.6 -5.6C0.8 -6.8 1.8 -7.2 3.2 -7.1C6.6 -6.8 10 -6 13 -4.8C14.3 -4.2 14.7 -3.4 14.5 -2C13.7 3.4 11 7 7.2 6.9C2.8 6.8 0.2 1.6 0.6 -5.6Z";
    easel.strap += easel.solid(strap, "black");
    return easel.solid(patch, "black");
  },
  "chef-hat": (easel) => {
    const band =
      "M-11 -9C-11 -10 -10.4 -10.4 -9.4 -10C-4 -8 4 -8 9.4 -10C10.4 -10.4 11 -10 11 -9L10.6 -1.2C10.5 0 10 0.7 8.8 1.1C3.4 2.9 -3.4 2.9 -8.8 1.1C-10 0.7 -10.5 0 -10.6 -1.2Z";
    return (
      easel.solid(oval(-9.6, -14.4, 8, 7.2), "white") +
      easel.solid(oval(9.6, -14.4, 8, 7.2), "white") +
      easel.solid(
        "M0 -26C6.4 -26 11 -22 11 -16.4C11 -11.6 8 -7 0 -7C-8 -7 -11 -11.6 -11 -16.4C-11 -22 -6.4 -26 0 -26Z",
        "white",
      ) +
      easel.fold("M-4.2 -9.4C-4.8 -11.6 -5 -13 -4.8 -14.6", "white", 0.9) +
      easel.fold("M4.2 -9.4C4.8 -11.6 5 -13 4.8 -14.6", "white", 0.9) +
      easel.solid(band, "white")
    );
  },
  beret: (easel) => {
    const material = easel.pick("red", "navy");
    return (
      easel.solid(
        "M3.4 -15C2.6 -16.8 2.8 -18.8 4.2 -20C5.2 -20.6 6.6 -19.8 6 -18.6C5.4 -17.4 5.6 -16.4 6.2 -15Z",
        material,
      ) +
      easel.solid(
        "M-10.2 -5L10.8 -6.6C11.6 -5 11.6 -3.6 10.2 -2.9C5 -0.8 -3.6 0.9 -8.8 0.7C-10.4 0.5 -10.6 -2.4 -10.2 -5Z",
        material,
      ) +
      easel.solid(
        "M-19.4 -2.4C-21.6 -8 -13 -14.6 -0.6 -16.2C10.6 -17.6 18.8 -13.6 18 -8C17.4 -4 10.4 -4 1.6 -2.8C-6.6 -1.6 -17.6 2.4 -19.4 -2.4Z",
        material,
      )
    );
  },
  beanie: (easel) => {
    const material = easel.pick("green", "red");
    return (
      easel.solid(oval(0, -19.6, 5.2), "cream") +
      easel.solid(
        "M-13.6 -3C-14.4 -12.4 -9 -18.2 0 -18.2C9 -18.2 14.4 -12.4 13.6 -3Z",
        material,
      ) +
      easel.solid(
        "M-15.4 -5.6C-15.4 -7.6 -14.2 -8 -12.6 -7.6C-5 -5.6 5 -5.6 12.6 -7.6C14.2 -8 15.4 -7.6 15.4 -5.6L15.2 -1.4C15.1 0 14.4 0.7 13 1.1C5 3.3 -5 3.3 -13 1.1C-14.4 0.7 -15.1 0 -15.2 -1.4Z",
        material,
      ) +
      [-10.4, -5.3, 0, 5.3, 10.4]
        .map((x) => {
          const y = 0.9 - (x * x) / 75;
          return easel.fold(
            text`M${x} ${y - 5}L${x * 0.99} ${y - 0.4}`,
            material,
            0.9,
          );
        })
        .join("")
    );
  },
  cap: (easel) => {
    const material = easel.pick("navy", "red");
    const front = "M0.6 -17C-4.6 -12.4 -6 -5.6 -5 4L16 4L16 -17Z";
    return (
      easel.solid(oval(-0.4, -16, 2.2, 1.5), material) +
      easel.solid(
        "M-14.8 -1.6C-15.6 -10.6 -9.8 -16 -0.6 -16C8.8 -16 14.4 -10.4 13.4 -1.6C13.2 0 12.4 0.8 10.6 1.2C3.8 2.6 -5 2.6 -11.8 1.2C-13.6 0.8 -14.6 0 -14.8 -1.6Z",
        material,
        easel.mark(front, "white"),
      ) +
      easel.fold("M-0.4 -15.4C-5 -11.4 -6.2 -5.8 -5.4 0.4", material, 0.7) +
      easel.solid(
        "M-5.4 -1.6C2 -4.8 14.6 -6 21.6 -2.8C25.2 -1.2 26.6 1.6 25 2.6C23.8 3.2 22 2 19 1.6C12 0.8 4.6 1.6 -2.8 3.4C-5.8 4 -7.6 -0.6 -5.4 -1.6Z",
        material,
      )
    );
  },
  crown: (easel) => {
    const back =
      "M-11.6 -8L-6.4 -15L0 -9.6L6.4 -15L11.6 -8C6 -5.4 -6 -5.4 -11.6 -8Z";
    const front =
      "M-15.4 -14.4C-15.6 -15.6 -14.4 -16 -13.6 -15.2L-7.4 -9L-1.2 -18.2C-0.6 -19.2 0.6 -19.2 1.2 -18.2L7.4 -9L13.6 -15.2C14.4 -16 15.6 -15.6 15.4 -14.4L12.8 -1C12.6 0 12 0.5 11 0.8C4 2.8 -4 2.8 -11 0.8C-12 0.5 -12.6 0 -12.8 -1Z";
    return (
      easel.solid(back, "gold") +
      easel.solid(front, "gold") +
      easel.solid(oval(-14.8, -16.2, 2.3), "gold") +
      easel.solid(oval(14.8, -16.2, 2.3), "gold") +
      easel.solid(oval(0, -19.8, 2.6), "gold") +
      easel.solid(oval(0, -3.6, 2.7, 2.9), "red") +
      (easel.detail === "low"
        ? ""
        : easel.solid(oval(-7.6, -4.2, 1.9, 2.1), "navy") +
          easel.solid(oval(7.6, -4.2, 1.9, 2.1), "navy"))
    );
  },
  headphones: (easel, { ears: [, y], band: { away, top: edge } }) => {
    const [top, under] = [edge - y, edge - y + 3.6];
    const [w, inner] = [away + 0.6, away - 2.8];
    const band =
      text`M${-w} 0C${-w} ${top * 0.72} ${-w * 0.62} ${top} 0 ${top}C${w * 0.62} ${top} ${w} ${top * 0.72} ${w} 0L${inner} 0` +
      text`C${inner} ${under * 0.72} ${inner * 0.62} ${under} 0 ${under}C${-inner * 0.62} ${under} ${-inner} ${under * 0.72} ${-inner} 0Z`;
    const cushion = at(SQUARE, away - 3, 0, 3.4, 7);
    const cup = at(SQUARE, away + 0.6, 0, 4.2, 8.2);
    return (
      easel.solid(band, "white") +
      [cushion, flip(cushion)].map((d) => easel.solid(d, "black")).join("") +
      [cup, flip(cup)].map((d) => easel.solid(d, "white")).join("")
    );
  },
  "graduation-cap": (easel) => {
    return (
      easel.solid(
        "M-11.4 -9L11.4 -9L11 -1.4C10.9 -0.2 10.4 0.4 9.2 0.8C3.4 2.6 -3.4 2.6 -9.2 0.8C-10.4 0.4 -10.9 -0.2 -11 -1.4Z",
        "night",
      ) +
      easel.solid(
        "M-1.8 -17.6C-0.6 -18 0.6 -18 1.8 -17.6L20 -11.4C21.6 -10.8 21.6 -9 20 -8.4L1.8 -2.2C0.6 -1.8 -0.6 -1.8 -1.8 -2.2L-20 -8.4C-21.6 -9 -21.6 -10.8 -20 -11.4Z",
        "night",
      ) +
      easel.solid(
        "M0 -11C5 -10.8 12 -9.4 15.6 -7.8C16.4 -7.4 16.6 -6.8 16.6 -6L16.6 -2L14.8 -2L14.8 -6.2C11 -7.8 5 -9 0 -9.2Z",
        "gold",
      ) +
      easel.solid(oval(0, -10.2, 2, 1.4), "gold") +
      easel.solid(
        "M14.6 -2.6C14.8 -3.6 16.6 -3.6 16.8 -2.6L18.2 4C18.4 5 17.6 5.4 15.7 5.4C13.8 5.4 13 5 13.2 4Z",
        "gold",
      )
    );
  },
  "party-hat": (easel) => {
    const material = easel.pick("violet", "pink");
    return (
      easel.solid(
        "M-1.6 -22.6C-0.8 -24 0.8 -24 1.6 -22.6L11.4 -2C12 -0.6 11.4 0.2 10 0.6C4 2.4 -4 2.4 -10 0.6C-11.4 0.2 -12 -0.6 -11.4 -2Z",
        material,
        (easel.detail === "low"
          ? [oval(-3, -4.4, 3), oval(3.4, -10.4, 3)]
          : [
              oval(-5.4, -3.4, 1.9),
              oval(2.6, -1.6, 1.9),
              oval(-0.8, -9, 1.9),
              oval(6.6, -7.4, 1.9),
              oval(-4.6, -13.6, 1.9),
              oval(2.6, -15.4, 1.9),
            ]
        )
          .map((d) => easel.mark(d, "gold"))
          .join(""),
      ) +
      [-9.4, 9.4, -4.8, 4.8, 0]
        .map((x) => easel.solid(oval(x, 1.6 - (x * x) / 60, 3, 2.6), "cream"))
        .join("") +
      easel.solid(oval(0, -23.4, 4), "gold")
    );
  },
  ribbon: (easel) => {
    const material = easel.pick("pink", "cream");
    const loop =
      "M1 -7C4 -12.6 10.6 -15.4 13.6 -13C16.4 -10.6 16.4 -3 13.6 -0.8C10.6 1.4 4 -1.4 1 -5.6Z";
    const tail =
      "M0.4 -5.6C4 -3 7 0.4 9.4 4.6C9.8 5.4 9.2 5.8 8.4 5.6L6 5L4.6 7C4 7.8 3.4 7.6 3.2 6.8C2.4 2.8 1.2 -1 -0.6 -4.4Z";
    return (
      [tail, flip(tail), loop, flip(loop)]
        .map((d) => easel.solid(d, material))
        .join("") +
      [1, -1]
        .map((side) =>
          easel.fold(
            at("M3.6 -6.6C6 -7.6 8 -8.2 10 -8.2", 0, 0, side, 1),
            material,
            0.9,
          ),
        )
        .join("") +
      easel.solid(at(SQUARE, 0, -6.3, 3, 3.6), material)
    );
  },
  flower: (easel) => {
    const petals = [0, 1, 2, 3, 4, 5].map((index) => {
      const turn = ((index * 60 - 90) * Math.PI) / 180;
      return oval(Math.cos(turn) * 5.6, -6 + Math.sin(turn) * 5.6, 4.1);
    });
    return (
      easel.solid(
        "M4 -4C8 -7 13 -6.4 15.4 -2.6C12.6 1 7 1.2 3.4 -1.4Z",
        "green",
      ) +
      petals.map((d) => easel.solid(d, "white")).join("") +
      easel.solid(oval(0, -6, 3.6), "gold")
    );
  },
  "bow-tie": (easel) => {
    const material = easel.pick("red", "navy");
    const wing =
      "M1.4 -1.8C4 -3.8 8 -5.8 10.8 -6.2C12.2 -6.4 12.8 -5.8 13 -4.6C13.4 -1.6 13.4 1.6 13 4.6C12.8 5.8 12.2 6.4 10.8 6.2C8 5.8 4 3.8 1.4 1.8Z";
    return (
      [wing, flip(wing)].map((d) => easel.solid(d, material)).join("") +
      [1, -1]
        .map((side) =>
          easel.fold(
            at("M3.6 -0.2C5.6 -1 7.4 -1.3 9 -1.3", 0, 0, side, 1),
            material,
            0.8,
          ),
        )
        .join("") +
      easel.solid(at(SQUARE, 0, 0, 2.9, 3.4), material)
    );
  },
  necktie: (easel) => {
    const material = easel.pick("navy", "red");
    const collar =
      "M0.4 -5C3 -5.8 6 -6.3 8.4 -6.3C9.6 -6.3 10 -5.7 9.7 -4.8L7.7 1.2C7.3 2.2 6.4 2.3 5.6 1.5L0.6 -2.6Z";
    return (
      easel.solid(
        "M-2.6 -1L2.6 -1L4.9 6.4C5.2 7.4 5 8 4.3 8.6L1 11.2C0.3 11.7 -0.3 11.7 -1 11.2L-4.3 8.6C-5 8 -5.2 7.4 -4.9 6.4Z",
        material,
        (easel.detail === "low" ? [] : [3, 7.2, 11.4])
          .map((y) => easel.line(text`M-7 ${y}L7 ${y - 6}`, "cream", 1.3))
          .join(""),
      ) +
      [collar, flip(collar)].map((d) => easel.solid(d, "white")).join("") +
      easel.solid(
        "M-3 -5C-3.2 -5.8 -2.8 -6 -2 -6L2 -6C2.8 -6 3.2 -5.8 3 -5L2.2 -1C2 -0.2 1.6 0 1 0L-1 0C-1.6 0 -2 -0.2 -2.2 -1Z",
        material,
      )
    );
  },
  scarf: (easel, { wrap: w }) => {
    const material = easel.pick("red", "navy");
    const [inner, outer] = [w * 0.5, w + 1.4];
    const low = easel.detail === "low";
    const stripes = (
      low ? [-0.72, -0.16, 0.86] : [-0.86, -0.56, -0.26, 0.04, 0.68, 0.94]
    )
      .map((part) =>
        easel.line(
          text`M${part * w} -12L${part * w - 2} 9`,
          "cream",
          low ? 3.4 : 1.9,
        ),
      )
      .join("");
    const roll = (y: number, tall: number) => {
      const [edge, end] = [y - 4, y + tall - 3.6];
      return easel.solid(
        text`M${-w} ${edge}C${-inner} ${y} ${inner} ${y} ${w} ${edge}C${outer} ${edge + 0.4} ${outer} ${end - 0.4} ${w} ${end}` +
          text`C${inner} ${end + 4.6} ${-inner} ${end + 4.6} ${-w} ${end}C${-outer} ${end - 0.4} ${-outer} ${edge + 0.4} ${-w} ${edge}Z`,
        material,
        stripes,
      );
    };
    const end = (d: string, y: number) =>
      easel.solid(d, material, easel.line(text`M0 ${y}L20 ${y}`, "cream", 1.9));
    const fringe = (low ? [] : [5.6, 7.7, 9.8, 11.9])
      .map((x) => easel.solid(oval(x, 13.2, 1.15, 2), "cream"))
      .join("");
    return (
      roll(-3, 5.4) +
      end(
        "M10 0L15 -1L19 7.4C19.4 8.4 19 9.2 18 9.6L14.4 10.8C13.4 11.2 12.6 10.8 12.2 9.8Z",
        6.4,
      ) +
      roll(0.4, 5) +
      fringe +
      end(
        "M5.2 0L12.4 0L13.2 11.4C13.2 12.6 12.6 13 11.4 13L6 13C4.8 13 4.2 12.6 4.3 11.4Z",
        8.6,
      ) +
      easel.solid(at(SQUARE, 8.8, 0.4, 5, 5.4), material)
    );
  },
};

/** Eyes that cannot be seen, 0 on the left and 1 on the right. */
const COVERED: Readonly<Record<string, readonly number[]>> = {
  sunglasses: [0, 1],
  eyepatch: [1],
};

/** All there is, but for a margin. */
const GRID: Box = [0.8, 0.8, 63.2, 63.2];

const clamp = (value: number, least: number, most: number) =>
  Math.max(least, Math.min(most, value));

/** How the whole picture is moved and shrunk so that nothing is cut off. */
export interface Frame {
  readonly x: number;
  readonly y: number;
  readonly scale: number;
}

/** The frame in which what fills `box` has room. */
function framed([left, top, right, bottom]: Box): Frame {
  const [x0, y0, x1, y1] = GRID;
  const scale = Math.min(
    1,
    (x1 - x0) / (right - left),
    (y1 - y0) / (bottom - top),
  );
  const middle = 32 * (1 - scale);
  return {
    x: clamp(middle, x0 - left * scale, x1 - right * scale),
    y: clamp(middle, y0 - top * scale, y1 - bottom * scale),
    scale,
  };
}

/** Where `points` are once they are moved to `anchor`. */
function placed(
  points: readonly Point[],
  [x, y, turn = 0, size = 1]: Anchor,
): readonly Point[] {
  const angle = (turn * Math.PI) / 180;
  const [cos, sin] = [Math.cos(angle) * size, Math.sin(angle) * size];
  return points.map(([px, py]) => [
    x + px * cos - py * sin,
    y + px * sin + py * cos,
  ]);
}

const corners = ([left, top, right, bottom]: Box): readonly Point[] => [
  [left, top],
  [right, top],
  [right, bottom],
  [left, bottom],
];

function union([a, b, c, d]: Box, [e, f, g, h]: Box): Box {
  return [Math.min(a, e), Math.min(b, f), Math.max(c, g), Math.max(d, h)];
}

/** Drawn larger where the picture is smaller, eyewear as the face is. */
const SIZES: Readonly<
  Record<Accessory["slot"], Readonly<Record<Detail, number>>>
> = {
  eyes: { low: 1, medium: 1.12, high: 1 },
  head: { low: 1.12, medium: 1.05, high: 1 },
  neck: { low: 1.12, medium: 1.05, high: 1 },
};

/** Where an accessory goes if not where its slot does. */
const SPOTS: Readonly<Record<string, "side" | "ears" | "scarf">> = {
  ribbon: "side",
  flower: "side",
  headphones: "ears",
  scarf: "scarf",
};

export interface Dress {
  readonly defs: string;
  /** On the pastry, below its face. */
  readonly neck: string;
  /** Clear lenses, below the eyes. */
  readonly lenses: string;
  readonly eyewear: string;
  readonly hat: string;
  /** Eyes not to draw, 0 on the left and 1 on the right. */
  readonly covered: readonly number[];
  readonly frame: Frame;
  /** The points that hats and collars are drawn by. */
  readonly points: readonly Point[];
  /** How much higher the face is. */
  readonly lift: number;
}

/** What the accessories `worn` add to the picture of a pastry. */
export function dress({
  ids,
  worn,
  shape: { lobes, face, fit, feet },
  glaze,
  shade,
  detail,
}: {
  /** Leads the ids in it. */
  readonly ids: string;
  readonly worn: readonly Accessory[];
  readonly shape: Shape;
  /** The name of the glaze, and its color in a shadow. */
  readonly glaze: string;
  readonly shade: string;
  readonly detail: Detail;
}): Dress {
  const easel = new Easel(ids, glaze, detail);
  const layers = { eyes: "", head: "", neck: "" };
  const [left, top, right, bottom] = fit.room;
  // With what can be seen of its shadow on the ground.
  let box: Box = [left, top, right, Math.max(bottom, feet[1] + 3)];
  let lenses = "";
  let covered: readonly number[] = [];
  const points: Point[] = [];
  const lift = worn.some(({ slot }) => slot === "neck") ? 2.6 : 0;
  for (const { slot, id } of worn) {
    const art = arts[id];
    if (!art) continue;
    const spot = SPOTS[id] ?? slot;
    const [x, y, turn = 0, size = 1]: Anchor =
      spot === "eyes" ? [face[0], face[1] - lift, face[2]] : fit[spot];
    const scale =
      size * (spot === "ears" || spot === "scarf" ? 1 : SIZES[slot][detail]);
    const place = text`<g transform="translate(${x} ${y}) rotate(${turn}) scale(${scale})">`;
    const drawn = art(easel, fit);
    const { shadow, points: own } = easel.finish(shade);
    layers[slot] =
      `<g clip-path="url(#${ids}skin)">${place}${shadow}${slot === "eyes" ? easel.strap : ""}</g></g>` +
      `${place}${drawn}</g>`;
    if (slot === "eyes") {
      if (easel.beneath) lenses = `${place}${easel.beneath}</g>`;
      covered = COVERED[id] ?? [];
    } else {
      const anchor: Anchor = [x, y, turn, scale];
      points.push(...placed(own, anchor));
      box = union(box, bounds(placed(corners(bounds(own)), anchor)));
    }
  }
  return {
    defs:
      worn.length > 0
        ? `<defs><clipPath id="${ids}skin">${lobes.map((d) => `<path d="${d}"/>`).join("")}</clipPath>${easel.defs}</defs>`
        : "",
    neck: layers.neck,
    lenses,
    eyewear: layers.eyes,
    hat: layers.head,
    covered,
    frame: framed(box),
    points,
    lift,
  };
}
