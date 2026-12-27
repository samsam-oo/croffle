import type RFB from "@novnc/novnc";
import { beforeEach, expect, it, vi } from "vitest";

import { FakeSocket } from "../../test/socket";
import { openScreen } from "./screen";

const SHIFT = 0xffe1;
const LETTER_A = 0x61;

/** What reached the VNC server, in order. */
let sent: string[] = [];

/**
 * noVNC's keyboard: its keys go through `sendKey`, and what is still held
 * is let go only once view-only or disconnecting, when nothing is sent.
 */
class FakeRfb extends EventTarget {
  static instances: FakeRfb[] = [];
  readonly #down = new Map<string, number>();
  #viewOnly = false;
  #connected = true;

  constructor() {
    super();
    FakeRfb.instances.push(this);
  }

  get viewOnly() {
    return this.#viewOnly;
  }

  set viewOnly(value: boolean) {
    this.#viewOnly = value;
    if (value) {
      this.#ungrab();
    }
  }

  #ungrab() {
    for (const code of this.#down.keys()) {
      this.key(code, false);
    }
  }

  key(code: string, down: boolean, keysym = this.#down.get(code) ?? 0) {
    if (down) {
      this.#down.set(code, keysym);
    } else {
      this.#down.delete(code);
    }
    this.sendKey(keysym, code, down);
  }

  sendKey(keysym: number, _code: string | null, down?: boolean) {
    if (this.#connected && !this.#viewOnly) {
      sent.push(`${down === true ? "+" : "-"}${keysym.toString(16)}`);
    }
  }

  disconnect() {
    this.#connected = false;
    this.#ungrab();
    sent.push("disconnect");
  }
}

/** Takes over a desktop called `name`. */
async function takeOver(name: string) {
  const session = openScreen({
    nodeId: 4,
    deviceKey: "0123456789abcdef".repeat(4),
    target: document.createElement("div"),
    onPhase: vi.fn(),
    load: () => Promise.resolve(FakeRfb as unknown as typeof RFB),
  });
  await vi.waitFor(() => {
    FakeSocket.latest().ready();
  });
  const rfb = FakeRfb.instances.at(-1);
  if (rfb === undefined) throw new Error("no viewer");
  rfb.dispatchEvent(new CustomEvent("desktopname", { detail: { name } }));
  session.setInteractive(true);
  return { session, rfb };
}

beforeEach(() => {
  sent = [];
  FakeRfb.instances = [];
  FakeSocket.sockets = [];
  vi.stubGlobal("WebSocket", FakeSocket);
});

it("releases only the keys still held, once, when handing back", async () => {
  const { session, rfb } = await takeOver("Office");
  rfb.key("KeyA", true, LETTER_A);
  rfb.key("KeyA", false);
  rfb.key("ShiftLeft", true, SHIFT);
  rfb.key("ShiftLeft", true, SHIFT);
  sent = [];

  session.setInteractive(false);
  expect(sent).toEqual(["-ffe1"]);
  session.setInteractive(true);
  session.setInteractive(false);
  session.close();
  expect(sent).toEqual(["-ffe1", "disconnect"]);
});

it("releases held keys before it disconnects under control", async () => {
  const { session, rfb } = await takeOver("Office");
  rfb.key("ShiftLeft", true, SHIFT);
  rfb.key("KeyA", true, LETTER_A);
  sent = [];

  session.close();
  expect(sent).toEqual(["-ffe1", "-61", "disconnect"]);
});

it("brackets each Windows takeover without enabling input during preview", async () => {
  const { session, rfb } = await takeOver("croffle Windows");
  session.setInteractive(true);
  rfb.key("ShiftLeft", true, SHIFT);
  session.setInteractive(false);
  rfb.key("KeyA", true, LETTER_A);
  session.setInteractive(true);
  session.setInteractive(false);
  expect(sent).toEqual(["+ffffff", "+ffe1", "-ffffff", "+ffffff", "-ffffff"]);
  session.close();
});

it("releases everything at once on the built-in screen", async () => {
  const { session, rfb } = await takeOver("croffle macOS");
  rfb.key("ShiftLeft", true, SHIFT);
  sent = [];

  session.setInteractive(false);
  session.close();
  expect(sent).toEqual(["-ffffff", "disconnect"]);
});
