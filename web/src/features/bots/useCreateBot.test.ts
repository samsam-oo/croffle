import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { Bot, Engine } from "../connection";
import { useCreateBot } from "./useCreateBot";

type OnCreated = Parameters<Engine["createBot"]>[1];

const scout: Bot = { id: 1, name: "Scout", sessionId: 11n };
/** Added on another device, under the name the new bot has too. */
const other: Bot = { id: 2, name: "Ada", sessionId: 12n };
const ada: Bot = { id: 3, name: "Ada", sessionId: 13n };

function setup() {
  const acks: OnCreated[] = [];
  const onListed = vi.fn<(botId: number) => void>();
  const createBot: Engine["createBot"] = (_name, onCreated) => {
    acks.push(onCreated);
    return undefined;
  };
  const initialProps = {
    key: "a",
    bots: [scout] as readonly Bot[],
    ready: true,
  };
  let props = initialProps;
  const { result, rerender } = renderHook(
    ({ key, bots, ready }: typeof initialProps) =>
      useCreateBot({ key, bots, createBot }, ready, onListed),
    { initialProps },
  );
  return {
    onListed,
    create: () => {
      act(() => {
        void result.current.create("Ada");
      });
    },
    forget: () => {
      act(() => {
        result.current.forget();
      });
    },
    /** The engine answers the request numbered `index`. */
    ack: (index: number, sessionId: bigint) => {
      act(() => {
        acks[index]?.(sessionId);
      });
    },
    update: (patch: Partial<typeof initialProps>) => {
      props = { ...props, ...patch };
      rerender(props);
    },
  };
}

describe("useCreateBot", () => {
  it("waits for the list to hold the created bot, not one of the same name", () => {
    const { onListed, create, ack, update } = setup();

    create();
    update({ bots: [scout, other] });
    ack(0, ada.sessionId);
    expect(onListed).not.toHaveBeenCalled();

    update({ bots: [scout, other, ada] });
    expect(onListed).toHaveBeenCalledExactlyOnceWith(ada.id);
  });

  it("takes a bot listed before the answer, once and only when ready", () => {
    const { onListed, create, ack, update } = setup();

    create();
    update({ bots: [scout, ada], ready: false });
    ack(0, ada.sessionId);
    expect(onListed).not.toHaveBeenCalled();

    update({ ready: true });
    expect(onListed).toHaveBeenCalledExactlyOnceWith(ada.id);
    update({ ready: false });
    update({ ready: true });
    expect(onListed).toHaveBeenCalledOnce();
  });

  it("keeps the latest bot when an earlier answer arrives before the list", () => {
    const { onListed, create, ack, update } = setup();
    create();
    create();
    ack(1, ada.sessionId);
    ack(0, other.sessionId);
    update({ bots: [scout, other, ada] });
    expect(onListed).toHaveBeenCalledExactlyOnceWith(ada.id);
  });

  it("drops a bot of the engine paired before or one the user left", () => {
    const { onListed, create, forget, ack, update } = setup();

    create();
    forget();
    ack(0, ada.sessionId);
    update({ bots: [scout, ada] });
    create();
    update({ key: "b" });
    ack(1, ada.sessionId);

    expect(onListed).not.toHaveBeenCalled();
  });
});
