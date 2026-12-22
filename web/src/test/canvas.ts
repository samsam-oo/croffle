import { vi } from "vitest";

/**
 * jsdom draws nothing: every canvas reads as one plain shade, 0 to 255,
 * which the test sets, until the mocks are restored.
 */
export function plainCanvas(): { shade: number } {
  const picture = { shade: 40 };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
    () =>
      ({
        drawImage: () => undefined,
        getImageData: (
          _x: number,
          _y: number,
          width: number,
          height: number,
        ) => ({
          data: new Uint8ClampedArray(width * height * 4).fill(picture.shade),
        }),
      }) as never,
  );
  vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockImplementation(
    () => `data:image/jpeg;base64,${btoa(String(picture.shade))}`,
  );
  return picture;
}
