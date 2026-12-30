import { beforeEach, describe, expect, it, vi } from "vitest";

import { invoke } from "../connection/domainRpc";
import { MAX_IMAGE_BYTES } from "../connection";
import { chatImage } from "./images";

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
