import { useCallback, useSyncExternalStore } from "react";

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
  header: [40, 24],
  row: [40, 36],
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
