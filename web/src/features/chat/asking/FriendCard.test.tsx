import { create } from "@bufbuild/protobuf";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../../generated/croffle/v1/envelope_pb";
import { setLocale } from "../../../i18n";
import type { ChatEvent, Engine } from "../../connection";
import { Conversation } from "../Conversation";
import { AskingContext } from "./cards";
import { FriendCard } from "./FriendCard";
import type { FriendAsk } from "./types";
import { useAsking, type AskingView } from "./useAsking";

const CARD: FriendAsk = {
  request_id: "a".repeat(32),
  session_id: "10",
  room: "b".repeat(32),
  offer: "c".repeat(32),
  name: "Bob",
  bot: "Guide",
  shared: false,
  question: "Is Bob home?",
  state: "open",
};

function view(submit: AskingView["submit"] = () => Promise.resolve()) {
  return {
    requests: [],
    cards: [CARD],
    settled: true,
    missed: new Set<bigint>(),
    reload: () => Promise.resolve(),
    submit,
  };
}

afterEach(async () => {
  vi.unstubAllGlobals();
  await setLocale("en");
});

describe("FriendCard", () => {
  it("takes only a yes or a no, and says what is shared", async () => {
    const submit = vi.fn(() => Promise.resolve());
    render(
      <AskingContext value={view(submit)}>
        <FriendCard ask={CARD} />
      </AskingContext>,
    );
    const card = screen.getByRole("article", { name: "Ask Bob?" });
    expect(card).toHaveTextContent("This shares your name and this question.");
    expect(card).not.toHaveTextContent("Everyone");
    expect(card).toHaveTextContent("Is Bob home?");
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(
      within(card)
        .getAllByRole("button")
        .map(({ textContent }) => textContent.trim()),
    ).toEqual(["Yes", "No"]);
    await userEvent.click(screen.getByRole("button", { name: "Yes" }));
    expect(submit).toHaveBeenCalledExactlyOnceWith({
      request_id: CARD.request_id,
      status: "answered",
      answers: { yes: { state: "answered", value: true } },
    });
    expect(card).toHaveTextContent("Waiting for Bob");
    expect(within(card).queryByRole("button")).toBeNull();
  });

  it("says that a no asked nobody, and can be tried again after a failure", async () => {
    const submit = vi
      .fn<AskingView["submit"]>()
      .mockRejectedValueOnce(new Error("Could not send it."))
      .mockResolvedValueOnce();
    render(
      <AskingContext value={view(submit)}>
        <FriendCard ask={{ ...CARD, shared: true }} />
      </AskingContext>,
    );
    expect(screen.getByRole("article")).toHaveTextContent(
      "Everyone in that chat will see the answer.",
    );
    await userEvent.click(screen.getByRole("button", { name: "No" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Could not send it.");
    await userEvent.click(screen.getByRole("button", { name: "No" }));
    expect(screen.getByRole("status")).toHaveTextContent("Not asked");
  });

  it.each([
    ["waiting", "Waiting for Bob"],
    ["answered", "Bob answered"],
    ["not_asked", "Not asked"],
    ["closed", "That chat was closed"],
  ] as const)("keeps a record of one that is %s", (state, words) => {
    render(<FriendCard ask={{ ...CARD, state }} />);
    expect(screen.getByRole("status")).toHaveTextContent(words);
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("speaks Korean", async () => {
    await act(() => setLocale("ko"));
    render(<FriendCard ask={CARD} />);
    const card = screen.getByRole("article", {
      name: "Bob 님에게 물어볼까요?",
    });
    expect(card).toHaveTextContent("내 이름과 이 질문이 공유돼요.");
  });
});

describe("a chat that asked a friend's bot", () => {
  const event = (
    cursor: bigint,
    kind: string,
    text: string,
    botId = 0n,
  ): ChatEvent =>
    create(EventSchema, { cursor, sessionId: 10n, kind, text, botId });

  function Chat({ events }: { readonly events: readonly ChatEvent[] }) {
    const engine = {
      key: "device-key",
      deviceId: 1n,
      epoch: 1n,
      status: "online",
      events,
      loaded: true,
      bots: [{ id: 1, name: "Scout", sessionId: 10n }],
      devices: [],
      nodes: [],
      pending: [],
      send: vi.fn(),
    } as unknown as Engine;
    const asking = useAsking(engine);
    return (
      <AskingContext value={asking}>
        <Conversation
          engine={engine}
          bot={{ id: 1, name: "Scout", sessionId: 10n }}
          asking={asking}
          drafts={new Map()}
        />
      </AskingContext>
    );
  }

  it("links to the question, asks once, and takes the answer of another page", async () => {
    const cards = [CARD];
    const fetched = vi.fn((path: string) =>
      Promise.resolve(
        Response.json(path === "/api/asking" ? { requests: [], cards } : {}),
      ),
    );
    vi.stubGlobal("fetch", fetched);
    const asked = JSON.stringify({
      room: CARD.room,
      name: "Bob",
      bot: "Guide",
      shared: false,
    });
    const events = [
      event(1n, "user", "Ask Bob's bot.", 1n),
      event(2n, "ai_started", "", 1n),
      event(3n, "friend_question", asked, 1n),
      event(4n, "assistant", "I asked it.", 1n),
      event(5n, "ask_requested", CARD.request_id),
      // It was in another chat for a while.
      event(6n, "ask_requested", CARD.request_id),
    ];
    const { rerender } = render(<Chat events={events} />);
    expect(screen.getByText("Asked Guide, Bob’s bot")).toBeInTheDocument();
    await screen.findByRole("article", { name: "Ask Bob?" });
    expect(screen.getAllByText("Is Bob home?")).toHaveLength(1);
    cards[0] = { ...CARD, state: "waiting" };
    rerender(
      <Chat
        events={[
          ...events,
          event(
            7n,
            "ask_resolved",
            JSON.stringify({
              request_id: CARD.request_id,
              status: "answered",
              title: "",
              summary: "",
            }),
          ),
        ]}
      />,
    );
    await waitFor(() => {
      expect(
        screen.getByRole("article", { name: "Ask Bob?" }),
      ).toHaveTextContent("Waiting for Bob");
    });
    expect(screen.queryByRole("button", { name: "Yes" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Open chat" }));
    expect(window.location.href).toContain(`shared/${CARD.room}`);
  });
});
