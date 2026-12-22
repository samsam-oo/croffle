import { act, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { TelemetryState } from "./api";
import { PrivacyPage } from "./PrivacyPage";
import { TelemetryNotice } from "./TelemetryNotice";
import { useTelemetry } from "./useTelemetry";

/** Not real keys; they only tell two devices apart. */
const KEY = "fake-device-key-for-tests-only";
const OTHER_KEY = "other-fake-device-key-for-tests";

interface Request {
  readonly key: string;
  readonly path: string;
  /** Answers it; a string is the engine's error code. */
  readonly answer: (reply: TelemetryState | string) => Promise<void>;
}

/** Every request sent, each unanswered until its test answers it. */
let requests: Request[] = [];

function send(path: string, init: RequestInit): Promise<Response> {
  return new Promise((resolve) => {
    requests.push({
      key: new Headers(init.headers).get("Authorization") ?? "",
      path,
      answer: (reply) =>
        act(async () => {
          resolve(
            typeof reply === "string"
              ? new Response(JSON.stringify({ error: reply }), { status: 503 })
              : new Response(JSON.stringify(reply)),
          );
          // The body is read and checked before the page hears of it.
          await new Promise((done) => {
            setTimeout(done, 0);
          });
        }),
    });
  });
}

/** The request sent last. */
function last(): Request {
  const request = requests.at(-1);
  if (request === undefined) throw new Error("nothing was sent");
  return request;
}

const UNASKED = { enabled: true, asked: false, configured: true };
const ON = { enabled: true, asked: true, configured: true };

function Page({
  deviceKey = KEY,
  online = true,
  revision = 0n,
}: {
  readonly deviceKey?: string;
  readonly online?: boolean;
  readonly revision?: bigint;
}) {
  const telemetry = useTelemetry(deviceKey, online, revision);
  return (
    <>
      <TelemetryNotice telemetry={telemetry} />
      <PrivacyPage telemetry={telemetry} />
    </>
  );
}

function question() {
  return screen.queryByRole("region", {
    name: "Share usage and crash reports?",
  });
}

function reports() {
  return requests.filter(({ path }) => path === "/api/telemetry/report");
}

beforeEach(() => {
  requests = [];
  vi.stubGlobal("fetch", vi.fn(send));
});

describe("the last known telemetry choice", () => {
  it("keeps the question through a failed check and a lost connection", async () => {
    const { rerender } = render(<Page />);
    await last().answer(UNASKED);
    const shown = question();
    expect(shown).toBeVisible();

    rerender(<Page revision={1n} />);
    await last().answer("unavailable");
    expect(question()).toBe(shown);
    expect(
      screen.getByText(/Could not check the current choice/u),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "Save choice" })).toBeDisabled();

    rerender(<Page revision={1n} online={false} />);
    expect(question()).toBe(shown);
    expect(screen.getByRole("button", { name: "Save choice" })).toBeDisabled();

    rerender(<Page revision={1n} />);
    expect(question()).toBe(shown);
    await last().answer(UNASKED);
    expect(question()).toBe(shown);
    expect(screen.getByRole("button", { name: "Save choice" })).toBeEnabled();
  });

  it("reports nothing on a choice the engine did not confirm again", async () => {
    const { rerender } = render(<Page />);
    await last().answer(ON);
    expect(reports()).toHaveLength(1);

    rerender(<Page revision={1n} />);
    await last().answer("unavailable");
    expect(screen.getByRole("switch")).not.toBeChecked();
    expect(screen.getByRole("switch")).toBeDisabled();
    const sent = requests.length;
    act(() => {
      window.dispatchEvent(new ErrorEvent("error", { message: "fake" }));
    });
    expect(requests).toHaveLength(sent);
  });

  it("forgets the choice once the engine refuses the device or another one pairs", async () => {
    const { rerender } = render(<Page />);
    await last().answer(UNASKED);
    rerender(<Page revision={1n} />);
    await last().answer("unauthorized");
    expect(question()).toBeNull();

    rerender(<Page revision={2n} />);
    await last().answer(UNASKED);
    expect(question()).toBeVisible();
    rerender(<Page revision={2n} deviceKey={OTHER_KEY} />);
    expect(question()).toBeNull();
    expect(last().key).toBe(`Bearer ${OTHER_KEY}`);
  });
});
