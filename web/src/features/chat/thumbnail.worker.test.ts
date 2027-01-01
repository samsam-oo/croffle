import { expect, it, vi } from "vitest";

import type { ThumbnailReply } from "./thumbnails";

/** The start of a PNG or JPEG that says it is this large. */
function picture(type: "png" | "jpeg", width: number, height: number): Blob {
  const size = (at: DataView, offset: number, value: number, long: boolean) => {
    if (long) at.setUint32(offset, value);
    else at.setUint16(offset, value);
  };
  const bytes = new Uint8Array(32);
  const view = new DataView(bytes.buffer);
  if (type === "png") {
    bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    size(view, 16, width, true);
    size(view, 20, height, true);
  } else {
    bytes.set([0xff, 0xd8, 0xff, 0xc0, 0x00, 0x11, 0x08]);
    size(view, 7, height, false);
    size(view, 9, width, false);
  }
  return new Blob([bytes], { type: `image/${type}` });
}

it.each<
  [
    of: string,
    image: Blob,
    /** The height it is opened at; null where the picture has to do. */
    height: number | null,
  ]
>([
  ["a tall screenshot", picture("png", 2604, 4730), 698],
  ["a wide screenshot", picture("png", 4730, 2604), 448],
  // Lying on its side or not, both sides of the copy are long enough.
  ["a photo", picture("jpeg", 4000, 3000), 597],
  // Lying on its side, a copy this high would be far larger than the picture.
  ["a narrow panorama", picture("jpeg", 8000, 641), null],
  ["a picture hardly larger than its tile", picture("png", 500, 500), null],
  ["what states no size", new Blob(["?"], { type: "image/png" }), null],
])("opens %s only as large as its copy", async (_, image, height) => {
  const close = vi.fn();
  const open = vi.fn((_image: Blob, options: ImageBitmapOptions) =>
    Promise.resolve({
      width: 1,
      height: options.resizeHeight ?? 0,
      close,
    } as ImageBitmap),
  );
  vi.stubGlobal("createImageBitmap", open);
  const small = new Blob(["small"]);
  vi.stubGlobal(
    "OffscreenCanvas",
    class {
      getContext = () => ({ drawImage: vi.fn() });
      convertToBlob = () => Promise.resolve(small);
    },
  );
  const answered = new Promise<ThumbnailReply>((resolve) => {
    vi.stubGlobal("postMessage", resolve);
  });
  await import("./thumbnail.worker");
  self.onmessage?.(
    new MessageEvent("message", {
      data: { id: 1, image, width: 384, height: 448 },
    }),
  );
  expect(await answered).toEqual({
    id: 1,
    small: height === null ? null : small,
  });
  if (height === null) {
    expect(open).not.toHaveBeenCalled();
  } else {
    expect(open.mock.calls[0]?.[1].resizeHeight).toBe(height);
    expect(close).toHaveBeenCalledOnce();
  }
});
