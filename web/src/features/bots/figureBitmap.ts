import { useCallback, useSyncExternalStore } from "react";

import type { Detail } from "./body";
import { faceParts, shines } from "./face";
import { drawFigure, placedAbout } from "./figure";
import { flatPastry, framed } from "./flat";
import type { Mood } from "./mood";

/**
 * Bitmaps of the drawn avatars. WebKit draws an SVG image anew each time
 * something around it repaints, as a chat does for every line of a reply, so
 * each picture is drawn once for all its places, in exactly the pixels it
 * covers. They are PNG data URLs, as the engine's policy has no `blob:`.
 */

/** CSS pixels across, below and from the `lg` breakpoint in tokens.css. */
const WIDTHS = {
  sm: [20, 20],
  tile: [24, 24],
  md: [32, 32],
  lg: [40, 40],
  xl: [80, 80],
  thread: [32, 24],
  header: [32, 24],
  row: [40, 36],
  // As they show: a phone enlarges those of a row with two lines by half.
  list: [54, 36],
  "list-small": [36, 24],
  "list-pair": [33.75, 22.5],
  "list-pair-small": [28.5, 19],
} as const;
const WIDE = "(min-width: 64rem)";

export type BitmapSize = keyof typeof WIDTHS;

interface Picture {
  /** By pixels across; empty while one is drawn, or if it can't be. */
  readonly bitmaps: Map<number, string>;
  /** What each place showing it does when that may have changed. */
  readonly places: Set<() => void>;
}

/** By SVG address, so at most one for each picture there is. */
const pictures = new Map<string, Picture>();

interface Display {
  wide: boolean;
  ratio: number;
}

/** What the pixels depend on, once the first picture is shown. */
let display: Display | undefined;

function pixels(size: BitmapSize): number {
  if (!display) return 0;
  return Math.round(WIDTHS[size][display.wide ? 1 : 0] * display.ratio);
}

function updateAll() {
  for (const { places } of pictures.values()) {
    for (const update of places) update();
  }
}

function watchDisplay(): Display {
  const lg = window.matchMedia(WIDE);
  const now = { wide: lg.matches, ratio: window.devicePixelRatio };
  lg.addEventListener("change", () => {
    now.wide = lg.matches;
    updateAll();
  });
  // Zoom, or another screen. The query names one ratio, so ask anew each time.
  const watchRatio = () => {
    window
      .matchMedia(`(resolution: ${String(now.ratio)}dppx)`)
      .addEventListener(
        "change",
        () => {
          now.ratio = window.devicePixelRatio;
          for (const { bitmaps } of pictures.values()) bitmaps.clear();
          watchRatio();
          updateAll();
        },
        { once: true },
      );
  };
  watchRatio();
  return now;
}

/** The square of a figure's grid that its sheet shows, and its pixels. */
export const SHEET = { from: -8, across: 80 };
const SHEET_PIXELS = 160;

/** What a live figure shows in a mood while its face holds still. */
export interface Sheet {
  readonly ground: string;
  readonly open: string;
  /** With its eyes shut. */
  readonly shut: string;
}

const sheets = new Map<string, Promise<Sheet>>();
let drawing: Promise<unknown> = Promise.resolve();

/**
 * The bitmaps of a live figure. As elements it is a hundred shapes, clips and
 * blurs, which count anew in every frame that a page with many of them draws.
 * Rejects where there can be none.
 */
export function sheetOf(
  words: string,
  detail: Detail,
  mood: Mood,
): Promise<Sheet> {
  const key = `${detail} ${mood} ${String(shines(detail))} ${words}`;
  let sheet = sheets.get(key);
  if (!sheet) {
    sheet = drawing.then(() => drawSheet(words, detail, mood));
    // One after another, so that many hold up no frame for long.
    drawing = sheet.catch(() => undefined);
    sheets.set(key, sheet);
  }
  return sheet;
}

async function drawSheet(
  words: string,
  detail: Detail,
  mood: Mood,
): Promise<Sheet> {
  const figure = drawFigure("p", words, detail);
  if (!figure) throw new Error("no such figure");
  const { from, across } = SHEET;
  const box = `width="${String(across)}" height="${String(across)}" viewBox="${[from, from, across, across].join(" ")}"`;
  const draw = async (inside: string) => {
    const bitmap = await rasterize(
      `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" ${box}>${inside}</svg>`)}`,
      SHEET_PIXELS,
    );
    if (bitmap === "") throw new Error("no bitmaps here");
    return bitmap;
  };
  const pose = figure.pose(mood);
  const pastry = (blink: number) =>
    draw(
      flatPastry(
        "p",
        figure,
        faceParts(figure.room, pose, blink),
        placedAbout(figure.head(mood), figure.middle),
      ),
    );
  return {
    ground: await draw(framed(figure, figure.ground)),
    open: await pastry(0),
    shut: await pastry(1),
  };
}

async function rasterize(svg: string, across: number): Promise<string> {
  const image = new Image();
  image.src = svg;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = across;
  canvas.height = across;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) return "";
  context.drawImage(image, 0, 0, across, across);
  // Every picture has empty corners. A browser that resists fingerprinting
  // returns noise or white instead of what was drawn.
  if (context.getImageData(0, 0, 1, 1).data[3] !== 0) return "";
  const bitmap = canvas.toDataURL();
  // Decoded before it is shown, so that no frame is without a picture.
  image.src = bitmap;
  await image.decode();
  return bitmap;
}

function request(svg: string, { bitmaps, places }: Picture, across: number) {
  if (bitmaps.has(across)) return;
  bitmaps.set(across, "");
  void rasterize(svg, across).then(
    (bitmap) => {
      // Not if the pixel ratio changed meanwhile.
      if (bitmap === "" || !bitmaps.has(across)) return;
      bitmaps.set(across, bitmap);
      for (const update of places) update();
    },
    // The SVG stays.
    () => undefined,
  );
}

/**
 * The address to show `address`, an SVG image, by at `size`: itself until its
 * bitmap is ready. Without a size, as for a photo, always itself.
 */
export function useBitmap(
  address: string,
  size: BitmapSize | undefined,
): string {
  const subscribe = useCallback(
    (onChange: () => void) => {
      // Tests have no pictures to decode.
      if (!size || !("decode" in HTMLImageElement.prototype)) {
        return () => undefined;
      }
      display ??= watchDisplay();
      let picture = pictures.get(address);
      if (!picture) {
        picture = { bitmaps: new Map(), places: new Set() };
        pictures.set(address, picture);
      }
      const { places } = picture;
      const update = () => {
        request(address, picture, pixels(size));
        onChange();
      };
      places.add(update);
      update();
      return () => {
        places.delete(update);
      };
    },
    [address, size],
  );
  return useSyncExternalStore(subscribe, () => {
    if (!size) return address;
    const bitmap = pictures.get(address)?.bitmaps.get(pixels(size));
    return bitmap === undefined || bitmap === "" ? address : bitmap;
  });
}
