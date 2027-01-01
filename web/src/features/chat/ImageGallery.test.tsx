import { create } from "@bufbuild/protobuf";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { PNG } from "../../test/socket";
import type { Bot, ChatEvent, Engine } from "../connection";
import {
  invoke,
  type InvokeOptions,
  type InvokeReply,
} from "../connection/domainRpc";
import { Conversation } from "./Conversation";
import { ImageGallery } from "./ImageGallery";

vi.mock("../connection/domainRpc", () => ({ invoke: vi.fn() }));

const KEY = "ab".repeat(32);

interface Asked {
  readonly key: string;
  readonly method: RpcMethod;
  readonly options: InvokeOptions;
  readonly answer: (response: InvokeReply) => void;
}

let asked: Asked[] = [];

/** An image told apart from the others by its last byte. */
const bytes = (last: number) => Uint8Array.from([...PNG, last]);
const urlOf = (last: number) =>
  `data:image/png;base64,${btoa(String.fromCharCode(...bytes(last)))}`;

function reply(data: Uint8Array<ArrayBuffer>, status = 200): InvokeReply {
  return {
    status,
    bytes: data,
    mime: "image/png",
    raw: "",
    etag: "",
    browser: false,
  };
}

async function answer(index: number, response: InvokeReply) {
  await act(async () => {
    asked[index]?.answer(response);
    await Promise.resolve();
  });
}

const signalOf = (index: number) => asked[index]?.options.signal;

/** The pictures the tiles show, null for one without. */
const pictures = () =>
  within(screen.getByRole("group"))
    .getAllByRole("button")
    .map((tile) => tile.querySelector("img")?.getAttribute("src") ?? null);

beforeEach(() => {
  asked = [];
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(
    (key, method, options = {}) =>
      new Promise<InvokeReply>((resolve) => {
        asked.push({ key, method, options, answer: resolve });
      }),
  );
});

describe("ImageGallery", () => {
  it("loads bounded image RPC replies in order without exposing the key", async () => {
    render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={3} />);
    expect(
      asked.map(({ method, options }) => [
        method,
        options.target,
        options.index,
      ]),
    ).toEqual([
      [RpcMethod.IMAGE_DOWNLOAD, 7n, 0],
      [RpcMethod.IMAGE_DOWNLOAD, 7n, 1],
      [RpcMethod.IMAGE_DOWNLOAD, 7n, 2],
    ]);
    for (const { key, options } of asked) {
      expect(key).toBe(KEY);
      expect(options.maxBytes).toBe(4 * 1024 * 1024);
      expect(
        JSON.stringify(options, (_name, value: unknown) =>
          typeof value === "bigint" ? value.toString() : value,
        ),
      ).not.toContain(KEY);
    }
    // They arrive in another order than they show in.
    await answer(2, reply(bytes(2)));
    await answer(0, reply(bytes(0)));
    await waitFor(() => {
      expect(pictures()).toEqual([urlOf(0), null, urlOf(2)]);
    });
    expect(document.body.innerHTML).not.toContain(KEY);
  });

  it("goes through the images opened larger, and back to the one left", async () => {
    const user = userEvent.setup();
    render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={3} />);
    for (const index of [0, 1, 2]) {
      await answer(index, reply(bytes(index)));
    }
    await user.click(screen.getByRole("button", { name: "Open image 2" }));
    const shows = async (index: number) => {
      const name = `Image ${String(index + 1)} of 3`;
      const dialog = screen.getByRole("dialog", { name });
      expect(await within(dialog).findByRole("img", { name })).toHaveAttribute(
        "src",
        urlOf(index),
      );
    };
    await shows(1);
    await user.click(screen.getByRole("button", { name: "Next image" }));
    await shows(2);
    await user.keyboard("{ArrowRight}");
    await shows(0);
    await user.click(screen.getByRole("button", { name: "Previous image" }));
    await shows(2);
    await user.keyboard("{Home}");
    await shows(0);
    await user.keyboard("{End}");
    await shows(2);
    await user.keyboard("{Home}{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: "Open image 1" })).toHaveFocus();
    // Opening shows what the message already has.
    expect(asked).toHaveLength(3);
  });

  it("opens on the viewer itself, and the keys work from its close button too", async () => {
    const user = userEvent.setup();
    render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={3} />);
    for (const index of [0, 1, 2]) {
      await answer(index, reply(bytes(index)));
    }
    await user.click(screen.getByRole("button", { name: "Open image 1" }));
    const viewer = (position: number) =>
      screen.getByRole("dialog", { name: `Image ${String(position)} of 3` });
    // Not on a button, which would look chosen and act on Enter.
    expect(viewer(1)).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(viewer(2)).toBeVisible();

    // Past the buttons at the sides.
    await user.tab();
    await user.tab();
    await user.tab();
    expect(screen.getByRole("button", { name: "Close" })).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(viewer(3)).toBeVisible();
    await user.keyboard("{ArrowLeft}");
    expect(viewer(2)).toBeVisible();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: "Open image 2" })).toHaveFocus();
  });

  it("loads a failed image again while open larger, and the keys still work", async () => {
    const user = userEvent.setup();
    render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={2} />);
    await answer(0, reply(bytes(0)));
    await answer(1, reply(new Uint8Array(), 404));
    await user.click(screen.getByRole("button", { name: "Open image 1" }));
    await user.keyboard("{ArrowRight}");
    const second = screen.getByRole("dialog", { name: "Image 2 of 2" });
    await user.click(
      await within(second).findByRole("button", { name: "Retry image 2" }),
    );
    expect(asked.map(({ options }) => [options.target, options.index])).toEqual(
      [
        [7n, 0],
        [7n, 1],
        [7n, 1],
      ],
    );
    await answer(2, reply(bytes(1)));
    expect(
      await within(second).findByRole("img", { name: "Image 2 of 2" }),
    ).toHaveAttribute("src", urlOf(1));
    // The Retry button that had the focus is gone; the viewer keeps the keys.
    await user.keyboard("{ArrowLeft}");
    expect(screen.getByRole("dialog", { name: "Image 1 of 2" })).toBeVisible();
  });

  it.each([
    [
      "a tap on the image",
      (dialog: HTMLElement) => within(dialog).getByRole("img"),
    ],
    [
      "the close button",
      (dialog: HTMLElement) =>
        within(dialog).getByRole("button", { name: "Close" }),
    ],
  ])("closes on %s, back to the one left", async (_, target) => {
    const user = userEvent.setup();
    render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={2} />);
    for (const index of [0, 1]) {
      await answer(index, reply(bytes(index)));
    }
    await user.click(
      await screen.findByRole("button", { name: "Open image 1" }),
    );
    await user.click(screen.getByRole("button", { name: "Next image" }));
    const dialog = screen.getByRole("dialog", { name: "Image 2 of 2" });
    await within(dialog).findByRole("img", { name: "Image 2 of 2" });
    await user.click(target(dialog));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: "Open image 2" })).toHaveFocus();
  });

  it("offers no way to others for one image alone", async () => {
    const user = userEvent.setup();
    render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={1} />);
    await answer(0, reply(bytes(0)));
    await user.click(screen.getByRole("button", { name: "Open image 1" }));
    const dialog = screen.getByRole("dialog", { name: "Image" });
    expect(dialog).toHaveFocus();
    expect(
      within(dialog).queryByRole("button", { name: /previous|next/iu }),
    ).toBeNull();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("button", { name: "Open image 1" })).toHaveFocus();
  });

  it.each([
    ["refused", () => reply(bytes(0), 404)],
    [
      "neither PNG nor JPEG",
      () => reply(new TextEncoder().encode("<svg onload='x'/>")),
    ],
    ["too large", () => reply(new Uint8Array(4 * 1024 * 1024 + 1))],
  ])(
    "shows no image that is %s, and loads it again on request",
    async (_, bad) => {
      const user = userEvent.setup();
      render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={2} />);
      await answer(0, bad());
      await answer(1, reply(bytes(1)));
      await user.click(
        await screen.findByRole("button", { name: "Retry image 1" }),
      );
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(asked[2]?.options).toMatchObject({ target: 7n, index: 0 });
      await answer(2, reply(bytes(0)));
      await waitFor(() => {
        expect(pictures()).toEqual([urlOf(0), urlOf(1)]);
      });
    },
  );

  it("drops what is on its way once the message goes", () => {
    const { unmount } = render(
      <ImageGallery engine={{ key: KEY }} cursor={7n} count={2} />,
    );
    expect(signalOf(0)?.aborted).toBe(false);
    unmount();
    expect(signalOf(0)?.aborted).toBe(true);
    expect(signalOf(1)?.aborted).toBe(true);
  });

  it("drops an aborted retry's late bytes after the event log changes", async () => {
    const user = userEvent.setup();
    const { rerender } = render(
      <ImageGallery engine={{ key: KEY, log: 1 }} cursor={7n} count={1} />,
    );
    await answer(0, reply(new Uint8Array(), 404));
    await user.click(
      await screen.findByRole("button", { name: "Retry image 1" }),
    );
    expect(signalOf(1)?.aborted).toBe(false);
    rerender(
      <ImageGallery engine={{ key: KEY, log: 2 }} cursor={7n} count={1} />,
    );
    expect(signalOf(1)?.aborted).toBe(true);
    await answer(2, reply(bytes(2)));
    await waitFor(() => {
      expect(pictures()).toEqual([urlOf(2)]);
    });
    await answer(1, reply(bytes(1)));
    expect(pictures()).toEqual([urlOf(2)]);
  });

  it("never shows an image of another event log under the same cursor", async () => {
    const { rerender } = render(
      <ImageGallery engine={{ key: KEY, log: 1 }} cursor={7n} count={1} />,
    );
    await answer(0, reply(bytes(0)));
    await waitFor(() => {
      expect(pictures()).toEqual([urlOf(0)]);
    });
    rerender(
      <ImageGallery engine={{ key: KEY, log: 2 }} cursor={7n} count={1} />,
    );
    expect(pictures()).toEqual([null]);
    await answer(1, reply(bytes(1)));
    await waitFor(() => {
      expect(pictures()).toEqual([urlOf(1)]);
    });
  });

  it("holds images only while near the view", async () => {
    let see: (isIntersecting: boolean) => void = () => undefined;
    const disconnect = vi.fn();
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        readonly disconnect = disconnect;
        constructor(
          report: (entries: { readonly isIntersecting: boolean }[]) => void,
        ) {
          see = (isIntersecting) => {
            act(() => {
              report([{ isIntersecting }]);
            });
          };
        }
        observe() {
          // Reports only when the test says so.
        }
      },
    );
    const { unmount } = render(
      <ImageGallery engine={{ key: KEY }} cursor={7n} count={1} />,
    );
    expect(asked).toHaveLength(0);
    see(true);
    await answer(0, reply(bytes(0)));
    await waitFor(() => {
      expect(pictures()).toEqual([urlOf(0)]);
    });
    see(false);
    expect(pictures()).toEqual([null]);
    see(true);
    expect(asked).toHaveLength(2);
    see(false);
    expect(signalOf(1)?.aborted).toBe(true);
    unmount();
    expect(disconnect).toHaveBeenCalled();
  });
});

describe("the small copy a tile shows", () => {
  const SMALL = "data:image/png;base64,c21hbGw=";
  /** What the worker was asked for, and how to answer it. */
  let jobs: {
    readonly id: number;
    readonly answer: (small: Blob | null) => Promise<void>;
  }[] = [];

  beforeEach(() => {
    jobs = [];
    vi.stubGlobal("OffscreenCanvas", vi.fn());
    vi.stubGlobal(
      "Worker",
      class {
        onmessage: ((event: { readonly data: unknown }) => void) | null = null;
        readonly terminate = vi.fn();
        postMessage({ id }: { readonly id: number }) {
          jobs.push({
            id,
            answer: async (small) => {
              await act(async () => {
                this.onmessage?.({ data: { id, small } });
                await Promise.resolve();
              });
            },
          });
        }
      },
    );
  });

  const tile = () => screen.getByRole("button", { name: "Open image 1" });
  const painted = () =>
    Array.from(tile().querySelectorAll("img"))
      .filter((image) => !image.classList.contains("opacity-0"))
      .map(({ src }) => src);
  /** What its menu and dragging it out take. */
  const original = () =>
    tile().querySelector<HTMLImageElement>("img[data-picture]")?.src;
  const small = () => new Blob(["small"], { type: "image/png" });

  it("is painted instead of the picture, which its menu and the viewer keep", async () => {
    const user = userEvent.setup();
    render(
      <ImageGallery engine={{ key: KEY, log: 41 }} cursor={7n} count={1} />,
    );
    await answer(0, reply(bytes(0)));
    await waitFor(() => {
      expect(jobs).toHaveLength(1);
    });
    expect(painted()).toEqual([]);
    await jobs[0]?.answer(small());
    // The copy is read for as long as that takes.
    await waitFor(() => {
      expect(painted()).toEqual([SMALL]);
    });
    expect(original()).toBe(urlOf(0));
    await user.click(tile());
    expect(within(screen.getByRole("dialog")).getByRole("img")).toHaveAttribute(
      "src",
      urlOf(0),
    );
  });

  it("leaves the picture itself where none can be made", async () => {
    render(
      <ImageGallery engine={{ key: KEY, log: 42 }} cursor={7n} count={1} />,
    );
    await answer(0, reply(bytes(0)));
    await waitFor(() => {
      expect(jobs).toHaveLength(1);
    });
    await jobs[0]?.answer(null);
    await waitFor(() => {
      expect(painted()).toEqual([urlOf(0)]);
    });
    expect(original()).toBe(urlOf(0));
  });

  it("is made once for a picture that is loaded again", async () => {
    const gallery = (
      <ImageGallery engine={{ key: KEY, log: 43 }} cursor={7n} count={1} />
    );
    const { unmount } = render(gallery);
    await answer(0, reply(bytes(0)));
    await waitFor(() => {
      expect(jobs).toHaveLength(1);
    });
    await jobs[0]?.answer(small());
    await waitFor(() => {
      expect(painted()).toEqual([SMALL]);
    });
    unmount();
    render(gallery);
    await answer(1, reply(bytes(0)));
    await waitFor(() => {
      expect(painted()).toEqual([SMALL]);
    });
    expect(jobs).toHaveLength(1);
  });
});

describe("an image opened larger", () => {
  const control = (name: string) => screen.getByRole("button", { name });
  const picture = () =>
    within(screen.getByRole("dialog")).getByRole<HTMLImageElement>("img");

  /** Whether the picture is as large as it opened: there is no way out. */
  const isFitted = () =>
    control("Zoom out").getAttribute("aria-disabled") === "true";

  /** Opens the first of `count` images. */
  async function open(count = 1) {
    const user = userEvent.setup();
    render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={count} />);
    for (let index = 0; index < count; index += 1) {
      await answer(index, reply(bytes(index)));
    }
    await user.click(control("Open image 1"));
    expect(isFitted()).toBe(true);
    return user;
  }

  /** A finger on the picture, by its number. */
  const finger = (pointerId: number, clientX: number, clientY = 100) => ({
    pointerId,
    pointerType: "touch",
    isPrimary: pointerId === 11,
    button: 0,
    buttons: 1,
    clientX,
    clientY,
  });

  beforeEach(() => {
    // jsdom knows no pointer but the mouse, and throws for any other.
    vi.spyOn(Element.prototype, "setPointerCapture").mockImplementation(
      () => undefined,
    );
    vi.spyOn(Element.prototype, "releasePointerCapture").mockImplementation(
      () => undefined,
    );
  });

  it.each([
    ["mouse", "MouseLeft", false],
    ["finger", "TouchA", false],
    ["mouse, zoomed in", "MouseLeft", true],
    ["finger, zoomed in", "TouchA", true],
  ])(
    "stays open after a drag of the %s, and closes on the next tap",
    async (_, key, zoomed) => {
      const user = await open();
      if (zoomed) {
        await user.click(control("Zoom in"));
      }
      const target = picture();
      await user.pointer([
        { keys: `[${key}>]`, target, coords: { x: 100, y: 100 } },
        {
          pointerName: key === "TouchA" ? key : "mouse",
          target,
          coords: { x: 180, y: 140 },
        },
        { keys: `[/${key}]`, target, coords: { x: 180, y: 140 } },
      ]);
      expect(picture()).toBeVisible();
      expect(isFitted()).toBe(!zoomed);
      await user.pointer({
        keys: `[${key}]`,
        target,
        coords: { x: 180, y: 140 },
      });
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(control("Open image 1")).toHaveFocus();
    },
  );

  it.each([
    ["on the picture", picture],
    ["beside the picture", () => picture().parentElement ?? document.body],
  ])("closes on a tap %s that is not quite still", async (_, where) => {
    const user = await open();
    const target = where();
    await user.pointer([
      { keys: "[TouchA>]", target, coords: { x: 100, y: 100 } },
      { pointerName: "TouchA", target, coords: { x: 101, y: 101 } },
      { keys: "[/TouchA]", target, coords: { x: 101, y: 101 } },
    ]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it.each([
    ["spread", 300, false],
    ["held still", 200, true],
  ])(
    "stays open after two fingers %s, and closes on the next tap",
    async (_, to, fitted) => {
      const user = await open();
      const target = picture();
      fireEvent.pointerDown(target, finger(11, 100));
      fireEvent.pointerDown(target, finger(12, 200));
      if (to !== 200) {
        fireEvent.pointerMove(target, finger(12, to));
      }
      fireEvent.pointerUp(target, { ...finger(12, to), buttons: 0 });
      fireEvent.pointerUp(target, { ...finger(11, 100), buttons: 0 });
      // Some browsers send a click for the last finger.
      fireEvent.click(target, { detail: 1, clientX: 100, clientY: 100 });
      expect(picture()).toBeVisible();
      expect(isFitted()).toBe(fitted);
      await user.pointer({ keys: "[TouchA]", target });
      expect(screen.queryByRole("dialog")).toBeNull();
    },
  );

  it("forgets a finger the system took away", async () => {
    const user = await open();
    const target = picture();
    fireEvent.pointerDown(target, finger(11, 100));
    fireEvent.pointerCancel(target, { ...finger(11, 100), buttons: 0 });
    expect(picture()).toBeVisible();
    // Another finger alone does not pinch with it, and the next tap closes.
    fireEvent.pointerDown(target, finger(12, 300));
    fireEvent.pointerMove(target, finger(12, 400));
    expect(isFitted()).toBe(true);
    fireEvent.pointerUp(target, { ...finger(12, 400), buttons: 0 });
    await user.pointer({ keys: "[TouchA]", target });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("zooms with the wheel, without scrolling what is behind", async () => {
    await open();
    expect(fireEvent.wheel(picture(), { deltaY: -200 })).toBe(false);
    await waitFor(() => {
      expect(isFitted()).toBe(false);
    });
    fireEvent.wheel(picture(), { deltaY: 10_000 });
    await waitFor(() => {
      expect(isFitted()).toBe(true);
    });
    expect(picture()).toBeVisible();
  });

  it("stops at the largest and the fitted size, by button and by key", async () => {
    const user = await open();
    const zoomIn = control("Zoom in");
    const isLargest = () => zoomIn.getAttribute("aria-disabled") === "true";
    for (let press = 0; press < 40 && !isLargest(); press += 1) {
      await user.click(zoomIn);
    }
    expect(isLargest()).toBe(true);
    // One press too many neither closes the picture nor loses the focus.
    await user.click(zoomIn);
    expect(zoomIn).toHaveFocus();
    await user.keyboard("-");
    expect(isLargest()).toBe(false);
    expect(isFitted()).toBe(false);
    await user.keyboard("0");
    expect(isFitted()).toBe(true);
    await user.click(control("Zoom out"));
    expect(picture()).toBeVisible();
    expect(isFitted()).toBe(true);
    await user.keyboard("+");
    expect(isFitted()).toBe(false);
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("starts each image fitted, also one it comes back to or opens again", async () => {
    const user = await open(2);
    await user.click(control("Zoom in"));
    expect(isFitted()).toBe(false);
    // The arrow keys still change the image while it is zoomed in.
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("dialog", { name: "Image 2 of 2" })).toBeVisible();
    expect(isFitted()).toBe(true);
    await user.click(control("Zoom in"));
    await user.click(control("Previous image"));
    expect(screen.getByRole("dialog", { name: "Image 1 of 2" })).toBeVisible();
    expect(isFitted()).toBe(true);
    await user.click(control("Zoom in"));
    await user.click(control("Close"));
    await user.click(control("Open image 1"));
    expect(isFitted()).toBe(true);
  });

  it("offers no zoom for an image that did not load", async () => {
    const user = userEvent.setup();
    render(<ImageGallery engine={{ key: KEY }} cursor={7n} count={2} />);
    await answer(0, reply(bytes(0)));
    await answer(1, reply(new Uint8Array(), 404));
    await user.click(control("Open image 1"));
    await user.keyboard("{ArrowRight}");
    expect(control("Retry image 2")).toBeVisible();
    expect(screen.queryByRole("button", { name: /^Zoom/u })).toBeNull();
    await user.click(control("Retry image 2"));
    await answer(2, reply(bytes(1)));
    await waitFor(() => {
      expect(control("Zoom in")).toBeVisible();
    });
  });
});

describe("images in a conversation", () => {
  const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };
  const event = (
    cursor: number,
    kind: string,
    text = "",
    imageCount = 0,
  ): ChatEvent =>
    create(EventSchema, {
      cursor: BigInt(cursor),
      kind,
      text,
      botId: 1n,
      sessionId: bot.sessionId,
      actorId: 3n,
      imageCount,
    });
  const show = (events: ChatEvent[]) => {
    const engine: Engine = {
      status: "online",
      error: null,
      deviceId: 3n,
      key: "",
      bots: [bot],
      nodes: [],
      defaultBrowser: false,
      devices: [],
      events,
      pair: vi.fn(),
      disconnect: vi.fn(),
      send: vi.fn(() => true),
      decide: vi.fn(),
      cancel: vi.fn(() => Promise.resolve(true)),
      grant: vi.fn(),
      revoke: vi.fn(),
      createBot: vi.fn(),
      refresh: vi.fn(),
    };
    render(<Conversation engine={engine} bot={bot} />);
    return within(screen.getByRole("log")).getAllByRole("listitem");
  };
  /** The text bubbles of an entry. */
  const bubbles = (entry: HTMLElement | undefined) =>
    Array.from(
      entry?.querySelectorAll('[data-slot="bubble"]') ?? [],
      (bubble) => bubble.textContent,
    );

  it("shows them with their caption, and no empty bubble without one", () => {
    const entries = show([
      event(1, "user", "", 2),
      event(2, "ai_started"),
      event(3, "assistant_images", "", 1),
      event(4, "assistant_images", "Two **maps**", 2),
      event(5, "assistant"),
      event(6, "user", "Thanks", 1),
    ]);
    expect(
      entries.map((entry) => [
        within(entry).getByRole("group").getAttribute("aria-label"),
        bubbles(entry),
      ]),
    ).toEqual([
      ["2 images", []],
      ["1 image", []],
      ["2 images", ["Two maps"]],
      ["1 image", ["Thanks"]],
    ]);
  });
});
