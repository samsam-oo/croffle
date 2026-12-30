import { beforeEach, describe, expect, it, vi } from "vitest";

import { invoke } from "../connection/domainRpc";
import { autoOrganize, getTelemetry, securityNotifications } from "./api";

vi.mock("../connection/domainRpc", () => ({ invoke: vi.fn() }));

const call = vi.mocked(invoke);
function reply(raw: string, status = 200) {
  return {
    status,
    raw,
    etag: "",
    browser: false,
    mime: "",
    bytes: new Uint8Array(),
  };
}

beforeEach(() => {
  call.mockReset();
});

describe("settings RPC replies", () => {
  it("retains a structured refusal without exposing other response fields", async () => {
    call.mockResolvedValue(
      reply('{"error":"forbidden","detail":"private diagnostic"}', 403),
    );
    await expect(autoOrganize("device", true)).rejects.toMatchObject({
      name: "ServiceError",
      code: "forbidden",
      message: "forbidden",
    });
  });

  it("does not expose a malformed refusal as an error message", async () => {
    call.mockResolvedValue(reply('{"error":"private diagnostic"}', 503));
    await expect(securityNotifications("device")).rejects.toMatchObject({
      code: "unavailable",
      message: "unavailable",
    });
  });

  it("rejects non-boolean telemetry choices rather than coercing them", async () => {
    call.mockResolvedValue(
      reply('{"enabled":1,"asked":true,"configured":true}'),
    );
    await expect(getTelemetry("device")).rejects.toMatchObject({
      code: "invalid",
    });
  });
});
