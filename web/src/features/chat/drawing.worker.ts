import { render, type RenderOptions } from "pele";

import type { Drawing, DrawingRequest } from "./drawing";

/**
 * What a message may ask for. Nothing in a diagram may point outside of it,
 * and one that takes long to lay out or is too large to read stays code.
 */
const LIMITS: RenderOptions = {
  links: false,
  images: false,
  limit: 20_000,
  maxEdges: 500,
  outputLimit: 1_000_000,
};
/** The longest side, in CSS px. */
const MAX_SIDE = 10_000;
/** How far one shrinks to fit; its labels, of 14 and 12 px, stay readable. */
const MIN_SCALE = 0.85;

function drawn({ source, font, room }: DrawingRequest): Drawing | null {
  try {
    const { svg, width, height, type } = render(source, {
      ...LIMITS,
      fontFamily: font,
      fontSize: 14,
      responsive: false,
      maxWidth: room,
    });
    if (Math.max(width, height) > MAX_SIDE) return null;
    const fit = room / width;
    const scale = fit >= MIN_SCALE && fit < 1 ? fit : 1;
    return { svg, width: width * scale, height: height * scale, type };
  } catch {
    // Not a diagram, or one that breaks a rule above.
    return null;
  }
}

self.onmessage = ({ data }: MessageEvent<DrawingRequest>) => {
  self.postMessage(drawn(data));
};
