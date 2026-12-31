import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { invoke } from "../connection/domainRpc";
import { MAX_IMAGE_BYTES } from "../connection";
import { RequestError } from "../connection/http";
import { chatImage, whenThere } from "./images";

vi.mock("../connection/domainRpc", () => ({ invoke: vi.fn() }));

const call = vi.mocked(invoke);
const png = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

function reply(bytes = png, mime = "image/png", status = 200) {
  return { status, raw: "", etag: "", browser: false, mime, bytes };
}

beforeEach(() => {
  call.mockReset();
});

describe("chat image RPC", () => {
  it("uses the image signature, not the claimed MIME type", async () => {
    call.mockResolvedValue(reply(png, "text/html"));
    const image = await chatImage("device", 7n, 0);
    expect(image.type).toBe("image/png");
    expect(new Uint8Array(await image.arrayBuffer())).toEqual(png);
  });

  it.each([
    reply(new Uint8Array([60, 104, 116, 109, 108, 62])),
    reply(png, ""),
    reply(png, "image/png", 403),
    reply(new Uint8Array(MAX_IMAGE_BYTES + 1)),
  ])(
    "rejects a refusal, non-image or oversized image (#$#)",
    async (response) => {
      call.mockResolvedValue(response);
      await expect(chatImage("device", 7n, 0)).rejects.toThrow("no image");
    },
  );
});

describe("what another server has yet to bring", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("is asked for until it is there, and counts as late after a minute", async () => {
    call.mockResolvedValue(reply(png, "", 409));
    const late = vi.fn();
    const image = whenThere(
      () => chatImage("device", 7n, 0),
      new AbortController().signal,
      late,
    );
    await vi.advanceTimersByTimeAsync(50_000);
    expect(late).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(late).toHaveBeenCalledOnce();
    call.mockResolvedValue(reply());
    await vi.advanceTimersByTimeAsync(30_000);
    expect((await image).type).toBe("image/png");
  });

  it("is asked for no more once nobody looks, nor after a refusal", async () => {
    const left = new AbortController();
    const ask = vi.fn(() => Promise.reject(new RequestError(409, "conflict")));
    const gone = expect(whenThere(ask, left.signal, vi.fn())).rejects.toThrow();
    await vi.advanceTimersByTimeAsync(500);
    left.abort();
    await gone;
    expect(ask).toHaveBeenCalledOnce();

    const refused = vi.fn(() =>
      Promise.reject(new RequestError(400, "invalid")),
    );
    await expect(
      whenThere(refused, new AbortController().signal, vi.fn()),
    ).rejects.toThrow();
    expect(refused).toHaveBeenCalledOnce();
  });
});
