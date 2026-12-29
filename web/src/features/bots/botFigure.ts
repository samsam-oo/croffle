import glazes from "./glazes.json";
import { dress, type Accessory, type Dress, type Fit } from "./accessories";
import { chosen } from "./look";

/**
 * The pictures of bots without a photo: little glossy pastries with a face.
 *
 * Each is an SVG image of its own, not part of the page. A chat list shows a
 * hundred of them and a chat one per turn, which as elements would be ten
 * times all the rest; as an image, the browser keeps one for all its places.
 * An image cannot read the page's tokens, so its colors are in glazes.json.
 */

interface Shape {
  readonly id: string;
  /** Lobes of dough, back to front; the last one carries the face. */
  readonly lobes: readonly string[];
  /** The waffle iron's print, bent over the body and smaller at its edge. */
  readonly dents: readonly string[];
  readonly face: readonly [x: number, y: number, turn?: number];
  readonly fit: Fit;
}

/**
 * Drawn on a 64×64 grid, broad enough to tell apart at 20px. A name gives one
 * by its place here, so the order stays.
 */
const shapes: readonly Shape[] = [
  {
    id: "crescent",
    lobes: [
      "M4 30C1 37 1.5 46.5 6.5 52.5C10.5 57.3 18.5 58.8 21.8 56.4C24.6 54.3 22.8 50 20.5 45C17 37 10 28 4 30Z",
      "M60 30C63 37 62.5 46.5 57.5 52.5C53.5 57.3 45.5 58.8 42.2 56.4C39.4 54.3 41.2 50 43.5 45C47 37 54 28 60 30Z",
      "M22 9.5C13 10 5 17.5 3 28C1.5 36 3.5 42 9 45C14.5 47.8 21.5 46 25.5 41C30 35 30 10 22 9.5Z",
      "M42 9.5C51 10 59 17.5 61 28C62.5 36 60.5 42 55 45C49.5 47.8 42.5 46 38.5 41C34 35 34 10 42 9.5Z",
      "M32 5.5C40.5 5.5 47.5 7.5 48.5 14.5C49.5 22.5 46.5 33 43.5 38.5C41.3 42.3 37.5 43.5 32 43.5C26.5 43.5 22.7 42.3 20.5 38.5C17.5 33 14.5 22.5 15.5 14.5C16.5 7.5 23.5 5.5 32 5.5Z",
    ],
    dents: [
      "M25.2 11.3L27.3 11.2Q29.9 11.2 29.9 13.7L29.9 15.7Q29.9 18.4 27.1 18.4L25 18.5Q22.4 18.5 22.5 15.9L22.6 13.9Q22.7 11.4 25.2 11.3Z",
      "M36.7 11.2L38.8 11.3Q41.3 11.4 41.4 13.9L41.5 15.9Q41.6 18.5 39 18.5L36.9 18.4Q34.1 18.4 34.1 15.7L34.1 13.7Q34.1 11.2 36.7 11.2Z",
    ],
    face: [32, 28.5],
    fit: {
      head: [32, 10],
      side: [21, 10.5, -16],
      neck: [32, 41.5],
      scarf: [32, 40.5],
      ears: [32, 26],
      wrap: 29.4,
      band: { away: 20, top: 5 },
      room: [2.1, 5.5, 61.8, 57.5],
    },
  },
  {
    id: "waffle",
    lobes: [
      "M32 7.2C35 7.2 38 5 44 5C53 5 59 11 59 20C59 26 56.8 29 56.8 32C56.8 35 59 38 59 44C59 53 53 59 44 59C38 59 35 56.8 32 56.8C29 56.8 26 59 20 59C11 59 5 53 5 44C5 38 7.2 35 7.2 32C7.2 29 5 26 5 20C5 11 11 5 20 5C26 5 29 7.2 32 7.2Z",
    ],
    dents: [
      "M18.9 13.7L21.3 13.4Q24.5 13.1 24.3 16L24.2 18.4Q24 21.8 20.6 21.9L18 22.1Q14.9 22.3 15.3 19.2L15.6 16.9Q16.1 14.2 18.9 13.7Z",
      "M30.7 12.9L33.3 12.9Q36.7 13 36.9 15.9L37 18.3Q37 21.7 33.4 21.6L30.6 21.6Q27 21.7 27 18.3L27.1 15.9Q27.3 13 30.7 12.9Z",
      "M42.7 13.4L45.1 13.7Q47.9 14.2 48.4 16.9L48.7 19.2Q49.1 22.3 46 22.1L43.4 21.9Q40 21.8 39.8 18.4L39.7 16Q39.5 13.1 42.7 13.4Z",
    ],
    face: [32, 36],
    fit: {
      head: [32, 11.5],
      side: [17, 11, -18],
      neck: [32, 50.5],
      scarf: [32, 48.5],
      ears: [32, 33],
      wrap: 26.6,
      band: { away: 25, top: 6.5 },
      room: [5, 5, 59, 59],
    },
  },
  {
    id: "triangle",
    lobes: [
      "M34 5.5C38.8 5.2 42 8 44.5 13L58 39C63 49 59 57.3 49 57.5L22 58C12 58.2 7.5 50 11.8 41L24.5 12.5C26.5 8 29.5 5.8 34 5.5Z",
      "M27.5 6C32.3 5.7 35.5 8.5 38 13.5L51.5 39.5C56.5 49.5 52.5 57.8 42.5 58L15.5 58.5C5.5 58.7 1 50.5 5.3 41.5L18 13C20 8.5 23 6.3 27.5 6Z",
    ],
    dents: [
      "M27 16.3L29 16.3Q31.7 16.4 31.8 18.5L31.9 20.3Q32 22.8 29.1 22.7L26.9 22.7Q24 22.8 24.1 20.3L24.2 18.5Q24.3 16.4 27 16.3Z",
      "M21.7 24L23.9 24Q26.8 23.9 26.8 26.6L26.8 28.8Q26.7 31.8 23.7 31.8L21.4 31.8Q18.5 31.9 18.6 29L18.7 26.8Q18.9 24.2 21.7 24Z",
      "M32.1 24L34.3 24Q37.1 24.2 37.3 26.8L37.4 29Q37.5 31.9 34.6 31.8L32.3 31.8Q29.3 31.8 29.2 28.8L29.2 26.6Q29.2 23.9 32.1 24Z",
    ],
    face: [28.5, 41],
    fit: {
      head: [27.5, 12.5, 0, 0.9],
      side: [22, 15.5, -24],
      neck: [28.5, 53],
      scarf: [28.3, 52],
      ears: [28.5, 37],
      wrap: 25,
      band: { away: 20.5, top: 7 },
      room: [3.6, 5.4, 60.1, 58.5],
    },
  },
  {
    id: "twist",
    lobes: [
      "M29.91 39.99C47.34 34.33 52.94 34.82 55.35 42.24S53.52 53.35 36.09 59.01S13.06 64.18 10.65 56.76S12.48 45.65 29.91 39.99Z",
      "M27.91 4.99C45.34 -0.67 50.94 -0.18 53.35 7.24S51.52 18.35 34.09 24.01S11.06 29.18 8.65 21.76S10.48 10.65 27.91 4.99Z",
      "M27.83 19.16C47.71 12.7 54.98 13.74 58.15 23.5S56.05 38.38 36.17 44.84S9.02 50.26 5.85 40.5S7.95 25.62 27.83 19.16Z",
    ],
    dents: [
      "M19.6 13.2L21.5 12.5Q23.9 11.7 24.7 14.2L25.3 16.2Q26.2 18.7 23.7 19.5L21.8 20Q19.5 20.8 18.7 18.3L18 16.4Q17.3 14 19.6 13.2Z",
      "M28.5 10.2L30.4 9.6Q33 8.8 33.8 11.3L34.4 13.2Q35.2 15.8 32.7 16.6L30.8 17.2Q28.2 18 27.4 15.5L26.8 13.6Q26 11 28.5 10.2Z",
      "M37.5 7.3L39.4 6.8Q41.7 6 42.5 8.5L43.2 10.4Q43.9 12.8 41.6 13.6L39.7 14.3Q37.3 15.1 36.5 12.6L35.9 10.6Q35 8.1 37.5 7.3Z",
    ],
    face: [32, 32, -6],
    fit: {
      head: [29.8, 10.5, -17],
      side: [17.5, 15, -28],
      neck: [33.4, 45.6, -10],
      scarf: [33.2, 47, -17],
      ears: [32, 32, -10],
      wrap: 24.4,
      band: { away: 26, top: 5.5 },
      room: [4.9, 1.1, 59, 62.8],
    },
  },
  {
    id: "round",
    lobes: [
      "M57.96 42.75C57.26 44.45 55.74 45.77 54.12 46.78C52.5 47.79 50.91 48.59 49.75 49.75C48.59 50.91 47.79 52.5 46.78 54.12C45.77 55.74 44.45 57.26 42.75 57.96C41.05 58.66 39.05 58.52 37.19 58.09C35.33 57.66 33.64 57.1 32 57.1C30.36 57.1 28.67 57.66 26.81 58.09C24.95 58.52 22.95 58.66 21.25 57.96C19.55 57.26 18.23 55.74 17.22 54.12C16.21 52.5 15.41 50.91 14.25 49.75C13.09 48.59 11.5 47.79 9.88 46.78C8.26 45.77 6.74 44.45 6.04 42.75C5.34 41.05 5.48 39.05 5.91 37.19C6.34 35.33 6.9 33.64 6.9 32C6.9 30.36 6.34 28.67 5.91 26.81C5.48 24.95 5.34 22.95 6.04 21.25C6.74 19.55 8.26 18.23 9.88 17.22C11.5 16.21 13.09 15.41 14.25 14.25C15.41 13.09 16.21 11.5 17.22 9.88C18.23 8.26 19.55 6.74 21.25 6.04C22.95 5.34 24.95 5.48 26.81 5.91C28.67 6.34 30.36 6.9 32 6.9C33.64 6.9 35.33 6.34 37.19 5.91C39.05 5.48 41.05 5.34 42.75 6.04C44.45 6.74 45.77 8.26 46.78 9.88C47.79 11.5 48.59 13.09 49.75 14.25C50.91 15.41 52.5 16.21 54.12 17.22C55.74 18.23 57.26 19.55 57.96 21.25C58.66 22.95 58.52 24.95 58.09 26.81C57.66 28.67 57.1 30.36 57.1 32C57.1 33.64 57.66 35.33 58.09 37.19C58.52 39.05 58.66 41.05 57.96 42.75Z",
    ],
    dents: [
      "M20.4 15.9L22.6 15.7Q25.4 15.6 25.3 18.2L25.2 20.4Q25.1 23.3 22.1 23.4L19.9 23.5Q17.1 23.7 17.3 20.9L17.5 18.8Q17.8 16.2 20.4 15.9Z",
      "M30.9 13.6L33.1 13.6Q36.1 13.6 36.2 16.2L36.2 18.3Q36.3 21.1 33.2 21.1L30.8 21.1Q27.7 21.1 27.8 18.3L27.8 16.2Q27.9 13.6 30.9 13.6Z",
      "M41.4 15.7L43.6 15.9Q46.2 16.2 46.5 18.8L46.7 20.9Q46.9 23.7 44.1 23.5L41.9 23.4Q38.9 23.3 38.8 20.4L38.7 18.2Q38.6 15.6 41.4 15.7Z",
    ],
    face: [32, 36],
    fit: {
      head: [32, 10.5],
      side: [18, 14, -30],
      neck: [32, 50.5],
      scarf: [32, 48.8],
      ears: [32, 33],
      wrap: 22.4,
      band: { away: 24.5, top: 5.5 },
      room: [5.5, 5.5, 58.5, 58.5],
    },
  },
  {
    id: "heart",
    lobes: [
      "M32 14C35.5 8 41 5 47 5.5C55.5 6.3 61 13.5 60.5 23C59.8 36 49.5 47 40 55.3C34.8 59.8 29.2 59.8 24 55.3C14.5 47 4.2 36 3.5 23C3 13.5 8.5 6.3 17 5.5C23 5 28.5 8 32 14Z",
    ],
    dents: [
      "M41.2 8.8L43.1 9.1Q45.7 9.7 45.1 12.2L44.7 14.1Q44.2 16.7 41.6 16.2L39.6 15.7Q37.1 15.2 37.7 12.7L38.1 10.7Q38.7 8.3 41.2 8.8Z",
      "M50.3 10.7L52.3 11.1Q54.7 11.7 54.2 14.2L53.9 16.1Q53.3 18.7 50.8 18.1L48.9 17.7Q46.3 17.2 46.8 14.6L47.3 12.6Q47.8 10.1 50.3 10.7Z",
      "M48.4 19.8L50.4 20.3Q52.9 20.8 52.3 23.3L51.9 25.3Q51.3 27.7 48.8 27.2L46.9 26.9Q44.3 26.3 44.9 23.8L45.3 21.9Q45.8 19.3 48.4 19.8Z",
    ],
    face: [32, 32],
    fit: {
      head: [32, 14],
      side: [17.5, 11, -18],
      neck: [32, 46],
      scarf: [32, 44.6],
      ears: [32, 28],
      wrap: 20.6,
      band: { away: 27, top: 11 },
      room: [3.4, 5.4, 60.6, 58.6],
    },
  },
  {
    id: "bite",
    lobes: [
      "M32 7.2C33.6 7.2 35 6.5 36.8 5.9C40.5 4.7 43 6.8 42.6 10.3C42.2 14.6 44 17.3 47 17.6C48.2 17.7 48.7 18.4 48.9 19.4C49.5 22 52 23.2 54.8 22.6C58.6 21.8 60.3 24.5 58.8 27.6C57.8 29.6 56.8 30.6 56.8 32C56.8 35 59 38 59 44C59 53 53 59 44 59C38 59 35 56.8 32 56.8C29 56.8 26 59 20 59C11 59 5 53 5 44C5 38 7.2 35 7.2 32C7.2 29 5 26 5 20C5 11 11 5 20 5C26 5 29 7.2 32 7.2Z",
    ],
    dents: [
      "M18.3 14.3L20.7 14Q23.9 13.7 23.7 16.6L23.5 19Q23.3 22.4 19.9 22.6L17.4 22.7Q14.3 23 14.7 19.8L15 17.5Q15.5 14.8 18.3 14.3Z",
      "M30.7 13.4L33.3 13.4Q36.7 13.5 36.9 16.4L37 18.9Q37.1 22.3 33.4 22.2L30.6 22.2Q26.9 22.3 27 18.9L27.1 16.4Q27.3 13.5 30.7 13.4Z",
    ],
    face: [30, 37],
    fit: {
      head: [25, 11.5, -4],
      side: [17, 11, -18],
      neck: [30, 51],
      scarf: [32, 49.4],
      ears: [31, 37],
      wrap: 26.6,
      band: { away: 24.5, top: 6.5 },
      room: [5, 5, 59.3, 59],
    },
  },
];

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

/** What shades a lobe: strokes that, stacked, round off a flat fill. */
type Steps = readonly (readonly [width: number, opacity: number])[];

/** Light above and shade below. */
const BEVEL: Steps = [
  [18, 0.12],
  [14, 0.12],
  [10.5, 0.13],
  [7.5, 0.14],
  [5, 0.15],
  [2.8, 0.16],
];
/** Light coming back from below. */
const RIM: Steps = [
  [4.5, 0.14],
  [3, 0.2],
  [1.6, 0.42],
];
/** The reflection near the lit edge. */
const GLOSS: Steps = [
  [4.6, 0.16],
  [3.2, 0.24],
  [1.8, 0.5],
];
/** The shade of the lobe in front. */
const CAST: Steps = [
  [11, 0.07],
  [9, 0.08],
  [7, 0.09],
  [5, 0.11],
  [3, 0.13],
  [1.4, 0.15],
];

function strokes(d: string, paint: string, steps: Steps): string {
  return steps
    .map(
      ([width, opacity]) =>
        `<path d="${d}" stroke="${paint}" stroke-width="${String(width)}" stroke-opacity="${String(opacity)}"/>`,
    )
    .join("");
}

/** How much a picture shows, by the size it is for. */
export type Detail = "low" | "medium" | "high";

/** Around the center of the face. At 20px only the eyes read, drawn larger. */
const LOW_EYES = [
  "M-10.3 1a3.3 4.8 0 1 0 6.6 0a3.3 4.8 0 1 0 -6.6 0Z",
  "M3.7 1a3.3 4.8 0 1 0 6.6 0a3.3 4.8 0 1 0 -6.6 0Z",
];
const EYES = [
  "M-9.3 0a2.3 3.6 0 1 0 4.6 0a2.3 3.6 0 1 0 -4.6 0Z",
  "M4.7 0a2.3 3.6 0 1 0 4.6 0a2.3 3.6 0 1 0 -4.6 0Z",
];
const GLINTS = [
  "M-8.2 -1.7a0.7 0.95 0 1 0 1.4 0a0.7 0.95 0 1 0 -1.4 0Z",
  "M5.8 -1.7a0.7 0.95 0 1 0 1.4 0a0.7 0.95 0 1 0 -1.4 0Z",
];
const MOUTH =
  '<path d="M-2.6 4.2Q0 6.4 2.6 4.2" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>';

/** Without the eyes `covered`, and with the mouth lower below glasses. */
function features(detail: Detail, { covered, mouth }: Dress): string {
  const seen = (_: string, eye: number) => !covered.includes(eye);
  if (detail === "low") {
    // Within rims the eyes are the smaller ones, or both would run together.
    return `<path d="${(mouth > 0 ? EYES : LOW_EYES).filter(seen).join("")}"/>`;
  }
  return (
    `<path d="${EYES.filter(seen).join("")}"/>` +
    `<path d="${GLINTS.filter(seen).join("")}" fill="white" fill-opacity=".5"/>` +
    (mouth > 0
      ? `<g transform="translate(0 ${String(mouth)})">${MOUTH}</g>`
      : MOUTH)
  );
}

/** What `dress` answers for a bot that wears nothing. */
const NOTHING: Dress = {
  defs: "",
  below: "",
  above: "",
  covered: [],
  frame: "",
  lift: 0,
  mouth: 0,
};

function draw(
  { lobes, dents, face, fit }: Shape,
  glaze: (typeof glazes)[number],
  detail: Detail,
  worn: readonly Accessory[],
): string {
  const [x, y, turn = 0] = face;
  const { top, upper, lower, bottom, lit, deep, rim, ink } = glaze;
  const front = lobes.length - 1;
  const body = lobes.map((d, index) => {
    const ahead = lobes[index < front - 2 ? index + 2 : front] ?? d;
    return (
      `<clipPath id="lobe${String(index)}"><path d="${d}"/></clipPath>` +
      `<path d="${d}" fill="url(#body)"/>` +
      `<g clip-path="url(#lobe${String(index)})" fill="none">` +
      `<path d="${d}" fill="url(#glow)"/>` +
      strokes(d, "url(#bevel)", BEVEL) +
      `<path d="${d}" fill="url(#under)"/>` +
      `<path d="${d}" stroke="${lower}" stroke-width="1.1" stroke-opacity=".4"/>` +
      strokes(d, "url(#rim)", RIM) +
      (index < front ? strokes(ahead, deep, CAST) : "") +
      "</g>" +
      `<g fill="none" opacity="${index < front ? ".6" : "1"}" transform="translate(${String(x * 0.14)} ${String(y * 0.14)}) scale(.86)">` +
      strokes(d, "url(#gloss)", GLOSS) +
      "</g>"
    );
  });
  const print =
    detail === "low"
      ? ""
      : `<g fill="url(#dent)" stroke="url(#lip)" stroke-width=".8">${dents.map((d) => `<path d="${d}"/>`).join("")}</g>`;
  const extra =
    worn.length > 0
      ? dress({ worn, lobes, face, fit, glaze, detail })
      : NOTHING;
  const { defs, below, above, frame, lift } = extra;
  return (
    '<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">' +
    "<defs>" +
    `<linearGradient id="body" x1=".3" y1="0" x2=".62" y2="1"><stop offset=".02" stop-color="${top}"/><stop offset=".32" stop-color="${upper}"/><stop offset=".68" stop-color="${lower}"/><stop offset="1" stop-color="${bottom}"/></linearGradient>` +
    `<radialGradient id="glow" cx=".32" cy=".2" r=".55"><stop stop-color="${lit}" stop-opacity=".7"/><stop offset="1" stop-color="${lit}" stop-opacity="0"/></radialGradient>` +
    `<linearGradient id="bevel" x1=".2" y1="0" x2=".7" y2="1"><stop stop-color="${lit}"/><stop offset=".4" stop-color="${lit}" stop-opacity="0"/><stop offset=".5" stop-color="${deep}" stop-opacity="0"/><stop offset="1" stop-color="${deep}"/></linearGradient>` +
    `<radialGradient id="under" cx=".62" cy=".98" r=".42"><stop stop-color="${rim}" stop-opacity=".5"/><stop offset="1" stop-color="${rim}" stop-opacity="0"/></radialGradient>` +
    `<radialGradient id="rim" cx=".78" cy=".95" r=".6"><stop stop-color="${rim}"/><stop offset="1" stop-color="${rim}" stop-opacity="0"/></radialGradient>` +
    '<radialGradient id="gloss" cx=".2" cy=".08" r=".42"><stop offset=".1" stop-color="white"/><stop offset="1" stop-color="white" stop-opacity="0"/></radialGradient>' +
    `<radialGradient id="dent" cx=".68" cy=".78" r=".95"><stop offset=".1" stop-color="${bottom}" stop-opacity=".28"/><stop offset=".55" stop-color="${bottom}" stop-opacity=".52"/><stop offset="1" stop-color="${deep}" stop-opacity=".78"/></radialGradient>` +
    `<linearGradient id="lip" x1=".1" y1="0" x2=".7" y2="1"><stop offset=".1" stop-color="${deep}" stop-opacity=".3"/><stop offset=".45" stop-color="${lit}" stop-opacity="0"/><stop offset="1" stop-color="${lit}" stop-opacity=".8"/></linearGradient>` +
    defs +
    "</defs>" +
    (frame && `<g transform="${frame}">`) +
    body.join("") +
    print +
    below +
    `<g color="${ink}" fill="currentColor" transform="translate(${String(x)} ${String(Math.round((y - lift) * 100) / 100)}) rotate(${String(turn)}) scale(${detail === "medium" ? "1.12" : "1"})">` +
    features(detail, extra) +
    "</g>" +
    above +
    (frame && "</g>") +
    "</svg>"
  );
}

const WORN: readonly Accessory["slot"][] = ["eyes", "head", "neck"];

const drawn = new Map<string, string>();

/** The shape and the glaze a name alone gives. */
export function figureParts(name: string): {
  readonly shape: string;
  readonly glaze: string;
} {
  const h = hash(name);
  return {
    shape: shapes[h % shapes.length]?.id ?? "",
    glaze: glazes[Math.floor(h / shapes.length) % glazes.length]?.name ?? "",
  };
}

/**
 * The address of the picture for a bot's name and look: always the same one.
 * What the look leaves open the name decides, and words that name no part
 * change nothing.
 */
export function botFigure(name: string, detail: Detail, look = ""): string {
  const own = figureParts(name);
  const shape = chosen(look, "shape")?.id ?? own.shape;
  const glaze = chosen(look, "glaze")?.id ?? own.glaze;
  const worn = WORN.flatMap((slot) => {
    const id = chosen(look, slot)?.id;
    return id === undefined ? [] : [{ id, slot }];
  });
  const key = [detail, shape, glaze, ...worn.map(({ id }) => id)].join(" ");
  let url = drawn.get(key);
  if (url === undefined) {
    const form = shapes.find(({ id }) => id === shape);
    const colors = glazes.find((each) => each.name === glaze);
    if (form === undefined || colors === undefined) return "";
    url = `data:image/svg+xml,${encodeURIComponent(draw(form, colors, detail, worn))}`;
    drawn.set(key, url);
  }
  return url;
}
