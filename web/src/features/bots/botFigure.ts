import type { Detail } from "./body";
import { face, faceParts } from "./face";
import { drawFigure, FADED, placedAbout } from "./figure";
import glazes from "./glazes.json";
import { chosen, type Slot } from "./look";
import { text } from "./material";
import type { Mood } from "./mood";
import { shapes } from "./shapes";
import { TEMPERS } from "./temperaments";

/**
 * The pictures of bots without a photo: little matte pastries with a face.
 *
 * Each is an SVG image of its own, not part of the page. A chat list shows a
 * hundred of them and a chat one per turn, which as elements would be ten
 * times all the rest; as an image, the browser keeps one for all its places.
 * An image cannot read the page's tokens, so its colors are in glazes.json.
 * The one or two that move are elements instead (LiveFigure.tsx).
 */

/**
 * Seed of the name hash. Any fixed value keeps avatars stable; this one
 * makes a bot named 크로플 a caramel croissant.
 */
const SEED = 10_393_516;

/** FNV-1a over the name's code points, finished with the murmur3 mixer. */
function hash(name: string): number {
  let h = (0x811c9dc5 ^ SEED) >>> 0;
  for (const char of name) {
    h = Math.imul(h ^ (char.codePointAt(0) ?? 0), 0x01000193);
  }
  h ^= h >>> 16;
  h = Math.imul(h, 0x85ebca6b);
  h ^= h >>> 13;
  h = Math.imul(h, 0xc2b2ae35);
  h ^= h >>> 16;
  return h >>> 0;
}

/** The shape, the glaze and the temperament a name alone gives. */
export function figureParts(name: string): {
  readonly shape: string;
  readonly glaze: string;
  readonly temper: string;
} {
  const h = hash(name);
  const color = Math.floor(h / shapes.length);
  const temper = Math.floor(color / glazes.length);
  return {
    shape: shapes[h % shapes.length]?.id ?? "",
    glaze: glazes[color % glazes.length]?.name ?? "",
    temper: TEMPERS[temper % TEMPERS.length]?.id ?? "",
  };
}

const SLOTS: readonly Slot[] = [
  "shape",
  "glaze",
  "eyes",
  "head",
  "neck",
  "temper",
];

/**
 * All parts of the figure for a bot's name and look, always in the same
 * order. What the look leaves open the name decides, and words that name no
 * part are left out.
 */
export function figureWords(name: string, look = ""): string {
  const own: Partial<Record<Slot, string>> = figureParts(name);
  return SLOTS.map((slot) => chosen(look, slot)?.id ?? own[slot])
    .filter(Boolean)
    .join(" ");
}

function draw(words: string, detail: Detail, mood: Mood): string {
  const figure = drawFigure("p", words, detail);
  if (!figure) return "";
  const { frame, seat, room, glaze, covered, feet, middle } = figure;
  const layer = (inside: string) =>
    inside && `<g transform="${frame}">${inside}</g>`;
  const features = face(
    "p",
    glaze,
    detail,
    covered,
    faceParts(room, figure.pose(mood)),
  );
  const faded = mood === "offline";
  const { saturate, contrast, opacity } = FADED;
  const level = text`type="linear" slope="${contrast}" intercept="${(1 - contrast) / 2}"`;
  return (
    '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">' +
    (faded
      ? text`<filter id="faded" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB" x="0" y="0" width="64" height="64"><feColorMatrix type="saturate" values="${saturate}"/>` +
        `<feComponentTransfer><feFuncR ${level}/><feFuncG ${level}/><feFuncB ${level}/></feComponentTransfer></filter>` +
        text`<g filter="url(#faded)" opacity="${opacity}">`
      : "") +
    layer(figure.ground) +
    `<g transform="${placedAbout(figure.stance(mood), feet)}">` +
    layer(figure.body) +
    `<g transform="${placedAbout(figure.head(mood), middle)}">` +
    layer(`${figure.lenses}<g transform="${seat}">${features}</g>`) +
    layer(figure.eyewear) +
    "</g>" +
    layer(figure.hat) +
    "</g>" +
    (faded ? "</g>" : "") +
    "</svg>"
  );
}

const drawn = new Map<string, string>();

/** The address of a still picture: always the same one for the same bot. */
export function botFigure(
  name: string,
  detail: Detail,
  look = "",
  mood: Mood = "idle",
): string {
  const words = figureWords(name, look);
  const key = `${detail} ${mood} ${words}`;
  let url = drawn.get(key);
  if (url === undefined) {
    url = `data:image/svg+xml,${encodeURIComponent(draw(words, detail, mood))}`;
    drawn.set(key, url);
  }
  return url;
}
