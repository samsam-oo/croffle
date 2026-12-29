import { create } from "@bufbuild/protobuf";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { Button } from "../../ui";
import type { Engine } from "../connection/types";
import * as api from "../profile/api";
import { BotAvatar } from "./BotAvatar";
import { BotPhotos, useBotPhotoSaved } from "./BotPhotos";

const engine: Pick<Engine, "key" | "bots" | "events" | "status"> = {
  key: "ab".repeat(32),
  bots: [1, 2, 3].map((id) => ({ id, name: "Scout", sessionId: BigInt(id) })),
  status: "online",
  events: [],
};
const changed = create(EventSchema, {
  kind: "bot_profile_changed",
  botId: 1n,
  cursor: 1n,
});
const first = "/9j/AAAA";
const second = "/9j/BBBB";

const DRAWN = "data:image/svg+xml,";

/** The photos shown, without the pictures drawn for a name. */
function pictures(container: HTMLElement) {
  return Array.from(container.querySelectorAll("img"), (img) => img.src).filter(
    (src) => !src.startsWith(DRAWN),
  );
}

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it("shares reads by owned ID, not name, and refreshes only the changed picture", async () => {
  const load = vi
    .spyOn(api, "loadPhoto")
    .mockImplementation((_key, id) =>
      Promise.resolve(id === 1 ? first : second),
    );
  function avatars(current: typeof engine) {
    return (
      <BotPhotos engine={current}>
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={2} />
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={1} photo="" />
        <BotAvatar name="Scout" botId={3} photo={first} />
        <BotAvatar name="Scout" botId={99} />
        <BotAvatar name="Scout" botId={-1} />
        <BotAvatar name="Scout" />
      </BotPhotos>
    );
  }
  const { container, rerender } = render(avatars(engine));
  const a = `data:image/jpeg;base64,${first}`;
  const b = `data:image/jpeg;base64,${second}`;
  await waitFor(() => {
    expect(pictures(container)).toEqual([a, b, a, a]);
  });
  expect(load).toHaveBeenCalledTimes(2);
  load.mockResolvedValue("");
  rerender(avatars({ ...engine, events: [changed] }));
  await waitFor(() => {
    expect(pictures(container)).toEqual([b, a]);
  });
  rerender(avatars({ ...engine, bots: [...engine.bots], events: [changed] }));
  expect(load).toHaveBeenCalledTimes(3);
  expect(load).toHaveBeenLastCalledWith(engine.key, 1);
  rerender(avatars({ ...engine, bots: [], events: [changed] }));
  expect(pictures(container)).toEqual([a]);
});

it("only reads in-view avatars and keeps a cached picture when scrolling away and back", async () => {
  const load = vi
    .spyOn(api, "loadPhoto")
    .mockResolvedValueOnce(first)
    .mockResolvedValue("");
  const targets = new Set<Element>();
  const disconnect = vi.fn();
  interface Change {
    target: Element;
    isIntersecting: boolean;
  }
  let report: (changes: Change[]) => void;
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      readonly disconnect = disconnect;
      constructor(callback: (changes: Change[]) => void) {
        report = callback;
      }
      observe(target: Element) {
        targets.add(target);
      }
      unobserve(target: Element) {
        targets.delete(target);
      }
    },
  );
  function view(current: typeof engine) {
    return (
      <BotPhotos engine={current}>
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={2} />
        <BotAvatar name="Scout" botId={3} photo="" />
      </BotPhotos>
    );
  }
  const { container, rerender, unmount } = render(view(engine));
  const copies = Array.from(container.children).slice(0, 2);
  function show(isIntersecting: boolean) {
    act(() => {
      report(copies.map((target) => ({ target, isIntersecting })));
    });
  }
  expect(targets.size).toBe(3);
  show(false);
  expect(load).not.toHaveBeenCalled();
  show(true);
  await waitFor(() => {
    expect(pictures(container)).toHaveLength(2);
  });
  show(false);
  show(true);
  expect(pictures(container)).toHaveLength(2);
  expect(load).toHaveBeenCalledTimes(1);
  show(false);
  rerender(view({ ...engine, events: [changed] }));
  expect(load).toHaveBeenCalledTimes(1);
  show(true);
  await waitFor(() => {
    expect(pictures(container)).toEqual([]);
  });
  expect(load).toHaveBeenCalledTimes(2);
  unmount();
  expect(targets.size).toBe(0);
  expect(disconnect).toHaveBeenCalled();
});

function SavePhoto() {
  const saved = useBotPhotoSaved();
  return (
    <>
      <Button onClick={() => saved?.(1, second)}>Change</Button>
      <Button onClick={() => saved?.(1, "")}>Reset</Button>
    </>
  );
}

it("shows a saved replacement and reset immediately despite an older photo read", async () => {
  let finish: (photo: string) => void;
  const pending = new Promise<string>((resolve) => {
    finish = resolve;
  });
  const load = vi
    .spyOn(api, "loadPhoto")
    .mockResolvedValueOnce(first)
    .mockReturnValue(pending);
  function view(current: typeof engine) {
    return (
      <BotPhotos engine={current}>
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={1} />
        <SavePhoto />
      </BotPhotos>
    );
  }
  const { container, rerender } = render(view(engine));
  await waitFor(() => {
    expect(pictures(container)).toHaveLength(2);
  });
  fireEvent.click(screen.getByRole("button", { name: "Change" }));
  const replacement = `data:image/jpeg;base64,${second}`;
  expect(pictures(container)).toEqual([replacement, replacement]);
  rerender(
    view({
      ...engine,
      events: [
        changed,
        create(EventSchema, {
          kind: "bot_profile_changed",
          botId: 1n,
          cursor: 2n,
        }),
      ],
    }),
  );
  expect(load).toHaveBeenCalledTimes(2);
  fireEvent.click(screen.getByRole("button", { name: "Reset" }));
  expect(container.querySelectorAll(`img[src^="${DRAWN}"]`)).toHaveLength(2);
  await act(async () => {
    finish(first);
    await pending;
  });
  expect(pictures(container)).toEqual([]);
});

it("waits for a connection, revalidates on reconnect and isolates the next pairing", async () => {
  const load = vi
    .spyOn(api, "loadPhoto")
    .mockResolvedValueOnce(first)
    .mockResolvedValueOnce(second)
    .mockResolvedValue("");
  function view(current: typeof engine) {
    return (
      <BotPhotos engine={current}>
        <BotAvatar name="Scout" botId={1} />
      </BotPhotos>
    );
  }
  const offline = view({ ...engine, status: "offline" });
  const { container, rerender } = render(offline);
  expect(load).not.toHaveBeenCalled();
  rerender(view(engine));
  await waitFor(() => {
    expect(pictures(container)).toEqual([`data:image/jpeg;base64,${first}`]);
  });
  rerender(offline);
  rerender(view(engine));
  await waitFor(() => {
    expect(pictures(container)).toEqual([`data:image/jpeg;base64,${second}`]);
  });
  const key = "cd".repeat(32);
  rerender(view({ ...engine, key }));
  expect(pictures(container)).toEqual([]);
  expect(load).toHaveBeenLastCalledWith(key, 1);
});
