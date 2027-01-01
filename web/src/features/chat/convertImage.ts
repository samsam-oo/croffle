/**
 * Makes a JPEG the engine takes of any picture this browser can open, on this
 * device: smaller where it must be, upright, and white where it was clear.
 */
import { MAX_IMAGE_BYTES, MAX_IMAGES, MAX_IMAGES_BYTES } from "../connection";
import type { PixelSize } from "./pixelSize";

/** Longest side the engine takes, in pixels. */
const MAX_SIDE = 8000;
/** Most pixels the engine takes. */
const MAX_PIXELS = 40_000_000;
/** Most pixels opened, 4 bytes each in memory. */
const MAX_OPENED = 128_000_000;
/** Most pixels every browser draws; iPhones leave a larger canvas empty. */
const MAX_DRAWN = 4096 * 4096;
/** So that as many as a message holds fit into it together. */
const MAX_CONVERTED_BYTES = Math.floor(MAX_IMAGES_BYTES / MAX_IMAGES);
const QUALITIES = [0.85, 0.7];
const SMALLER = 0.75;

/** Whether a PNG or JPEG goes to the engine as it is. */
export function fitsUnchanged(bytes: number, size: PixelSize | null): boolean {
  return (
    bytes <= MAX_IMAGE_BYTES &&
    (size === null ||
      (Math.max(size.width, size.height) <= MAX_SIDE &&
        size.width * size.height <= MAX_PIXELS))
  );
}

/** Whether opening a picture of this size may take too much memory. */
export function opensLarge({ width, height }: PixelSize): boolean {
  return width * height > MAX_OPENED;
}

/** `image` as a JPEG, or null when this browser cannot open it. */
export async function convertImage(image: Blob): Promise<Blob | null> {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(image, { imageOrientation: "from-image" });
  } catch {
    return null;
  }
  const canvas = document.createElement("canvas");
  try {
    const { width, height } = bitmap;
    const context = canvas.getContext("2d", { alpha: false });
    if (context === null) return null;
    let scale = Math.min(
      1,
      MAX_SIDE / Math.max(width, height),
      Math.sqrt(MAX_DRAWN / (width * height)),
    );
    for (;;) {
      canvas.width = Math.max(1, Math.floor(width * scale));
      canvas.height = Math.max(1, Math.floor(height * scale));
      context.fillStyle = "white";
      context.fillRect(0, 0, canvas.width, canvas.height);
      context.imageSmoothingQuality = "high";
      context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      for (const quality of QUALITIES) {
        const jpeg = await new Promise<Blob | null>((resolve) => {
          canvas.toBlob(resolve, "image/jpeg", quality);
        });
        if (jpeg === null || jpeg.size <= MAX_CONVERTED_BYTES) return jpeg;
      }
      scale *= SMALLER;
    }
  } finally {
    // Frees both now instead of with the next garbage collection.
    bitmap.close();
    canvas.width = 0;
    canvas.height = 0;
  }
}
