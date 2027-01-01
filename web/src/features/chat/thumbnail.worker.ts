import { pixelSize } from "./pixelSize";
import type { ThumbnailReply, ThumbnailRequest } from "./thumbnails";

/** Where a picture states its size, past what a camera writes before it. */
const HEAD = 256 * 1024;
/** A copy that is hardly smaller is not worth having. */
const MAX_SCALE = 0.7;

/**
 * How high the copy is to be, or null where the picture itself has to do. A
 * JPEG may state its size lying on its side, so neither side of one is taken
 * for its height.
 */
async function heightFor({
  image,
  width: minWidth,
  height: minHeight,
}: ThumbnailRequest): Promise<number | null> {
  const size = pixelSize(
    new Uint8Array(await image.slice(0, HEAD).arrayBuffer()),
  );
  if (size === null) return null;
  const { width, height } = size;
  const upright = image.type === "image/png";
  if (upright) {
    const scale = Math.max(minWidth / width, minHeight / height);
    return scale > MAX_SCALE ? null : Math.round(scale * height);
  }
  const long = Math.max(width, height);
  const short = Math.min(width, height);
  const scale = Math.max(minWidth, minHeight) / short;
  // Lying on its side, the copy is larger by as much as the sides differ.
  return (scale * long) / short > MAX_SCALE ? null : Math.round(scale * long);
}

/** Opens the picture at the size of the copy, never all of it beside that. */
async function small(request: ThumbnailRequest): Promise<Blob | null> {
  const resizeHeight = await heightFor(request);
  if (resizeHeight === null) return null;
  const bitmap = await createImageBitmap(request.image, {
    imageOrientation: "from-image",
    resizeHeight,
    resizeQuality: "high",
  });
  const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
  canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
  bitmap.close();
  // PNG, as it may be clear in places.
  return canvas.convertToBlob({ type: "image/png" });
}

/** One at a time, as each takes the memory of a whole picture for a moment. */
let last: Promise<unknown> = Promise.resolve();

self.onmessage = ({ data }: MessageEvent<ThumbnailRequest>) => {
  last = last.then(async () => {
    const reply: ThumbnailReply = {
      id: data.id,
      small: await small(data).catch(() => null),
    };
    self.postMessage(reply);
  });
};
