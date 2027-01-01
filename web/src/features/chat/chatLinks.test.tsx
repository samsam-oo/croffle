import {
  act,
  createEvent,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { openChat, TREE, WithChatLinks } from "../../test/chatLinks";
import { engineWith } from "../../test/engine";
import { AnswerMentionsContext } from "./asking/AnswerText";
import { AskCard } from "./asking/AskCard";
import type { Question, Submission } from "./asking/types";
import { chosenChats } from "./chatReferences";
import { Composer } from "./Composer";
import { participantsOf } from "./mention";
import { MessageText } from "./MessageText";

const BOTS = [
  { id: 1, name: "Scout", sessionId: 10n },
  { id: 2, name: "Ada", sessionId: 20n },
];
const PARTICIPANTS = participantsOf(1, [], BOTS);

beforeEach(() => {
  chosenChats.use("before");
  openChat.mockReset();
});

const titles = () =>
  screen.queryAllByRole("option").map((option) => option.textContent);

describe("naming a chat in a message", () => {
  function compose(sessionId = 10n) {
    const engine = { ...engineWith(), tree: TREE };
    render(
      <WithChatLinks>
        <Composer
          engine={engine}
          bot={{ id: 1, name: "Scout", sessionId }}
          participants={PARTICIPANTS}
          turn={0n}
        />
      </WithChatLinks>,
    );
    return {
      engine,
      user: userEvent.setup(),
      field: screen.getByRole<HTMLTextAreaElement>("textbox"),
    };
  }

  it("offers the other chats, the latest first, without any put away", async () => {
    const { user, field } = compose();
    await user.type(field, "see #");
    expect(screen.getByRole("listbox", { name: "Chats" })).toBeVisible();
    expect(titles()).toEqual([
      "주말 여행",
      "Food @Ada [50%] #1",
      "Launch plan",
      "Launch plan",
    ]);
    await user.type(field, "LAUNCH pl");
    expect(titles()).toEqual(["Launch plan", "Launch plan"]);
    await user.type(field, "x");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("puts in the one chosen, highlighted, and sends its ID and title", async () => {
    const { engine, user, field } = compose();
    await user.type(field, "#launch{ArrowDown}{Enter}");
    expect(field).toHaveValue("#Launch plan ");
    expect(engine.send).not.toHaveBeenCalled();
    await user.type(field, "@Ada, #food{Enter}is it #1?");
    expect(field).toHaveValue(
      "#Launch plan @Ada, #Food @Ada [50%] #1 is it #1?",
    );
    expect(
      [...document.querySelectorAll(".mention-highlight")].map(
        (mark) => mark.textContent,
      ),
    ).toEqual(["#Launch plan", "@Ada", "#Food @Ada [50%] #1"]);
    await user.keyboard("{Enter}");
    expect(engine.send).toHaveBeenCalledExactlyOnceWith(
      10n,
      "#[44:Launch plan] @Ada, #[45:Food %40Ada %5B50%25%5D %231] is it #1?",
    );
  });

  it("leaves headings, words with a # in them and commands alone", async () => {
    const { engine, user, field } = compose();
    for (const text of ["# ", "## ", "C#", "a/#", "@#"]) {
      await user.clear(field);
      await user.type(field, text);
      expect(screen.queryByRole("listbox", { name: "Chats" }), text).toBeNull();
    }
    await user.clear(field);
    await user.type(field, "# Launch{Enter}");
    expect(engine.send).toHaveBeenLastCalledWith(10n, "# Launch");
    await user.type(field, "/run ls #");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("finds Korean while a syllable is being written, whose Enter chooses nothing", () => {
    const { engine, field } = compose();
    field.focus();
    fireEvent.compositionStart(field);
    // "주말 여" goes on as "행": "옇" is not a syllable of any title.
    fireEvent.change(field, { target: { value: "#주말 옇" } });
    field.setSelectionRange(5, 5);
    fireEvent.select(field);
    expect(titles()).toEqual(["주말 여행"]);
    const enter = createEvent.keyDown(field, {
      key: "Enter",
      isComposing: true,
      keyCode: 229,
    });
    fireEvent(field, enter);
    expect(field).toHaveValue("#주말 옇");
    expect(engine.send).not.toHaveBeenCalled();
  });

  it("closes with Escape until the text changes", async () => {
    const { user, field } = compose();
    await user.type(field, "#");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("listbox")).toBeNull();
    await user.type(field, "l");
    expect(titles()).toHaveLength(2);
  });

  it("is not offered in the chat of a connected app", async () => {
    const { user, field } = compose(63n);
    await user.type(field, "#");
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});

describe("a chat named in a message", () => {
  const show = (text: string, foreign = false) =>
    render(
      <WithChatLinks>
        <MessageText
          text={text}
          foreign={foreign}
          onQuickActions={() => undefined}
        />
      </WithChatLinks>,
    );

  it("opens on a press, and in a new tab as any link does", () => {
    show("전에 #[42:주말 여행]에서 본 **곳**");
    const link = screen.getByRole("link", { name: "#주말 여행" });
    expect(link).toHaveAttribute("href", "/chats/42");
    expect(link).toHaveClass("mention-highlight");
    expect(document.body).toHaveTextContent("전에 #주말 여행에서 본 곳");
    expect(fireEvent.click(link)).toBe(false);
    expect(openChat).toHaveBeenCalledExactlyOnceWith("42");
    fireEvent.click(link, { ctrlKey: true });
    expect(openChat).toHaveBeenCalledOnce();
  });

  it("keeps its title without a link where the user has no such chat", () => {
    show("#[7:Gone] and [it #[42:A]](https://example.com/)");
    expect(screen.getByText("#Gone")).toHaveClass("mention-highlight");
    expect(screen.getAllByRole("link")).toHaveLength(1);
  });

  it("never takes the ID of another person for one here", () => {
    show("#[42:Their chat]", true);
    expect(screen.getByText("#Their chat")).toBeVisible();
    expect(screen.queryByRole("link")).toBeNull();
  });
});

describe("naming bots and chats in the answers of a card", () => {
  const ask = (questions: readonly Question[], chats = true) => {
    const onSubmit = vi.fn<(submission: Submission) => Promise<void>>(() =>
      Promise.resolve(),
    );
    render(
      <WithChatLinks>
        <AnswerMentionsContext
          value={{ chat: 10n, participants: PARTICIPANTS, chats }}
        >
          <AskCard
            request={{
              request_id: "0a".repeat(16),
              session_id: "10",
              bot_id: "1",
              turn: "20",
              expires_at_ms: null,
              prompt: { title: "Trip", questions },
            }}
            botName="Scout"
            deviceKey="test-key"
            onSubmit={onSubmit}
            onOpenBrowser={() => undefined}
          />
        </AnswerMentionsContext>
      </WithChatLinks>,
    );
    return { onSubmit, user: userEvent.setup() };
  };
  const answersOf = (onSubmit: ReturnType<typeof ask>["onSubmit"]) => {
    const [submission] = onSubmit.mock.lastCall ?? [];
    return submission?.status === "answered" ? submission.answers : undefined;
  };
  const send = () => screen.getByRole("button", { name: /^Send answers?$/u });

  it("offers them in every written answer, and sends what was chosen", async () => {
    const { onSubmit, user } = ask([
      { id: "why", type: "text", title: "Why?" },
      { id: "more", type: "textarea", title: "More?" },
      { id: "where", type: "location", title: "Where?" },
      {
        id: "pick",
        type: "single_select",
        title: "Which?",
        options: [{ id: "a", label: "A" }],
        allow_other: true,
      },
    ]);
    await user.click(screen.getByRole("button", { name: "Something else" }));
    for (const field of screen.getAllByRole("textbox")) {
      await user.type(field, "as #launch");
      expect(titles()).toEqual(["Launch plan", "Launch plan"]);
      // Enter chooses, and sends nothing.
      await user.keyboard("{Enter}");
      expect(field).toHaveValue("as #Launch plan ");
      await user.type(field, "@ad{Enter}");
      expect(field).toHaveValue("as #Launch plan @Ada ");
      expect(onSubmit).not.toHaveBeenCalled();
    }
    await user.click(send());
    const written = "as #[43:Launch plan] @Ada ";
    expect(answersOf(onSubmit)).toEqual({
      why: { state: "answered", value: written },
      more: { state: "answered", value: written },
      where: { state: "answered", value: written },
      pick: { state: "answered", other: written },
    });
  });

  it("keeps Enter a new line, and one that confirms a syllable nothing at all", async () => {
    const { onSubmit, user } = ask([
      { id: "why", type: "text", title: "Why?" },
    ]);
    const field = screen.getByRole<HTMLTextAreaElement>("textbox");
    await user.type(field, "# Title{Enter}#launch");
    expect(field).toHaveValue("# Title\n#launch");
    fireEvent.keyDown(field, { key: "Enter", isComposing: true, keyCode: 229 });
    expect(field).toHaveValue("# Title\n#launch");
    await user.keyboard("{Escape}{Enter}");
    expect(field).toHaveValue("# Title\n#launch\n");
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("names only bots in a group, whose bot could not read the chat", async () => {
    const { user } = ask([{ id: "why", type: "text", title: "Why?" }], false);
    const field = screen.getByRole("textbox");
    await user.type(field, "#launch");
    expect(screen.queryByRole("listbox")).toBeNull();
    await user.type(field, " @");
    expect(
      within(screen.getByRole("listbox")).getAllByRole("option"),
    ).toHaveLength(2);
  });

  it("counts what is sent against the limit", async () => {
    const { onSubmit, user } = ask([
      {
        id: "why",
        type: "text",
        title: "Why?",
        validation: { max_length: 15 },
      },
    ]);
    await user.type(screen.getByRole("textbox"), "#launch{Enter}");
    act(() => {
      send().click();
    });
    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByText(/^Enter at most 15 characters/u)).toBeVisible();
  });
});
