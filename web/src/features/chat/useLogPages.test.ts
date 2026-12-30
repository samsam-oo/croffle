import { create } from "@bufbuild/protobuf";
import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatHistoryWindow } from "./useChatHistory";
import { useLogPages } from "./useLogPages";

describe("older-page continuation", () => {
  it("can continue past hidden events without visible row changes, but not repeat a cursor after live appends", () => {
    const visible = create(EventSchema, {
      cursor: 200n,
      sessionId: 10n,
      kind: "user",
      text: "The message being read",
    });
    const loadOlder = vi.fn();
    const history: ChatHistoryWindow = {
      events: [visible],
      older: true,
      olderCursor: 101n,
      newer: true,
      full: true,
      loading: null,
      failed: null,
      revision: 0n,
      loadOlder,
      loadNewer: vi.fn(),
      jumpToLatest: vi.fn(),
    };
    const scroller = document.createElement("div");
    const runway = document.createElement("div");
    Object.defineProperties(scroller, {
      clientHeight: { value: 300 },
      scrollHeight: { value: 3000 },
    });
    vi.spyOn(runway, "getBoundingClientRect").mockReturnValue(
      new DOMRect(0, 0, 300, 225),
    );
    scroller.scrollTop = 325;
    const { result, rerender } = renderHook(
      ({ history }: { readonly history: ChatHistoryWindow }) =>
        useLogPages({ history, joining: false, waiting: false }),
      { initialProps: { history } },
    );
    const scroll = () => {
      act(() => {
        result.current.pages.scrolled(scroller, runway, {
          moved: -10,
          short: false,
          following: false,
        });
      });
    };
    scroll();
    expect(loadOlder).toHaveBeenCalledTimes(1);

    // A page of hidden/compacted events advances the actual request cursor,
    // even when the exact same visible events array can still be reused.
    const advanced = { ...history, olderCursor: 61n };
    rerender({ history: advanced });
    act(() => {
      result.current.pages.settled(scroller, runway);
    });
    expect(loadOlder).toHaveBeenCalledTimes(1);
    scroll();
    expect(loadOlder).toHaveBeenCalledTimes(2);

    // Merely replacing that array with a live append does not advance it.
    rerender({
      history: {
        ...advanced,
        events: [
          visible,
          create(EventSchema, {
            cursor: 201n,
            sessionId: 10n,
            kind: "user",
            text: "A live message",
          }),
        ],
      },
    });
    scroll();
    expect(loadOlder).toHaveBeenCalledTimes(2);
  });
});
