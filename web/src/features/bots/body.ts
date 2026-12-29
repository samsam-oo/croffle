import { blend, blur, dusk, fade, mix, text, type Colors } from "./material";
import type { Shape } from "./shapes";
import tones from "./tones.json";

/**
 * How much a picture shows, by the size it is for: `low` at 20px, `high` at
 * 80px, `medium` between.
 */
export type Detail = "low" | "medium" | "high";

export interface Glaze extends Colors {
  readonly name: string;
  readonly rim: string;
  readonly ink: string;
  readonly blush: string;
}

/** The shadow on the ground, one that suits light and dark pages. */
export function ground(id: string, { id: shape, feet }: Shape): string {
  const [x, y, rx] = feet;
  const spot = (away: number, width: number, height: number) =>
    text`<ellipse cx="${x + 0.6 + away}" cy="${y + 0.1}" rx="${width}" ry="${height}" fill="url(#${id}shadow)"/>`;
  return (
    `<defs><radialGradient id="${id}shadow">${fade(tones.ground, 0.95)}</radialGradient></defs>` +
    '<g opacity=".42">' +
    text`<ellipse cx="${x + 1.6}" cy="${y + 0.9}" rx="${rx + 5}" ry="4.4" fill="url(#${id}shadow)" opacity=".5"/>` +
    // A croissant stands on its two tips.
    (shape === "crescent"
      ? spot(-17.5, 11.5, 2.2) + spot(17.5, 11.5, 2.2)
      : spot(0, rx, 2.5)) +
    "</g>"
  );
}

/** The baked dough, without a face. */
export function body(
  id: string,
  { lobes, light }: Shape,
  glaze: Glaze,
  detail: Detail,
): string {
  const { top, upper, lower, bottom, lit, rim } = glaze;
  const front = lobes.length - 1;
  const [x, y, rx, ry, turn] = light;
  const shade = dusk(glaze, 0.62);
  const glow = mix(lit, top, 0.35);
  const defs =
    blur(`${id}far`, 5.2, -20, 104) +
    blur(`${id}near`, 3.2, -20, 104) +
    blur(`${id}meet`, 1.7, -20, 104) +
    `<linearGradient id="${id}base" x1=".24" y1="0" x2=".73" y2="1">${blend(mix(top, upper, 0.35), mix(upper, lower, 0.2), mix(upper, lower, 0.62))}</linearGradient>` +
    `<radialGradient id="${id}dome" cx=".33" cy=".22" r=".72">${fade(glow, 0.6)}</radialGradient>` +
    `<radialGradient id="${id}spot">${fade(mix(lit, tones.light, 0.45), detail === "low" ? 0.35 : 0.56)}</radialGradient>` +
    lobes
      .map(
        (d, index) =>
          text`<clipPath id="${id}lobe${index}"><path d="${d}"/></clipPath>`,
      )
      .join("");
  const dough = lobes.map((d, index) => {
    // Everything but the lobe: moved and blurred, it shades just inside the edge.
    const inside = (
      color: string,
      opacity: number,
      dx: number,
      dy: number,
      by: string,
    ) =>
      text`<path d="M-40 -40H104V104H-40Z${d}" fill-rule="evenodd" fill="${color}" fill-opacity="${opacity}" transform="translate(${dx} ${dy})" filter="url(#${id}${by})"/>`;
    const ahead = lobes[index < front - 2 ? index + 2 : front] ?? d;
    return (
      `<path d="${d}" fill="url(#${id}base)"/>` +
      text`<g clip-path="url(#${id}lobe${index})"><path d="${d}" fill="url(#${id}dome)"/>` +
      inside(shade, 0.78, -4.6, -6.4, "far") +
      inside(glow, 0.5, 2.6, 3.8, "near") +
      // Too fine to show at 20px.
      (detail === "low" ? "" : inside(rim, 0.2, -1.2, -1.4, "meet")) +
      // The dough in front keeps the light from this one.
      (index < front
        ? `<path d="${ahead}" fill="${mix(bottom, shade, 0.35)}" fill-opacity=".8" transform="translate(1.1 1.7)" filter="url(#${id}meet)"/>`
        : "") +
      "</g>"
    );
  });
  return (
    `<defs>${defs}</defs>${dough.join("")}` +
    text`<g clip-path="url(#${id}lobe${front})"><ellipse cx="${x}" cy="${y}" rx="${rx * 1.75}" ry="${ry * 1.75}" transform="rotate(${turn} ${x} ${y})" fill="url(#${id}spot)"/></g>`
  );
}
