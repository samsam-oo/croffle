import { bounds, dress, pointsOf, type Accessory } from "./accessories";
import { body, ground, type Detail, type Glaze } from "./body";
import type { FaceRoom } from "./face";
import glazes from "./glazes.json";
import { chosen } from "./look";
import { shadeOf, type Point } from "./material";
import type { Mood } from "./mood";
import type { Pose } from "./poses";
import { shapes, type Shape } from "./shapes";
import { poseOf, stanceOf, TEMPERS, type Temper } from "./temperaments";

/**
 * The drawing of a bot's character, which its still image (botFigure.ts) and
 * the live one (character.ts) put together each their own way.
 */

/** How a layer is moved, in units of the 64×64 grid, degrees and factors. */
export interface Placement {
  readonly x: number;
  readonly y: number;
  readonly turn: number;
  readonly sx: number;
  readonly sy: number;
}

/** Its layers, back to front, each SVG markup on the 64×64 grid. */
export interface Figure {
  readonly temper: Temper;
  readonly ground: string;
  /** With what is worn below the face, and what all layers refer to. */
  readonly body: string;
  /** Clear lenses, below the eyes. */
  readonly lenses: string;
  readonly eyewear: string;
  readonly hat: string;
  readonly glaze: Glaze;
  /** Eyes not to draw, 0 on the left and 1 on the right. */
  readonly covered: readonly number[];
  readonly room: FaceRoom;
  /** The transform of the face, and the one of every layer. */
  readonly seat: string;
  readonly frame: string;
  /** What the pastry turns and squashes about, and what the face does. */
  readonly feet: Point;
  readonly middle: Point;
  /** How much of a glance fits behind what it wears. */
  readonly roam: number;
  pose(mood: Mood): Pose;
  /** The whole pastry, and its face on it. */
  stance(mood: Mood): Placement;
  head(mood: Mood): Placement;
}

/** The edges of a still image, but for a hair. */
const [LEAST, MOST] = [0.3, 63.7];

/**
 * A stance that keeps all of `points` within a still image: moved aside or,
 * where that is not enough, a little smaller.
 */
function within(
  points: readonly Point[],
  [ox, oy]: Point,
  { x, y, turn, sx, sy }: Placement,
): Placement {
  const angle = (turn * Math.PI) / 180;
  const [cos, sin] = [Math.cos(angle), Math.sin(angle)];
  // How far it reaches from its feet.
  const [left, top, right, bottom] = bounds(
    points.map((point) => {
      const [px, py] = [(point[0] - ox) * sx, (point[1] - oy) * sy];
      return [px * cos - py * sin, px * sin + py * cos];
    }),
  );
  const size = Math.min(
    1,
    (MOST - LEAST) / (right - left),
    (oy + y - LEAST) / -top,
  );
  return {
    x: Math.min(
      MOST - ox - right * size,
      Math.max(LEAST - ox - left * size, x),
    ),
    y: Math.min(MOST - oy - bottom * size, y),
    turn,
    sx: sx * size,
    sy: sy * size,
  };
}

const WORN: readonly Accessory["slot"][] = ["eyes", "head", "neck"];

/** How the whole figure fades while its bot is offline. */
export const FADED = { saturate: 0.22, contrast: 0.88, opacity: 0.78 };

const short = (value: number) => String(Math.round(value * 1000) / 1000);

/**
 * Draws the figure of `words`, one of each kind of part and any accessories.
 * `id` leads the ids in it.
 */
export function drawFigure(
  id: string,
  words: string,
  detail: Detail,
): Figure | undefined {
  const find = <T>(
    slot: "shape" | "glaze" | "temper",
    key: keyof T,
    from: readonly T[],
  ) => {
    const part = chosen(words, slot)?.id;
    return from.find((each) => each[key] === part);
  };
  const shape = find<Shape>("shape", "id", shapes);
  const glaze = find<Glaze>("glaze", "name", glazes);
  const temper = find<Temper>("temper", "id", TEMPERS);
  if (!shape || !glaze || !temper) return undefined;
  const worn = WORN.flatMap((slot) => {
    const part = chosen(words, slot);
    return part ? [{ id: part.id, slot }] : [];
  });
  const { defs, neck, lenses, eyewear, hat, covered, frame, points, lift } =
    dress({
      ids: `${id}on-`,
      worn,
      shape,
      glaze: glaze.name,
      shade: shadeOf(glaze),
      detail,
    });
  const [x, y, turn, size] = shape.face;
  const larger = detail === "medium" ? 1.08 : 1;
  const middle: Point = [x, y - lift];
  const scale = size * larger;
  const own = (slot: Accessory["slot"]) =>
    worn.find((each) => each.slot === slot)?.id;
  const [eyes, collar] = [own("eyes"), own("neck")];
  const patched = eyes === "eyepatch";
  const [fx, fy, rx] = shape.feet;
  const inFrame = ([px, py]: Point): Point => [
    px * frame.scale + frame.x,
    py * frame.scale + frame.y,
  ];
  const feet = inFrame([fx, fy]);
  const [left, top, right, bottom] = shape.fit.room;
  // The points of its lobes, none further out than the dough itself.
  const outline = shape.lobes
    .flatMap(pointsOf)
    .map(([px, py]): Point => [
      Math.min(right, Math.max(left, px)),
      Math.min(bottom, Math.max(top, py)),
    ]);
  const reach = [...outline, ...points].map(inFrame);
  // Strapped on, a face can turn only as far as the strap allows.
  const turns = patched ? 0.25 : 1;
  const collarTop =
    collar === "scarf" ? shape.fit.scarf[1] - 6.6 : shape.fit.neck[1] - 6;
  return {
    temper,
    ground: ground(id, shape),
    body: defs + body(id, shape, glaze, detail) + neck,
    lenses,
    eyewear,
    hat,
    glaze,
    covered,
    room: {
      detail,
      rims:
        eyes === undefined || patched
          ? undefined
          : (7.7 * (detail === "medium" ? 1.12 : 1)) / scale,
      highest: eyes === undefined ? -Infinity : (patched ? 6.2 : 7.2) / scale,
      // Less what a drooping face slides down.
      lowest:
        collar === undefined
          ? Infinity
          : (collarTop - middle[1]) / scale - 1.2 - (temper.stance.ty ?? 0),
      free: eyes === undefined ? 1 : patched ? 0.25 : 0.45,
    },
    seat: `translate(${short(middle[0])} ${short(middle[1])}) rotate(${short(turn)}) scale(${short(scale)})`,
    frame: `translate(${short(frame.x)} ${short(frame.y)}) scale(${short(frame.scale)})`,
    feet,
    middle: inFrame(middle),
    // Nor may an eye slip off the dough that carries the face.
    roam: (eyes === undefined ? 0.5 : 0.3) * shape.roam,
    pose: (mood) => poseOf(temper, mood, shape),
    stance(mood) {
      const { rot, dy, sx, sy } = stanceOf(temper, mood, shape);
      // Tilting, it rises onto one side of what it stands on.
      const rise = Math.sin((Math.abs(rot) * Math.PI) / 180) * rx * 0.78;
      return within(reach, feet, { x: 0, y: dy - rise, turn: rot, sx, sy });
    },
    head(mood) {
      const { tx, ty, tilt } = stanceOf(temper, mood, shape);
      return { x: tx * turns, y: ty * turns, turn: tilt * turns, sx: 1, sy: 1 };
    },
  };
}

/** A placement about `origin` as an SVG transform. */
export function placedAbout(
  { x, y, turn, sx, sy }: Placement,
  [ox, oy]: Point,
): string {
  return `translate(${short(ox + x)} ${short(oy + y)}) rotate(${short(turn)}) scale(${short(sx)} ${short(sy)}) translate(${short(-ox)} ${short(-oy)})`;
}
