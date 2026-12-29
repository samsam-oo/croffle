import { create } from "@bufbuild/protobuf";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { Profiler } from "react";
import { afterEach, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import { Button } from "../../ui";
import type { Engine } from "../connection/types";
import * as api from "../profile/api";
import { BotAvatar } from "./BotAvatar";
import { botFigure } from "./botFigure";
import { BotPictures, useBotPictureSaved } from "./BotPictures";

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
const plain = { photo: "", look: "" };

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
    .spyOn(api, "loadPicture")
    .mockImplementation((_key, id) =>
      Promise.resolve({ photo: id === 1 ? first : second, look: "" }),
    );
  function avatars(current: typeof engine) {
    return (
      <BotPictures engine={current}>
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={2} />
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={1} photo="" />
        <BotAvatar name="Scout" botId={3} photo={first} />
        <BotAvatar name="Scout" botId={99} />
        <BotAvatar name="Scout" botId={-1} />
        <BotAvatar name="Scout" />
      </BotPictures>
    );
  }
  const { container, rerender } = render(avatars(engine));
  const a = `data:image/jpeg;base64,${first}`;
  const b = `data:image/jpeg;base64,${second}`;
  await waitFor(() => {
    expect(pictures(container)).toEqual([a, b, a, a]);
  });
  expect(load).toHaveBeenCalledTimes(2);
  load.mockResolvedValue(plain);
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
    .spyOn(api, "loadPicture")
    .mockResolvedValueOnce({ photo: first, look: "" })
    .mockResolvedValue(plain);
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
      <BotPictures engine={current}>
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={2} />
        <BotAvatar name="Scout" botId={3} photo="" />
      </BotPictures>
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

function Save({ picture }: { readonly picture: api.Picture }) {
  const saved = useBotPictureSaved();
  return <Button onClick={() => saved?.(1, picture)}>Save</Button>;
}

it("shows a saved picture on every avatar at once despite an older read", async () => {
  let finish: (picture: api.Picture) => void;
  const pending = new Promise<api.Picture>((resolve) => {
    finish = resolve;
  });
  const load = vi
    .spyOn(api, "loadPicture")
    .mockResolvedValueOnce({ photo: first, look: "" })
    .mockReturnValue(pending);
  function view(current: typeof engine, picture: api.Picture) {
    return (
      <BotPictures engine={current}>
        <BotAvatar name="Scout" botId={1} />
        <BotAvatar name="Scout" botId={1} />
        <Save picture={picture} />
      </BotPictures>
    );
  }
  const save = () => {
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
  };
  const { container, rerender } = render(
    view(engine, { photo: second, look: "" }),
  );
  await waitFor(() => {
    expect(pictures(container)).toHaveLength(2);
  });
  save();
  const replacement = `data:image/jpeg;base64,${second}`;
  expect(pictures(container)).toEqual([replacement, replacement]);
  const later = {
    ...engine,
    events: [
      changed,
      create(EventSchema, {
        kind: "bot_profile_changed",
        botId: 1n,
        cursor: 2n,
      }),
    ],
  };
  rerender(view(later, plain));
  expect(load).toHaveBeenCalledTimes(2);
  save();
  const drawn = () =>
    Array.from(container.querySelectorAll("img"), (img) =>
      img.getAttribute("src"),
    );
  const bare = botFigure("Scout", "medium");
  expect(drawn()).toEqual([bare, bare]);
  rerender(view(later, { photo: "", look: "heart beret" }));
  save();
  const dressed = botFigure("Scout", "medium", "heart beret");
  expect(dressed).not.toBe(bare);
  expect(drawn()).toEqual([dressed, dressed]);
  await act(async () => {
    finish({ photo: first, look: "heart crown" });
    await pending;
  });
  expect(drawn()).toEqual([dressed, dressed]);
});

it("redraws for a changed look alone and rests when a read finds none", async () => {
  const load = vi
    .spyOn(api, "loadPicture")
    .mockImplementation(() =>
      Promise.resolve({ photo: "", look: "heart beret" }),
    );
  const commits = vi.fn();
  function view(events: typeof engine.events) {
    return (
      <BotPictures engine={{ ...engine, events }}>
        {avatar}
        <BotAvatar name="Scout" botId={1} photo="" />
      </BotPictures>
    );
  }
  // The same element, so only the store can render it again.
  const avatar = (
    <Profiler id="avatar" onRender={commits}>
      <BotAvatar name="Scout" botId={1} />
    </Profiler>
  );
  const { container, rerender } = render(view([]));
  const shown = () => container.querySelector("img")?.getAttribute("src");
  const dressed = botFigure("Scout", "medium", "heart beret");
  await waitFor(() => {
    expect(shown()).toBe(dressed);
  });
  // The look of the bot itself never mixes with a photo given.
  expect(container.querySelectorAll("img")[1]).toHaveAttribute(
    "src",
    botFigure("Scout", "medium"),
  );
  commits.mockClear();
  await act(async () => {
    rerender(view([changed]));
    await Promise.resolve();
  });
  expect(load).toHaveBeenCalledTimes(2);
  expect(commits).not.toHaveBeenCalled();
  load.mockResolvedValue({ photo: "", look: "heart crown" });
  rerender(
    view([
      changed,
      create(EventSchema, {
        kind: "bot_profile_changed",
        botId: 1n,
        cursor: 2n,
      }),
    ]),
  );
  await waitFor(() => {
    expect(shown()).toBe(botFigure("Scout", "medium", "heart crown"));
  });
});

it("waits for a connection, revalidates on reconnect and isolates the next pairing", async () => {
  const load = vi
    .spyOn(api, "loadPicture")
    .mockResolvedValueOnce({ photo: first, look: "" })
    .mockResolvedValueOnce({ photo: second, look: "" })
    .mockResolvedValue(plain);
  function view(current: typeof engine) {
    return (
      <BotPictures engine={current}>
        <BotAvatar name="Scout" botId={1} />
      </BotPictures>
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
