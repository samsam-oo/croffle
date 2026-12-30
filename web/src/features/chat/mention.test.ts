import { describe, expect, it } from "vitest";

import {
  addresseesOf,
  carryMentions,
  completeMention,
  draftMentions,
  mentionOf,
  mentionRanges,
  mentionSuggestions,
  participantsOf,
  readersOf,
  recipientsOf,
  shownMentions,
  unmentioned,
  wireText,
  type MentionTarget,
  type Participant,
} from "./mention";

function named(id: number, name: string, label = name): Participant {
  return { id, name, label };
}

const scout = named(1, "Scout");
const ann = named(3, "Ann");
const annLee = named(4, "Ann Lee");
const hash = named(6, "#7");
const tester = named(12, "테스트");
/** Two bots of one name, as every list numbers them. */
const first = named(1, "Scout", "Scout (1)");
const twin = named(5, "Scout", "Scout (2)");

const people = [scout, ann, annLee];
const twins = [first, twin];

/** `text` with `|` marking the caret, as text and caret. */
function at(marked: string): [string, number] {
  const caret = marked.indexOf("|");
  return [marked.slice(0, caret) + marked.slice(caret + 1), caret];
}

function suggest(marked: string, list: readonly Participant[] = people) {
  const [text, caret] = at(marked);
  return mentionSuggestions(text, caret, list);
}

/** The draft after completing `target`, `|` marking the caret. */
function complete(
  marked: string,
  target: MentionTarget,
  list: readonly Participant[] = people,
) {
  const [text, caret] = at(marked);
  const next = completeMention(text, caret, target, list);
  return next.text.slice(0, next.caret) + "|" + next.text.slice(next.caret);
}

/** The one recipient of `text`, or null for none or several. */
function recipientOf(text: string, list: readonly Participant[] = people) {
  const found = recipientsOf(text, list);
  return found?.length === 1 ? found[0] : null;
}

/** The first leading mention's range, or null without one. */
function mentionRange(text: string, list: readonly Participant[] = people) {
  return mentionRanges(text, list)[0] ?? null;
}

describe("mentions in a group", () => {
  it("reads a command after the leading mention only, as the engine does", () => {
    expect(unmentioned("@Ann Lee /run ls", people)).toBe(" /run ls");
    expect(unmentioned("@#3 /read a.txt", people)).toBe(" /read a.txt");
    expect(unmentioned("/run ls", people)).toBe("/run ls");
    // No single participant named: the text stays whole, never a command.
    expect(unmentioned("@Nobody /run ls", people)).toBe("@Nobody /run ls");
    // Without participants nothing is a mention.
    expect(unmentioned("@Ann /run ls", undefined)).toBe("@Ann /run ls");
  });

  it("never names a participant by ID, even where the name alone will not do", () => {
    const list = [scout, ann, annLee, hash];
    expect(mentionOf(annLee, list)).toBe("@Ann Lee");
    expect(mentionOf(scout, list)).toBe("@Scout");
    // Read as "Ann Lee" if the message went on "Lee …", or as an ID.
    expect(mentionOf(ann, list)).toBe('@"Ann"');
    expect(mentionOf(hash, list)).toBe('@"#7"');
    expect(twins.map((bot) => mentionOf(bot, twins))).toEqual([
      "@Scout (1)",
      "@Scout (2)",
    ]);
    // Another bot of the name is not in this group.
    expect(mentionOf(twin, [twin, ann])).toBe("@Scout");
    expect(mentionOf(named(8, "", "Unknown bot"), list)).toBe("@Unknown bot");
  });

  it("reads the leading mention as the engine does, the longest name first", () => {
    expect(recipientOf("hello", people)).toBe(scout);
    expect(recipientOf("@Ann Lee hi", people)).toBe(annLee);
    expect(recipientOf("@Ann hi", people)).toBe(ann);
    expect(recipientOf("@Ann", people)).toBe(ann);
    expect(recipientOf("@#4 hi", people)).toBe(annLee);
    expect(recipientOf("@#04 hi", people)).toBe(annLee);
    expect(recipientOf("  @Ann\nhi", people)).toBe(ann);
    expect(recipientOf("@ann hi", people)).toBeNull();
    expect(recipientOf("@Annie hi", people)).toBeNull();
    expect(recipientOf("@#9 hi", people)).toBeNull();
    expect(recipientOf("@", people)).toBeNull();
    expect(recipientOf("mail me@Ann", people)).toBe(ann);
  });

  it("refuses a name two participants share, as the engine does", () => {
    expect(recipientOf("@Scout hi", twins)).toBeNull();
    expect(mentionRange("@Scout hi", twins)).toBeNull();
    expect(recipientOf("@#5 hi", twins)).toBe(twin);
  });

  it("reads `@#` and digits as an ID, never as a name", () => {
    expect(recipientOf("@#7 hi", [scout, hash])).toBeNull();
    expect(recipientOf("@#6 hi", [scout, hash])).toBe(hash);
    expect(recipientOf("@#4x hi", people)).toBeNull();
  });

  it("addresses every leading mention, each once, in order", () => {
    expect(recipientsOf("@Ann @Scout hi", people)).toEqual([ann, scout]);
    expect(recipientsOf("@Ann Lee\n@#3\thi", people)).toEqual([annLee, ann]);
    expect(recipientsOf("@Ann @Ann hi", people)).toEqual([ann]);
    expect(recipientsOf("@Ann\u3000@Scout hi", people)).toEqual([ann, scout]);
    expect(recipientsOf("@Ann hi @Scout", people)).toEqual([ann, scout]);
    expect(unmentioned("@Ann @#4 /run ls", people)).toBe(" /run ls");
  });

  it("reads `@all` as every participant, the lead first", () => {
    expect(recipientsOf("@all hi", people)).toEqual(people);
    expect(recipientsOf("@Ann Lee @all hi", people)).toEqual([
      annLee,
      scout,
      ann,
    ]);
    expect(recipientsOf("@all @Ann hi", people)).toEqual(people);
    expect(unmentioned("@all /run ls", people)).toBe(" /run ls");
    // Only lowercase `@all` alone is everyone; the rest are names.
    expect(recipientsOf("@All hi", people)).toBeNull();
    expect(recipientsOf("@allx hi", people)).toBeNull();
    const all = named(9, "all");
    expect(recipientsOf("@all hi", [scout, all])).toEqual([scout, all]);
    expect(mentionOf(all, [scout, all])).toBe('@"all"');
    expect(mentionOf(named(10, "all hands"), people)).toBe('@"all hands"');
    expect(mentionOf("all", people)).toBe("@all");
  });

  it("refuses the whole message for any unknown mention among them", () => {
    expect(recipientsOf("@Ann @Nobody hi", people)).toBeNull();
    expect(recipientsOf("@Ann @ hi", people)).toBeNull();
    expect(recipientsOf("@Ann @", people)).toBeNull();
    expect(unmentioned("@Ann @Nobody /run ls", people)).toBe(
      "@Ann @Nobody /run ls",
    );
  });
});

describe("the range of a leading mention", () => {
  it("covers `@` and the name, not the whitespace around it", () => {
    expect(mentionRange("  @Ann Lee  hi", people)).toEqual({
      start: 2,
      end: 10,
      label: "@Ann Lee",
    });
    expect(mentionRange("@#3\nhi", people)).toEqual({
      start: 0,
      end: 3,
      label: '@"Ann"',
    });
    expect(mentionRange("@테스트 안녕", [scout, tester])).toEqual({
      start: 0,
      end: 4,
      label: "@테스트",
    });
  });

  it("is absent for anything but a mention of one participant", () => {
    expect(mentionRange("@Nobody hi", people)).toBeNull();
    expect(mentionRange("@Ann, hi", people)).toEqual({
      start: 0,
      end: 4,
      label: "@Ann",
    });
    expect(mentionRange("hi @Ann", people)).toEqual({
      start: 3,
      end: 7,
      label: "@Ann",
    });
    expect(mentionRange("", people)).toBeNull();
  });

  it("covers each leading mention, up to an unknown one", () => {
    expect(mentionRanges(" @Ann\n@all  @#4 hi @Scout", people)).toEqual([
      { start: 1, end: 5, label: "@Ann" },
      { start: 6, end: 10, label: "@all" },
      { start: 12, end: 15, label: "@Ann Lee" },
      { start: 19, end: 25, label: "@Scout" },
    ]);
    expect(mentionRanges("@Ann @Nobody @Scout hi", people)).toEqual([
      { start: 0, end: 4, label: "@Ann" },
      { start: 13, end: 19, label: "@Scout" },
    ]);
  });
});

describe("a draft and the message it sends", () => {
  it("sends the forms the engine does not know as IDs, and shows them back", () => {
    for (const [list, draft, wire] of [
      [twins, " @Scout (2)\n@Scout (1) hi (2)", " @#5\n@#1 hi (2)"],
      [people, '@"Ann" Lee is out', "@#3 Lee is out"],
      [people, '@Scout @"Ann" /run ls', "@Scout @#3 /run ls"],
    ] as const) {
      expect(wireText(draft, list)).toBe(wire);
      expect(shownMentions(wire, list)).toBe(draft);
    }
  });

  it("tells a bot named like `@all` or an ID from everyone and that ID", () => {
    const all = named(9, "all");
    const seven = named(7, "Seven");
    const list = [all, hash, seven];
    expect(wireText('@"all" hi', list)).toBe("@#9 hi");
    expect(wireText('@"#7" hi', list)).toBe("@#6 hi");
    expect(wireText("@all hi", list)).toBe("@all hi");
    expect(wireText("@#7 hi", list)).toBe("@#7 hi");
  });

  it("leaves everything else as typed", () => {
    for (const text of ["@#5 hi", "@Scout (3) hi", "@Scout hi"]) {
      expect(wireText(text, twins)).toBe(text);
    }
    // A numbered list after a name is the message, not part of the name.
    expect(wireText("@Ann (1) lint (2) test", people)).toBe(
      "@Ann (1) lint (2) test",
    );
    expect(wireText("@Scout (2) hi", undefined)).toBe("@Scout (2) hi");
    expect(shownMentions("@#5 hi", undefined)).toBe("@#5 hi");
    expect(shownMentions("@#9 hi @#5", twins)).toBe("@#9 hi @Scout (2)");
    expect(wireText("hi @Scout (2)!", twins)).toBe("hi @#5!");
  });

  it("reads a bot's own name before another's number", () => {
    const list = [first, twin, named(8, "Scout (2) Jr")];
    const mention = mentionOf(twin, list);
    expect(recipientsOf(wireText(`${mention} Jr hi`, list), list)).toEqual([
      twin,
    ]);
    expect(wireText("@Scout (2) Jr hi", list)).toBe("@Scout (2) Jr hi");
  });

  it("marks each mention where the draft has it", () => {
    expect(draftMentions("@Scout (2) @all hi", twins)).toMatchObject([
      { start: 0, end: 10 },
      { start: 11, end: 15 },
    ]);
  });

  it("keeps naming the same bot when the numbers change", () => {
    const third = named(8, "Scout", "Scout (3)");
    const before = [first, twin, third];
    // The first was renamed, so the others move up.
    const after = [
      named(1, "Max"),
      named(5, "Scout", "Scout (1)"),
      named(8, "Scout", "Scout (2)"),
    ];
    expect(carryMentions("@Scout (2) hi", before, after)).toBe("@Scout (1) hi");
    expect(carryMentions("@Scout (3) hi", before, [first, twin])).toBe(" hi");
    expect(carryMentions("@#5 hi", before, after)).toBe("@#5 hi");
  });

  it("keeps meaning the same bot of a shared room, whose slots change, and no one once it is gone", () => {
    const of = (id: number, key: string, label: string): Participant => ({
      id,
      key,
      name: "Echo",
      label,
    });
    const alone = [of(-1, "kai:1", "Echo")];
    const joined = [of(-1, "ann:1", "Echo (1)"), of(-2, "kai:1", "Echo (2)")];
    expect(carryMentions("@Echo hi", alone, joined)).toBe("@Echo (2) hi");
    const left = joined.slice(0, 1);
    const orphan = carryMentions("@Echo (2) hi", joined, left);
    expect(recipientsOf(orphan, left)).toBeNull();
    expect(carryMentions("@all hi", joined, left)).toBe("@all hi");
  });
});

describe("references anywhere in prose", () => {
  it.each([
    ",",
    "!",
    "?",
    ";",
    ":",
    "，",
    "。",
    "！",
    "？",
    "、",
    ".",
    "\u0085",
    "\u3000",
    "",
  ])(
    "routes and highlights before %j without requiring space before @",
    (suffix) => {
      const text = `한글@Ann Lee${suffix}`;
      expect(recipientsOf(text, people)).toEqual([annLee]);
      expect(mentionRanges(text, people)).toEqual([
        { start: 2, end: 10, label: "@Ann Lee" },
      ]);
    },
  );

  it("does not match email domain prefixes or case-fold routing", () => {
    for (const text of ["mail@Ann.com", "hi @ann", "hi @#3.com"]) {
      expect(recipientsOf(text, people)).toEqual([scout]);
      expect(mentionRanges(text, people)).toEqual([]);
    }
    expect(recipientsOf("앞@#4! 뒤 @all", people)).toEqual([
      annLee,
      scout,
      ann,
    ]);
    expect(recipientsOf("hi @Nobody then @Ann", people)).toEqual([ann]);
    expect(recipientsOf("@Nobody hi @Ann", people)).toBeNull();
  });

  it("keeps command arguments and inline command-looking prose intact", () => {
    expect(recipientsOf("@Ann /run echo @Scout", people)).toEqual([ann]);
    expect(recipientsOf("/run echo @Ann", people)).toEqual([scout]);
    expect(wireText("/run echo @Scout (2)", twins)).toBe(
      "/run echo @Scout (2)",
    );
    expect(unmentioned("먼저@Ann /run echo hi", people)).toBe(
      "먼저@Ann /run echo hi",
    );
    expect(unmentioned("@Ann, /run echo hi", people)).toBe(
      "@Ann, /run echo hi",
    );
    const direct = participantsOf(1, [], [scout, ann]);
    expect(unmentioned("@Ann /run echo hi", direct)).toBe("@Ann /run echo hi");
    expect(unmentioned("@Scout @Ann /run echo hi", direct)).toBe(
      "@Scout @Ann /run echo hi",
    );
    expect(unmentioned("@Scout /run echo @Ann", direct)).toBe(
      " /run echo @Ann",
    );
  });

  it("completes before existing suffixes, preserves punctuation and follows Korean caret text", () => {
    expect(complete("앞@|suffix 뒤", scout)).toBe("앞@Scout |suffix 뒤");
    expect(complete("앞@|Ann 뒤", scout)).toBe("앞@Scout |Ann 뒤");
    expect(complete("앞@A|nn, 뒤", scout)).toBe("앞@Scout |, 뒤");
    expect(complete("앞@테|뒤", tester, [scout, tester])).toBe("앞@테스트 |뒤");
    expect(suggest("앞@텟| 뒤", [scout, tester])).toEqual([tester]);
    expect(wireText("앞 @Scout (2)! 뒤", twins)).toBe("앞 @#5! 뒤");
    expect(shownMentions("앞 @#5! 뒤", twins)).toBe("앞 @Scout (2)! 뒤");
  });
});

describe("participants of a group", () => {
  it("numbers shared names over all bots and never shows an ID", () => {
    const bots = [
      { id: 1, name: "Scout" },
      { id: 2, name: "Ada" },
      { id: 5, name: "Scout" },
    ];
    expect(participantsOf(5, [2, 5, 77], bots)).toEqual([
      twin,
      named(2, "Ada"),
      named(77, "", "Unknown bot"),
      { ...first, part: "guest" },
    ]);
  });

  it("has the one bot of a direct chat first, then every other as a guest", () => {
    const bots = [scout, ann, annLee].map(({ id, name }) => ({ id, name }));
    expect(participantsOf(3, [], bots)).toEqual([
      { ...ann, part: "own" },
      { ...scout, part: "guest" },
      { ...annLee, part: "guest" },
    ]);
  });
});

describe("participants offered while a mention is typed", () => {
  it("offers everyone after a lone `@`, after any whitespace", () => {
    expect(suggest("@|")).toEqual([...people, "all"]);
    expect(suggest("\n  @|")).toEqual([...people, "all"]);
  });

  it("offers `@all` after the participants while what is typed starts it", () => {
    expect(suggest("@al|")).toEqual(["all"]);
    expect(suggest("@all|")).toEqual(["all"]);
    expect(suggest("@Al|")).toEqual([]);
    expect(suggest("@|", [scout])).toEqual([scout]);
  });

  it("offers the participants not mentioned yet after earlier mentions", () => {
    expect(suggest("@Ann @|")).toEqual([scout, annLee, "all"]);
    expect(suggest("@Ann\n@sc|")).toEqual([scout]);
    expect(suggest("@Ann @Scout @Ann Lee @|")).toEqual([]);
    expect(suggest("@all @|")).toEqual([]);
    expect(suggest("@A|nn @Scout")).toEqual([ann, annLee]);
    expect(suggest("@Ann @Scout |")).toBeNull();
    expect(suggest("@Ann |@Scout")).toBeNull();
    expect(suggest("@Ann hi @|")).toEqual([scout, annLee, "all"]);
  });

  it("filters by any part of the name, ignoring case", () => {
    expect(suggest("@sc|")).toEqual([scout]);
    expect(suggest("@LEE|")).toEqual([annLee]);
    expect(suggest("@an|")).toEqual([ann, annLee]);
  });

  it("finds a participant by ID", () => {
    expect(suggest("@#4|")).toEqual([annLee]);
    expect(suggest("@#|")).toEqual(people);
    expect(suggest("@#1|", [scout, named(10, "Ten")])).toEqual([
      scout,
      named(10, "Ten"),
    ]);
  });

  it("tells bots of one name apart by number", () => {
    expect(suggest("@Scout|", twins)).toEqual(twins);
    expect(suggest("@Scout |", twins)).toEqual(twins);
    expect(suggest("@Scout (2|", twins)).toEqual([twin]);
    expect(suggest("@Scout (2) |", twins)).toBeNull();
    expect(suggest('@"Ann"|')).toEqual([ann]);
  });

  it("matches Korean names, also while a syllable is being composed", () => {
    const list = [scout, tester];
    expect(suggest("@테스|", list)).toEqual([tester]);
    expect(suggest("@ㅌ|", list)).toEqual([tester]);
    expect(suggest("@텟|", list)).toEqual([tester]);
    expect(suggest("@테스트 |", list)).toBeNull();
  });

  it("goes on into a longer name after a complete one and a space", () => {
    expect(suggest("@Ann L|")).toEqual([annLee]);
    expect(suggest("@Ann |")).toBeNull();
    expect(suggest("@Ann hello|")).toBeNull();
    expect(suggest("@Ann Lee |")).toBeNull();
  });

  it("is empty, not absent, for a mention that matches no one", () => {
    expect(suggest("@Nobody|")).toEqual([]);
    expect(suggest("@Annie|")).toEqual([]);
  });

  it("is absent before @ or after a mention's line, but works mid-message", () => {
    expect(suggest("|@Ann")).toBeNull();
    expect(suggest(" |@Ann")).toBeNull();
    expect(suggest("@Nobody\nhi|")).toBeNull();
    expect(suggest("@Ann\n|")).toBeNull();
    expect(suggest("mail me@An|")).toEqual([ann, annLee]);
    expect(suggest("hi @|")).toEqual([...people, "all"]);
    expect(suggest("|")).toBeNull();
  });

  it("follows the caret, not the end of the draft", () => {
    expect(suggest("@A|nn hello")).toEqual([ann, annLee]);
    expect(suggest("@Ann hello|", people)).toBeNull();
  });
});

describe("completing a mention", () => {
  it("puts the mention and one space in place of the typed word", () => {
    expect(complete("@Sc|", scout)).toBe("@Scout |");
    expect(complete("@|", scout)).toBe("@Scout |");
    expect(complete("  @sc|", scout)).toBe("  @Scout |");
    expect(complete("@Ann L|", annLee)).toBe("@Ann Lee |");
    expect(complete("@테|", tester, [scout, tester])).toBe("@테스트 |");
  });

  it("keeps the rest of the draft when the start is edited", () => {
    expect(complete("@Sc| ship it", scout)).toBe("@Scout |ship it");
    expect(complete("@A|nn  ship it", annLee)).toBe("@Ann Lee | ship it");
    expect(complete("@Sc|xyz ship it", scout)).toBe("@Scout |xyz ship it");
    expect(complete("@Nob|ody ship it", scout)).toBe("@Scout |ody ship it");
    expect(complete("@Ann L|ee ship it", scout)).toBe("@Scout |ship it");
  });

  it("adds the number to a shared name, keeping the message after it", () => {
    expect(complete("@Scout|", twin, twins)).toBe("@Scout (2) |");
    expect(complete("@Scout |ship it", twin, twins)).toBe(
      "@Scout (2) |ship it",
    );
    expect(complete("@Scout (|1) ship it", twin, twins)).toBe(
      "@Scout (2) |ship it",
    );
  });

  it("keeps a line break after the mention", () => {
    expect(complete("@Ann|\n```\ncode\n```", scout)).toBe(
      "@Scout\n|```\ncode\n```",
    );
  });

  it("keeps earlier mentions while the next one is typed", () => {
    expect(complete("@Ann @Sc|", scout)).toBe("@Ann @Scout |");
    expect(complete("@Ann\n@|", annLee)).toBe("@Ann\n@Ann Lee |");
    expect(complete("@A|nn @Scout hi", annLee)).toBe("@Ann Lee |@Scout hi");
  });

  it("adds a picked participant after the leading mentions wherever the caret is", () => {
    expect(complete("@Ann Lee  ship it|", scout)).toBe(
      "@Ann Lee @Scout |ship it",
    );
    expect(complete("|@#3 ship it", annLee)).toBe("@#3 @Ann Lee |ship it");
    expect(complete("@Ann ship| it", scout)).toBe("@Ann @Scout |ship it");
  });

  it("leaves a draft that already addresses the participant as it is", () => {
    expect(complete("@Ann ship| it", ann)).toBe("@Ann |ship it");
    expect(complete("@all ship| it", scout)).toBe("@all |ship it");
  });

  it("puts `@all` in place of the leading mentions", () => {
    expect(complete("@Ann @Scout ship| it", "all")).toBe("@all |ship it");
    expect(complete("@Ann @al|", "all")).toBe("@Ann @all |");
    expect(complete("ship it|", "all")).toBe("@all |ship it");
  });

  it("goes before a draft without one, or with an unknown one and the caret past it", () => {
    expect(complete("ship it|", ann)).toBe('@"Ann" |ship it');
    expect(complete("|", scout)).toBe("@Scout |");
    expect(complete("  |", scout)).toBe("@Scout |");
    expect(complete("@Nobody ship it|", scout)).toBe("@Scout |@Nobody ship it");
    expect(complete("|@Nobody ship it", scout)).toBe("@Scout |@Nobody ship it");
    expect(complete("hi @An|", ann)).toBe('hi @"Ann" |');
  });

  it("leaves mentions the caller can read back", () => {
    const [text, caret] = at("@Scout @an| ship it");
    const next = completeMention(text, caret, annLee, people).text;
    expect(recipientsOf(next, people)).toEqual([scout, annLee]);
    expect(mentionRanges(next, people)).toEqual([
      { start: 0, end: 6, label: "@Scout" },
      { start: 7, end: 15, label: "@Ann Lee" },
    ]);
    expect(unmentioned(next, people)).toBe(" ship it");
  });
});

describe("mentions of bots that are not of the chat", () => {
  const guest = (participant: Participant): Participant => ({
    ...participant,
    part: "guest",
  });
  const own: Participant = { ...scout, part: "own" };
  const visitor = guest(ann);
  const lee = guest(annLee);
  /** Scout's one-to-one chat. */
  const direct = [own, visitor, lee];
  /** A group of Scout and Max. */
  const max = named(8, "Max");
  const group = [scout, max, visitor, lee];

  it("references another bot without changing a direct chat's respondent", () => {
    for (const text of ["@Ann Lee hi", "@#3 hi", "hi @Ann"]) {
      expect(recipientsOf(text, direct)).toEqual([own]);
    }
    expect(recipientsOf("@Ann Lee hi", group)).toEqual([lee]);
    expect(recipientsOf("@#3 hi", group)).toEqual([visitor]);
    expect(recipientsOf("hi @Ann", group)).toEqual([visitor]);
    expect(unmentioned("@Ann /run ls", direct)).toBe("@Ann /run ls");
    expect(unmentioned("@Ann /run ls", group)).toBe(" /run ls");
  });

  it("starts the chat's own bot first, whatever the order", () => {
    expect(recipientsOf("@Ann @Scout @Ann Lee hi", direct)).toEqual([own]);
    expect(recipientsOf("@Ann @Scout hi", group)).toEqual([visitor, scout]);
  });

  it("reads what names no one as text in a one-to-one chat only", () => {
    for (const text of ["@Nobody hi", "@all hi", "@", "@#9 hi", "@media x"]) {
      expect(recipientsOf(text, direct)).toEqual([own]);
      expect(unmentioned(text, direct)).toBe(text);
      expect(wireText(text, direct)).toBe(text);
      expect(mentionRanges(text, direct)).toEqual([]);
    }
    expect(recipientsOf("@Ann @Nobody hi", direct)).toEqual([own]);
    expect(unmentioned("@Ann @all hi", direct)).toBe("@Ann @all hi");
    expect(recipientsOf("@Ann @Nobody hi", group)).toBeNull();
  });

  it("never counts a guest as everyone", () => {
    expect(recipientsOf("@Ann @all hi", group)).toEqual([visitor, scout, max]);
    expect(suggest("@all @|", group)).toEqual([visitor, lee]);
    expect(complete("@all hi|", visitor, group)).toBe('@all @"Ann" |hi');
    expect(complete("@Max @Ann Lee hi|", "all", group)).toBe(
      "@Ann Lee @all |hi",
    );
  });

  it("means the chat's bot by a shared name, and a guest by its ID", () => {
    const bots = [first, twin, named(7, "Scout", "Scout (3)")].map(
      ({ id, name }) => ({ id, name }),
    );
    const list = participantsOf(5, [], bots);
    expect(recipientsOf("@Scout hi", list)).toEqual([list[0]]);
    expect(
      list.map((bot) => wireText(`${mentionOf(bot, list)} hi`, list)),
    ).toEqual(["@#5 hi", "@#1 hi", "@#7 hi"]);
    // Between guests alone the name says nothing.
    const guests = list.slice(1);
    const ada: Participant = { ...named(2, "Ada"), part: "own" };
    expect(recipientsOf("@Scout hi", [ada, ...guests])).toEqual([ada]);
    expect(recipientsOf("@Scout hi", [max, ...guests])).toBeNull();
  });

  it("reaches a bot named like `@all` by its ID", () => {
    const all = guest(named(9, "all"));
    const list = [own, all];
    expect(recipientsOf("@all hi", list)).toEqual([own]);
    expect(wireText(`${mentionOf(all, list)} hi`, list)).toBe("@#9 hi");
  });

  it("offers group guests last, and allows repeated direct references", () => {
    expect(suggest("@|", group)).toEqual([scout, max, "all", visitor, lee]);
    expect(suggest("@|", direct)).toEqual([own, visitor, lee]);
    expect(suggest("@Ann Lee @|", direct)).toEqual([own, visitor, lee]);
    // Text, so there is nothing to say about it.
    expect(suggest("@Nobody|", direct)).toBeNull();
    expect(suggest("@Nobody|", group)).toEqual([]);
  });

  it("tells who a message is to only where that is not plain", () => {
    expect(addresseesOf("hi", direct)).toBeNull();
    expect(addresseesOf("@Ann @Scout hi", direct)).toBeNull();
    expect(addresseesOf("hi", group)).toBe("Scout");
  });

  it("goes by the bot the engine asked for a stored message", () => {
    expect(readersOf("@Ann hi", 3n, direct)).toBeUndefined();
    expect(readersOf("@Ann @Scout hi", 1n, direct)).toBe(direct);
    expect(readersOf("@Ann hi", 1n, direct)).toBe(direct);
    expect(readersOf("@Bea hi", 3n, direct)).toBeUndefined();
    expect(readersOf("@Bea hi", 3n, group)).toBe(group);
  });
});
