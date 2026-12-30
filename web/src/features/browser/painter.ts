import type { RefObject } from "react";
import { flushSync } from "react-dom";

import type { BrowserPage } from "./session";
import { BLANK_URL } from "./tabs";

/** Rows of a picture read back at a time to look for anything on it. */
const STRIP = 128;
/** One pixel of opaque white, as `getImageData` gives it. */
const WHITE = 0xffffffff;

/** Draws `picture` at its own size, one canvas pixel per page pixel. */
export async function drawPicture(
  canvas: HTMLCanvasElement | null | undefined,
  picture: Blob,
) {
  const bitmap = await createImageBitmap(picture);
  try {
    const context = canvas?.getContext("2d");
    if (
      canvas === null ||
      canvas === undefined ||
      context === null ||
      context === undefined
    ) {
      throw new Error("no canvas");
    }
    if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
    }
    context.drawImage(bitmap, 0, 0);
  } finally {
    bitmap.close();
  }
}

/** Whether nothing at all is on `canvas`, which holds the picture drawn. */
function isWhite(canvas: HTMLCanvasElement): boolean {
  const context = canvas.getContext("2d");
  if (context === null) {
    return false;
  }
  const { width, height } = canvas;
  for (let top = 0; top < height; top += STRIP) {
    const rows = Math.min(STRIP, height - top);
    const { data } = context.getImageData(0, top, width, rows);
    if (!new Uint32Array(data.buffer).every((pixel) => pixel === WHITE)) {
      return false;
    }
  }
  return true;
}

/**
 * Draws the pictures of one connection on the canvas of `target` and tells
 * `onBlank` for each whether it is an empty tab: `about:blank` with nothing on
 * it. The pixels are read back only for that address, and only when the
 * picture is not byte for byte the last one looked at. A null picture means
 * that the one drawn is now of the page given.
 */
export function painter(
  target: RefObject<HTMLCanvasElement | null>,
  onBlank: (blank: boolean) => void,
) {
  let seen: { readonly bytes: Uint8Array; readonly blank: boolean } | null =
    null;
  let covered = false;
  return async (picture: Blob | null, { url }: BrowserPage) => {
    // Before it is drawn, so that an empty page never shows in between.
    const empty = url === BLANK_URL;
    const bytes =
      empty && picture !== null
        ? new Uint8Array(await picture.arrayBuffer())
        : null;
    const canvas = target.current;
    if (picture !== null) {
      await drawPicture(canvas, picture);
    }
    if (!empty || canvas === null) {
      covered = false;
      onBlank(false);
      return;
    }
    let blank: boolean;
    if (bytes === null) {
      blank = isWhite(canvas);
    } else {
      if (
        seen?.bytes.length !== bytes.length ||
        !seen.bytes.every((byte, index) => byte === bytes[index])
      ) {
        seen = { bytes, blank: isWhite(canvas) };
      }
      ({ blank } = seen);
    }
    if (blank && !covered) {
      // Within the task that drew it, or the white picture may be painted
      // before the start screen covers it.
      flushSync(() => {
        onBlank(true);
      });
    } else {
      onBlank(blank);
    }
    covered = blank;
  };
}
