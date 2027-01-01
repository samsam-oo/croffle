import type { Part } from "./act";
import type { FaceParts } from "./face";
import type { Figure } from "./figure";
import { SHEET, type Sheet } from "./figureBitmap";
import { features, flatPastry, framed } from "./flat";
import type { Point } from "./material";

/** A live figure as elements. */
export interface Built {
  /** What moves, each on its own. One element is the rig and its squash. */
  readonly moving: ReadonlyMap<Part, Element>;
  readonly stance: HTMLElement;
  /** Around all but the ground, for what it does besides its mood (Life). */
  readonly puppet: HTMLElement;
  /** Of a large figure; in any other it is part of the drawing. */
  readonly head: HTMLElement | undefined;
  /** What is painted once, to be moved as it is. */
  readonly layers: readonly (HTMLElement | SVGElement)[];
  /** What is drawn anew as the face changes, by `data-part`. */
  readonly parts: ReadonlyMap<string, Element>;
  /** Back to front. */
  readonly all: readonly [ground: Element, stance: Element];
}

/** Only a large figure is worth a layer for each part, and every frame. */
export const isLarge = ({ room }: Figure) => room.detail === "high";

const percent = (units: number) => `${((units / 64) * 100).toFixed(3)}%`;

/** A span as large as the figure, around what moves with it. */
function span(about: Point, ...inside: readonly Node[]): HTMLElement {
  const made = document.createElement("span");
  made.className = "absolute inset-0 block";
  made.style.transformOrigin = about.map(percent).join(" ");
  made.append(...inside);
  return made;
}

/**
 * Has a layer painted twice as large as it shows. Moved by parts of a pixel,
 * eyes a pixel high would blur, and be sharp again in the still picture.
 */
function sharpen<T extends HTMLElement | SVGElement>(layer: T): T {
  if (window.devicePixelRatio >= 2) return layer;
  const { style } = layer;
  style.width = style.height = "200%";
  style.transformOrigin = "0 0";
  style.transform = "scale(.5)";
  return layer;
}

/** A drawing. Parsed as a document of its own, so nothing in it could run. */
function drawing(inside: string): SVGElement {
  const { documentElement: svg } = new DOMParser().parseFromString(
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">${inside}</svg>`,
    "image/svg+xml",
  );
  if (!(svg instanceof SVGElement)) throw new TypeError("not an SVG");
  svg.setAttribute(
    "class",
    "absolute top-0 left-0 block h-full w-full overflow-visible",
  );
  return svg;
}

function partsOf(svg: Element): Map<string, Element> {
  return new Map(
    Array.from(svg.querySelectorAll("[data-part]"), (part) => [
      part.getAttribute("data-part") ?? "",
      part,
    ]),
  );
}

/** Draws a figure with this face; `id` leads the ids in it. */
export function build(id: string, figure: Figure, face: FaceParts): Built {
  return isLarge(figure) ? large(id, figure, face) : flat(id, figure, face);
}

/**
 * One layer, or a list of many would be hundreds. What else moves in a large
 * figure would do so by less than a pixel.
 */
function flat(id: string, figure: Figure, face: FaceParts): Built {
  const { feet } = figure;
  const pastry = sharpen(drawing(flatPastry(id, figure, face, "")));
  const rig = span(feet, pastry);
  const puppet = span(feet, rig);
  const stance = span(feet, puppet);
  return {
    moving: new Map([
      ["stance", stance],
      ["rig", rig],
      ["squash", rig],
    ]),
    stance,
    puppet,
    head: undefined,
    layers: [pastry],
    parts: partsOf(pastry),
    all: [drawing(framed(figure, figure.ground)), stance],
  };
}

function large(id: string, figure: Figure, face: FaceParts): Built {
  const { feet, middle } = figure;
  const layers: SVGElement[] = [];
  const layer = (inside: string) => {
    const made = sharpen(drawing(inside));
    layers.push(made);
    return made;
  };
  const front = layer(features(id, figure, face));
  const parts = partsOf(front);
  const worn = (inside: string) =>
    inside === "" ? [] : [layer(framed(figure, inside))];
  // Eyewear is apart from the face, as its shadow is not to be painted again
  // whenever an eye moves.
  const drift = span(middle, front, ...worn(figure.eyewear));
  const head = span(middle, drift);
  const hat = span(feet, ...worn(figure.hat));
  const rig = span(feet, layer(framed(figure, figure.body)), head, hat);
  const puppet = span(feet, rig);
  const stance = span(feet, puppet);
  const ground = span(feet, layer(framed(figure, figure.ground)));
  const moving = new Map<Part, Element>([
    ["ground", ground],
    ["stance", stance],
    ["rig", rig],
    ["squash", rig],
    ["head", head],
    ["drift", drift],
  ]);
  if (figure.hat !== "") moving.set("hat", hat);
  for (const name of ["gaze", "say"] as const) {
    const part = parts.get(name);
    if (part) moving.set(name, part);
  }
  return { moving, stance, puppet, head, layers, parts, all: [ground, stance] };
}

/** The bitmaps of a flat figure, to stand in for its drawings. */
export interface Pictures {
  readonly ground: Element;
  /** Of both of the next, one of which shows. */
  readonly layer: HTMLElement;
  readonly open: HTMLElement;
  readonly shut: HTMLElement;
}

function picture(address: string): HTMLImageElement {
  const image = new Image();
  image.alt = "";
  image.src = address;
  // Not `max-w-full`, which every other picture has.
  image.className = "absolute block max-w-none";
  const { style } = image;
  style.left = style.top = percent(SHEET.from);
  style.width = style.height = percent(SHEET.across);
  return image;
}

/** Resolves once they can take their place without a frame of nothing. */
export async function pictures(sheet: Sheet): Promise<Pictures> {
  const [ground, open, shut] = [
    picture(sheet.ground),
    picture(sheet.open),
    picture(sheet.shut),
  ];
  shut.style.visibility = "hidden";
  await Promise.all([ground.decode(), open.decode(), shut.decode()]);
  const layer = document.createElement("span");
  layer.className = "absolute top-0 left-0 block h-full w-full";
  layer.append(open, shut);
  return { ground, layer: sharpen(layer), open, shut };
}
