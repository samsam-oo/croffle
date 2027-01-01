import type { Detail, Glaze } from "./body";
import { fade, mix, text } from "./material";
import {
  closed,
  EYE_SIZE,
  openness,
  type Eye,
  type Pose,
  type Rest,
} from "./poses";
import tones from "./tones.json";

/** What a face has to fit. */
export interface FaceRoom {
  readonly detail: Detail;
  /** Where glasses hold the eyes, from the middle to each. */
  readonly rims: number | undefined;
  /** How high the mouth can be below what is worn on the eyes. */
  readonly highest: number;
  /** The lowest the mouth can reach above a collar. */
  readonly lowest: number;
  /** How much of a look aside what it wears allows. */
  readonly free: number;
}

/** The attributes of each part of a face that has any. */
export type FaceParts = Readonly<
  Record<string, Readonly<Record<string, string>>>
>;

const STEPS = 26;

/** The outline around an eye's spine; round at both ends, whatever its shape. */
function outline({ w, up, down, arc, full }: Eye): string {
  const over: string[] = [];
  const under: string[] = [];
  for (let step = 0; step <= STEPS; step++) {
    const angle = (Math.PI * step) / STEPS;
    const t = -Math.cos(angle);
    const s = Math.pow(Math.max(0, Math.sin(angle)), full);
    const slope = (2 * arc * t) / w;
    const long = Math.hypot(1, slope);
    const [nx, ny] = [slope / long, -1 / long];
    const [x, y] = [t * w, -arc * (1 - t * t) + arc * 0.5];
    over.push(text`${x + nx * up * s} ${y + ny * up * s}`);
    under.unshift(text`${x - nx * down * s} ${y - ny * down * s}`);
  }
  return `M${over.join("L")}L${under.join("L")}Z`;
}

/** Each lip in two halves, so that `cat` can lift the middle between them. */
function lips({ mw: w, ma, mt, mb, smirk, cat }: Rest): string {
  const h = smirk * 0.4;
  const half = (a: number, b: number) => (a + b) / 2;
  const lip = (deep: number, side: 1 | -1) => {
    const [x, inner] = [w * side, w * ma * side];
    // From one corner to the other, along a curve that hangs by `deep`.
    const [y0, y1, y2, y3] =
      side < 0 ? [h, deep + h, deep, -smirk] : [-smirk, deep, deep + h, h];
    const [a1, middle, b2] = [half(y0, y1), half(y1, y2), half(y2, y3)];
    const [a2, b1] = [half(a1, middle), half(middle, b2)];
    const low = cat * 0.42;
    const near = half(half(x, inner), 0) - x * cat * 0.04;
    return (
      text`C${half(x, inner)} ${a1 + low} ${near} ${a2 + low} 0 ${half(a2, b1) - cat * 0.6}` +
      text`C${-near} ${b1 + low} ${-half(x, inner)} ${b2 + low} ${-x} ${y3}`
    );
  };
  return text`M${-w} ${h}${lip(mt, -1)}${lip(mb, 1)}Z`;
}

const between = (value: number, least: number, most: number) =>
  Math.max(least, Math.min(most, value));

/**
 * Puts a pose on a face. `blink` is how far the eyes are closed, `only` the
 * one eye that blinks, if not both.
 */
export function faceParts(
  room: FaceRoom,
  { left, right, rest: p }: Pose,
  blink = 0,
  only?: number,
): FaceParts {
  const { rims, highest, lowest } = room;
  const low = room.detail === "low";
  const gap = rims ?? p.gap;
  // Behind lenses or beside a patch there is little room to look around.
  const look = room.free * (low ? 1.4 : 1);
  const parts: Record<string, Record<string, string>> = {};
  /**
   * The hollow a feature sits in: none under a line, and none behind a lens,
   * where it would look like a glow.
   */
  const hollow = (
    part: string,
    w: number,
    h: number,
    y: number,
    deep: number,
  ) => {
    parts[part] = {
      opacity: text`${rims === undefined ? deep : 0}`,
      transform: text`translate(0 ${y})`,
    };
    const size = { rx: text`${w + 1.7}`, ry: text`${h + 1.7}` };
    parts[`${part}-far`] = size;
    parts[`${part}-near`] = size;
  };
  for (const [index, side, own] of [
    [0, -1, left],
    [1, 1, right],
  ] as const) {
    const n = String(index);
    // A line has nothing to close; an eye on its way to one closes less.
    const by =
      only === undefined || only === index
        ? blink * Math.min(1, openness(own) * 8)
        : 0;
    let eye = by > 0 ? closed(own, by) : own;
    if (low) {
      // At 20px eyes are larger and lines heavier, or neither would show.
      const size = rims === undefined ? 1.62 / EYE_SIZE : 1;
      eye = {
        ...eye,
        w: Math.max(2.1, eye.w * size),
        up: Math.max(1.05, eye.up * size),
        down: Math.max(1.05, eye.down * size),
        arc: eye.arc * 1.15,
        tilt: eye.tilt * 1.4,
      };
    }
    parts[`eye${n}`] = {
      transform: text`translate(${side * gap + p.gx * look} ${p.gy * look}) rotate(${eye.tilt * side})`,
    };
    parts[`ball${n}`] = { d: outline(eye) };
    // Light from the upper left, on both eyes alike; gone as an eye closes.
    const round = Math.min(eye.w, (eye.up + eye.down) / 2);
    const shine = text`${Math.max(0, openness(eye) * 1.5 - 0.5)}`;
    parts[`glint${n}`] = {
      opacity: shine,
      cx: text`${-eye.w * 0.3}`,
      cy: text`${-eye.up * 0.4}`,
      r: text`${round * (low ? 0.46 : 0.4)}`,
    };
    parts[`spark${n}`] = {
      opacity: shine,
      cx: text`${eye.w * 0.36}`,
      cy: text`${eye.down * 0.42}`,
      r: text`${round * 0.19}`,
    };
    hollow(
      `bed${n}`,
      eye.w,
      (eye.up + eye.down) / 2,
      (eye.down - eye.up) / 2,
      openness(eye),
    );
    const lift = index === 1 && p.brow0 < p.brow1 ? 1 - p.brow0 : 0;
    const above =
      p.browY - eye.up * 0.25 - lift * 1.2 - (rims === undefined ? 0 : 3.7);
    parts[`brow${n}`] = {
      opacity: text`${(index === 0 ? p.brow0 : p.brow1) * 0.85}`,
      transform: text`translate(${side * (gap + 0.1)} ${above}) rotate(${p.browA * side})`,
    };
    parts[`cheek${n}`] = {
      transform: text`translate(${side * (gap + 2.3) + p.gx * look * 0.6} ${p.drop * 0.72 + p.gy * look * 0.6})`,
    };
  }
  parts["cheeks"] = { opacity: text`${p.cheek}` };
  // Hung by its upper edge below the middle between the eyes: whatever opens
  // it, it grows down.
  const y =
    Math.max(p.drop + (low ? 0.9 : 0), highest) -
    Math.min(0, p.mt * 0.75) +
    p.gy * look * 0.75;
  const over = y + Math.max(0, p.mb * 0.75) + 0.8 - lowest;
  parts["mouth"] = {
    // At 20px a mouth is only worth its pixels when it is open.
    opacity: text`${low ? between((p.mb - p.mt - 2.3) / 0.5, 0, 1) : 1}`,
    transform: text`translate(${p.gx * look} ${y - between(over, 0, 2)})`,
  };
  hollow(
    "bed2",
    p.mw,
    (p.mb - p.mt) * 0.375,
    (p.mb + p.mt) * 0.375,
    between((p.mb - p.mt - 1.4) / 2, 0, 1),
  );
  parts["lips"] = { d: lips(p) };
  return parts;
}

/** A screen with fewer pixels to a CSS one draws a small glint as a smudge. */
const SHARP = 1.5;

/** Whether the eyes of a figure this large catch the light. */
export const shines = (detail: Detail): boolean =>
  detail === "high" || window.devicePixelRatio >= SHARP;

/**
 * A face around the middle between its eyes, with the attributes of `parts`.
 * What changes them later finds each part by `data-part`. Without the eyes
 * `covered`, 0 on the left and 1 on the right.
 */
export function face(
  id: string,
  glaze: Glaze,
  detail: Detail,
  covered: readonly number[],
  parts: FaceParts,
): string {
  const { ink, lower, bottom, deep, lit, rim, blush } = glaze;
  const low = detail === "low";
  const glints = shines(detail);
  const part = (name: string) =>
    ` data-part="${name}"` +
    Object.entries(parts[name] ?? {})
      .map(([key, value]) => ` ${key}="${value}"`)
      .join("");
  // A deep tone of the dough itself, never black.
  const dark = mix(ink, deep, low ? 0.3 : 0.58);
  // Pressed into the dough: a little shade on the side of the light, and the
  // far edge catches it.
  const bed = (name: string) =>
    low
      ? ""
      : `<g${part(name)}><ellipse${part(`${name}-far`)} cx=".5" cy=".62" fill="url(#${id}edge)"/><ellipse${part(`${name}-near`)} cx="-.22" cy="-.28" fill="url(#${id}hollow)"/></g>`;
  const eyes = ["0", "1"]
    .filter((_, index) => !covered.includes(index))
    .map(
      (n) =>
        `<g${part(`eye${n}`)}>${bed(`bed${n}`)}<path${part(`ball${n}`)} fill="url(#${id}ink)"/>` +
        (glints ? `<circle${part(`glint${n}`)} fill="${tones.light}"/>` : "") +
        (glints && !low
          ? `<circle${part(`spark${n}`)} fill="${tones.light}" fill-opacity=".8"/>`
          : "") +
        "</g>",
    );
  const cheek = (name: string) =>
    `<ellipse${part(name)} rx="4.4" ry="3" fill="url(#${id}cheek)"/>`;
  const brow = (name: string) =>
    `<path${part(name)} d="M-1.7 .35Q0 -.75 1.7 .35"/>`;
  return (
    `<defs><linearGradient id="${id}ink" x1=".2" y1="0" x2=".7" y2="1"><stop stop-color="${dark}"/><stop offset="1" stop-color="${mix(dark, deep, 0.25)}"/></linearGradient>` +
    `<radialGradient id="${id}cheek">${fade(mix(blush, lower, 0.06), low ? 0.8 : 0.74, 0.12)}</radialGradient>` +
    (low
      ? ""
      : `<radialGradient id="${id}hollow">${fade(mix(lower, bottom, 0.7), 0.36, 0.45)}</radialGradient>` +
        `<radialGradient id="${id}edge">${fade(mix(lit, rim, 0.4), 0.26, 0.5)}</radialGradient>`) +
    "</defs>" +
    `<g${part("cheeks")}>${cheek("cheek0")}${cheek("cheek1")}</g>` +
    (low
      ? ""
      : `<g fill="none" stroke="${mix(bottom, deep, 0.3)}" stroke-linecap="round" stroke-width="1.75">${brow("brow0")}${brow("brow1")}</g>`) +
    `<g data-part="gaze">${eyes.join("")}</g>` +
    `<g data-part="say"><g${part("mouth")}>${bed("bed2")}<path${part("lips")} fill="${dark}" stroke="${dark}" stroke-width="${low ? "1.9" : "1.25"}" stroke-linejoin="round" stroke-linecap="round"/></g></g>`
  );
}
