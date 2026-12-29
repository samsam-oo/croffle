import tones from "./tones.json";

/**
 * What figures are made of: soft, matte dough, lit from the upper left. The
 * body, the face and everything worn share it.
 */

export type Point = readonly [x: number, y: number];

/** Left, top, right and bottom. */
export type Box = readonly [number, number, number, number];

/** What shades a part; a glaze has them too. */
export interface Colors {
  readonly top: string;
  readonly upper: string;
  readonly lower: string;
  readonly bottom: string;
  readonly lit: string;
  readonly deep: string;
}

/** A template whose numbers are as short as the eye needs. */
export function text(
  { raw }: TemplateStringsArray,
  ...values: readonly (string | number)[]
): string {
  const short = values.map((value) =>
    typeof value === "number" ? Math.round(value * 100) / 100 : value,
  );
  return String.raw({ raw }, ...short);
}

/** `by` of the way from one hex color to another. */
export function mix(from: string, to: string, by: number): string {
  const part = (hex: string, index: number) =>
    parseInt(hex.slice(1 + index * 2, 3 + index * 2), 16);
  const parts = [0, 1, 2].map((index) =>
    Math.round(part(from, index) * (1 - by) + part(to, index) * by)
      .toString(16)
      .padStart(2, "0"),
  );
  return `#${parts.join("")}`;
}

const smooth = (t: number) => t * t * (3 - 2 * t);

/** Stops of a gradient that runs out without an edge, from `start` of its way. */
export function fade(paint: string, peak: number, start = 0): string {
  return Array.from({ length: 9 }, (_, index) => {
    const t = index / 8;
    const offset = (start + (1 - start) * t).toFixed(3);
    const opacity = (peak * (1 - smooth(t))).toFixed(3);
    return `<stop offset="${offset}" stop-color="${paint}" stop-opacity="${opacity}"/>`;
  }).join("");
}

/** Stops through several colors with no visible corner at any of them. */
export function blend(first: string, ...others: readonly string[]): string {
  const stop = (offset: number, color: string) =>
    `<stop offset="${offset.toFixed(3)}" stop-color="${color}"/>`;
  let from = first;
  let stops = stop(0, first);
  others.forEach((to, span) => {
    for (const t of [0.25, 0.5, 0.75, 1]) {
      stops += stop(
        (span + t) / others.length,
        mix(from, to, t * 0.6 + smooth(t) * 0.4),
      );
    }
    from = to;
  });
  return stops;
}

/**
 * A blur for what is drawn within `size` of `from`. In sRGB: in linear light,
 * 8 bits are too few for dark shades and show as steps.
 */
export const blur = (id: string, by: number, from: number, size: number) =>
  text`<filter id="${id}" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB" x="${from}" y="${from}" width="${size}" height="${size}"><feGaussianBlur stdDeviation="${by}"/></filter>`;

/** How far shade reaches into parts of growing thickness, and how soft it is. */
const DEPTHS = [
  { below: 3, reach: 0.35, soft: 0.35 },
  { below: 7, reach: 0.8, soft: 0.7 },
  { below: 13, reach: 1.5, soft: 1.2 },
  { below: Infinity, reach: 2.6, soft: 2 },
] as const;

/** What `shaded`, `seam` and `contact` blur by. */
export const blurs = (id: string) =>
  DEPTHS.map(({ soft }, index) =>
    blur(text`${id}blur${index}`, soft, -48, 96),
  ).join("") + blur(`${id}cast`, 1, -48, 96);

/** The matte shade of a color: a little lighter and grayer than its own. */
export const dusk = ({ lower, bottom }: Colors, by: number) =>
  mix(mix(lower, bottom, by), tones.gray, 0.1);

/** What a color becomes in a shadow. */
export const shadeOf = ({ bottom, deep }: Colors) => mix(bottom, deep, 0.45);

/** The paints of a worn part. */
export function tone(id: string, { top, upper, lower, lit }: Colors): string {
  return (
    `<linearGradient id="${id}" x1=".25" y1="0" x2=".72" y2="1">${blend(mix(top, upper, 0.55), mix(upper, lower, 0.6))}</linearGradient>` +
    `<radialGradient id="${id}-dome" cx=".33" cy=".22" r=".7">${fade(mix(lit, upper, 0.35), 0.5)}</radialGradient>`
  );
}

/**
 * The solid `shape`, shaded inside its edge as the body is, with `print` on
 * it. `ids` leads the ids of the blurs and `paint` is that of its tone.
 */
export function shaded({
  ids,
  shape,
  d,
  box: [left, top, right, bottom],
  paint,
  colors,
  print,
  low,
}: {
  readonly ids: string;
  readonly shape: string;
  readonly d: string;
  readonly box: Box;
  readonly paint: string;
  readonly colors: Colors;
  readonly print: string;
  readonly low: boolean;
}): string {
  const thick = Math.min(right - left, bottom - top);
  const depth = DEPTHS.findIndex(({ below }) => thick < below);
  const reach = DEPTHS[depth]?.reach ?? 0;
  const inside = (
    color: string,
    opacity: number,
    x: number,
    y: number,
    soft: number,
  ) =>
    text`<path d="M-48 -48H48V48H-48Z${d}" clip-rule="evenodd" fill-rule="evenodd" fill="${color}" fill-opacity="${opacity}" transform="translate(${x * reach} ${y * reach})" filter="url(#${ids}blur${soft})"/>`;
  return (
    `<use href="#${shape}" fill="url(#${paint})"/>` +
    `<g clip-path="url(#${shape}-in)">${print}<use href="#${shape}" fill="url(#${paint}-dome)"/>` +
    (low
      ? ""
      : inside(dusk(colors, 0.65), 0.8, -0.9, -1.25, depth) +
        inside(
          mix(colors.lit, colors.upper, 0.3),
          0.36,
          0.55,
          0.8,
          Math.max(0, depth - 1),
        )) +
    "</g>"
  );
}

/** A soft fold or seam. */
export const seam = (ids: string, d: string, deep: string, width: number) =>
  text`<path d="${d}" fill="none" stroke="${deep}" stroke-width="${width * 1.5}" stroke-opacity=".34" stroke-linecap="round" filter="url(#${ids}blur0)"/>`;

/**
 * The shadow of a part on the body: its silhouette, away from the light. Near
 * the part it is tight and darker, then it fades fast. None is on the lit side.
 */
export const contact = (
  ids: string,
  silhouette: string,
  shade: string,
  low: boolean,
) =>
  low
    ? `<g fill="${shade}" fill-opacity=".3" transform="translate(.8 1.3)">${silhouette}</g>`
    : `<g fill="${shade}" fill-opacity=".34" transform="translate(1.5 2.4)" filter="url(#${ids}cast)">${silhouette}</g>` +
      `<g fill="${shade}" fill-opacity=".42" transform="translate(.55 .9)" filter="url(#${ids}blur0)">${silhouette}</g>`;
