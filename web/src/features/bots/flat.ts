import { face, type FaceParts } from "./face";
import type { Figure } from "./figure";

/** A layer of a figure in its frame, if it has that one. */
export const framed = ({ frame }: Figure, inside: string): string =>
  inside && `<g transform="${frame}">${inside}</g>`;

/** The face on its seat, over clear lenses. */
export const features = (id: string, figure: Figure, parts: FaceParts) =>
  framed(
    figure,
    `${figure.lenses}<g transform="${figure.seat}">${face(id, figure.glaze, figure.room.detail, figure.covered, parts)}</g>`,
  );

/**
 * All of a pastry in one layer, as in its still picture. What is worn on the
 * face moves with it, by the transform `front`.
 */
export const flatPastry = (
  id: string,
  figure: Figure,
  parts: FaceParts,
  front: string,
): string =>
  framed(figure, figure.body) +
  `<g data-part="front" transform="${front}">${features(id, figure, parts)}${framed(figure, figure.eyewear)}</g>` +
  framed(figure, figure.hat);
