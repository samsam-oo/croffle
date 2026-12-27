import { encode } from "uqr";
import { expect, it, onTestFinished, vi } from "vitest";

import { readQrPhoto, scanQr } from "./scan";

const link = `https://engine.example.com/#pair=${"ab".repeat(32)}`;

/** Rasterize the same QR format as the issuing device without a DOM renderer. */
function qrPixels() {
  const { data, size } = encode(link, { border: 4 });
  const side = size * 6;
  const pixels = new Uint8ClampedArray(side * side * 4).fill(255);
  data.forEach((row, y) => {
    row.forEach((black, x) => {
      if (!black) return;
      for (let i = 0; i < 6; i++) {
        for (let j = 0; j < 6; j++) {
          const offset = ((y * 6 + i) * side + x * 6 + j) * 4;
          pixels.fill(0, offset, offset + 3);
        }
      }
    });
  });
  return { side, pixels };
}

function canvas(pixels?: Uint8ClampedArray) {
  const drawImage = vi.fn();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    drawImage,
    getImageData: () => ({ data: pixels }),
  } as unknown as CanvasRenderingContext2D);
  return drawImage;
}

function camera(side = 0) {
  const track = Object.assign(new EventTarget(), { stop: vi.fn() });
  const stream = { getTracks: () => [track] };
  const getUserMedia = vi.fn(() => Promise.resolve(stream));
  vi.stubGlobal("navigator", { mediaDevices: { getUserMedia } });
  const video = document.createElement("video");
  Object.defineProperties(video, {
    videoWidth: { value: side },
    videoHeight: { value: side },
    readyState: { value: side ? HTMLMediaElement.HAVE_CURRENT_DATA : 0 },
  });
  const play = vi.spyOn(video, "play").mockResolvedValue(undefined);
  const result = vi.fn();
  function start() {
    const stop = scanQr(video, result);
    onTestFinished(stop);
    return stop;
  }
  return { track, getUserMedia, video, play, result, start };
}

it("reads a real QR from the camera, releasing it before another event can report", async () => {
  const { side, pixels } = qrPixels();
  canvas(pixels);
  const { start, result, video, track } = camera(side);
  start();
  await vi.waitFor(() => {
    expect(result).toHaveBeenCalledWith({ text: link });
  });
  expect(track.stop).toHaveBeenCalledOnce();
  expect(video.srcObject).toBeNull();
  window.dispatchEvent(new Event("pagehide"));
  expect(result).toHaveBeenCalledOnce();
});

it("silently stops a camera granted after explicit cancellation", async () => {
  const { start, result, track, play } = camera();
  const stop = start();
  stop();
  await Promise.resolve();
  expect(track.stop).toHaveBeenCalledOnce();
  expect(play).not.toHaveBeenCalled();
  expect(result).not.toHaveBeenCalled();
});

it("reports denied permission without exposing camera errors", async () => {
  const { start, getUserMedia, result } = camera();
  getUserMedia.mockRejectedValue(
    new DOMException("private", "NotAllowedError"),
  );
  start();
  expect(result).not.toHaveBeenCalled();
  await vi.waitFor(() => {
    expect(result).toHaveBeenCalledWith({ error: "denied" });
  });
});

it("releases the stream when video playback fails", async () => {
  canvas();
  const { start, play, result, track, video } = camera();
  play.mockRejectedValue(new Error("cannot play"));
  start();
  await vi.waitFor(() => {
    expect(result).toHaveBeenCalledWith({ error: "unavailable" });
  });
  expect(track.stop).toHaveBeenCalledOnce();
  expect(video.srcObject).toBeNull();
});

it.each([
  ["pagehide", "cancelled"],
  ["visibilitychange", "cancelled"],
  ["ended", "unavailable"],
  ["error", "unavailable"],
] as const)(
  "stops during startup on %s, ignoring subsequent events",
  async (event, error) => {
    canvas();
    const { start, result, video, track } = camera();
    start();
    await Promise.resolve();
    if (event === "visibilitychange") {
      vi.spyOn(document, "hidden", "get").mockReturnValue(true);
      document.dispatchEvent(new Event(event));
    } else if (event === "pagehide") window.dispatchEvent(new Event(event));
    else if (event === "ended") track.dispatchEvent(new Event(event));
    else video.dispatchEvent(new Event(event));
    track.dispatchEvent(new Event("ended"));
    expect(result).toHaveBeenCalledExactlyOnceWith({ error });
    expect(track.stop).toHaveBeenCalledOnce();
    expect(video.srcObject).toBeNull();
  },
);

it("reads a captured QR photo and closes its bitmap", async () => {
  const { side, pixels } = qrPixels();
  canvas(pixels);
  const close = vi.fn();
  vi.stubGlobal("createImageBitmap", () =>
    Promise.resolve({ width: side, height: side, close }),
  );
  expect(await readQrPhoto(new File([], "photo.jpg"))).toBe(link);
  expect(close).toHaveBeenCalledOnce();
});

it("bounds a portrait capture and releases it even when the canvas fails", async () => {
  const draw = canvas();
  draw.mockImplementation(() => {
    throw new Error("cannot draw");
  });
  const bitmap = { width: 3000, height: 4000, close: vi.fn() };
  vi.stubGlobal("createImageBitmap", () => Promise.resolve(bitmap));
  expect(await readQrPhoto(new File([], "photo.jpg"))).toBeNull();
  expect(draw).toHaveBeenCalledWith(bitmap, 0, 0, 960, 1280);
  expect(bitmap.close).toHaveBeenCalledOnce();
});
