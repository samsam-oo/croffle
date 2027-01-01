import { beforeEach, describe, expect, it } from "vitest";

import {
  chatReferences,
  chosenChats,
  startWithChatTitles,
  withChatIds,
  withChatTitles,
  withChosenChats,
} from "./chatReferences";
import { draftMentions, draftText, participantsOf, wireText } from "./mention";

const BOTS = participantsOf(
  1,
  [],
  [
    { id: 1, name: "Scout" },
    { id: 2, name: "Ada" },
  ],
);

// Another account, then this one: nothing is chosen any more.
beforeEach(() => {
  chosenChats.use("other");
  chosenChats.use("test");
});

describe("a stored text", () => {
  it("names chats only where the engine reads one", () => {
    const text = "전에#[42:주말 여행]에서, #[7:50%25 %5Bx%5D %40Ada %231]";
    expect(chatReferences(text).map(({ id, title }) => [id, title])).toEqual([
      ["42", "주말 여행"],
      ["7", "50% [x] @Ada #1"],
    ]);
    for (const other of [
      "# Title",
      "#42",
      "@#42",
      "#[042:a]",
      "#[0:a]",
      "#[-1:a]",
      "#[42: ]",
      "#[42:]",
      "#[42:a",
      "#[42:%2f]",
      "#[42:%5b]",
      "#[42:a@b]",
      "#[42:a\nb]",
      "#[9223372036854775808:a]",
      `#[42:${"a".repeat(121)}]`,
    ])
      expect(chatReferences(other), other).toEqual([]);
    expect(
      chatReferences(`#[9223372036854775807:${"😀".repeat(120)}]`),
    ).toHaveLength(1);
  });

  it("is decoded once", () => {
    expect(withChatTitles("#[1:%2525]")).toBe("#%25");
  });

  it("shows titles, also of one cut in a preview, and never an ID", () => {
    expect(withChatTitles("See #[42:주말 여행].")).toBe("See #주말 여행.");
    for (const cut of ["#[42:주말", "#[42:주말%", "#[42:주말%2"])
      expect(startWithChatTitles(`See ${cut}`)).toBe("See #주말");
  });
});

describe("a draft", () => {
  it("means a chat only once that was chosen", () => {
    expect(withChatIds("#주말 여행")).toBe("#주말 여행");
    const form = chosenChats.formOf({ id: "42", title: "주말 여행" });
    expect(form).toBe("#주말 여행");
    expect(withChatIds("전에 #주말 여행에서 본 곳")).toBe(
      "전에 #[42:주말 여행]에서 본 곳",
    );
  });

  it("tells chats of one title apart, and sends the title of each", () => {
    expect(chosenChats.formOf({ id: "43", title: "Plan" })).toBe("#Plan");
    expect(chosenChats.formOf({ id: "44", title: "Plan" })).toBe("#Plan (2)");
    expect(chosenChats.formOf({ id: "43", title: "Plan" })).toBe("#Plan");
    expect(withChatIds("#Plan (2), #Plan #Planning @#Plan")).toBe(
      "#[44:Plan], #[43:Plan] #Planning @#Plan",
    );
  });

  it("sends any title so that it reads back the same, without addressing a bot in it", () => {
    for (const title of [
      "50% [x] @Ada #1",
      "[7:Plan]",
      "😀".repeat(130),
      " a\n\tb ",
    ]) {
      const form = chosenChats.formOf({ id: "9", title });
      const draft = `@Ada ${form} ok`;
      const sent = wireText(draft, BOTS);
      const [read, ...more] = chatReferences(sent);
      expect(more).toEqual([]);
      expect(read?.id).toBe("9");
      expect(`#${read?.title ?? ""}`).toBe(form);
      expect(draftText(sent, BOTS)).toBe(draft);
      // The bot it is to, and the chat; not the one in the title.
      expect(draftMentions(draft, BOTS)).toHaveLength(2);
    }
  });

  it("leaves a command as typed", () => {
    chosenChats.formOf({ id: "42", title: "Plan" });
    expect(wireText("/run grep #Plan notes", BOTS)).toBe(
      "/run grep #Plan notes",
    );
    expect(draftMentions("/run grep #Plan notes", BOTS)).toEqual([]);
  });

  it("goes on from what was sent", () => {
    const text = withChosenChats("See #[42:Plan] and # Title");
    expect(text).toBe("See #Plan and # Title");
    expect(withChatIds(text)).toBe("See #[42:Plan] and # Title");
  });

  it("means nothing under another account", () => {
    chosenChats.formOf({ id: "42", title: "Plan" });
    chosenChats.use("third");
    expect(withChatIds("#Plan")).toBe("#Plan");
  });
});
