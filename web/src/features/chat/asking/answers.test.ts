import { describe, expect, it } from "vitest";

import {
  answerProblem,
  tooLarge,
  visibleQuestions,
  type Draft,
} from "./answers";
import type { Answer, Prompt, Question } from "./types";

function question(change: Partial<Question>): Question {
  return { id: "q", type: "text", title: "Question", ...change };
}

const value = (given: string | number): Answer => ({
  state: "answered",
  value: given,
});

describe("which questions show", () => {
  const prompt: Prompt = {
    title: "Trip",
    questions: [
      question({ id: "travel", type: "boolean" }),
      question({
        id: "means",
        type: "multi_select",
        visible_when: { question: "travel", equals: true },
      }),
      question({
        id: "seat",
        visible_when: { question: "means", equals: "train" },
      }),
    ],
  };
  const shown = (draft: Draft) =>
    visibleQuestions(prompt, draft).map(({ id }) => id);

  it("hides what depends on a hidden question, whatever was answered there", () => {
    const means: Answer = { state: "answered", options: ["bus", "train"] };
    expect(
      shown(
        new Map<string, Answer>([
          ["travel", { state: "answered", value: true }],
          ["means", means],
        ]),
      ),
    ).toEqual(["travel", "means", "seat"]);
    expect(
      shown(
        new Map<string, Answer>([
          ["travel", { state: "answered", value: false }],
          ["means", means],
        ]),
      ),
    ).toEqual(["travel"]);
  });

  it("takes neither a delegated answer nor other words for the one asked for", () => {
    expect(shown(new Map([["travel", { state: "delegated" }]]))).toEqual([
      "travel",
    ]);
    expect(
      shown(
        new Map<string, Answer>([
          ["travel", { state: "answered", value: true }],
          ["means", { state: "answered", other: "train" }],
        ]),
      ),
    ).toEqual(["travel", "means"]);
  });
});

describe("what keeps an answer from being sent", () => {
  it("counts characters as the engine does, not UTF-16 units", () => {
    const short = question({ validation: { max_length: 2 } });
    expect(answerProblem(short, value("👍👍"))).toBeNull();
    expect(answerProblem(short, value("👍👍👍"))).toMatch(/at most 2/u);
  });

  it.each([
    ["text", 500, 1000],
    ["textarea", 4000, 8000],
  ] as const)(
    "bounds multiline %s answers by code points",
    (type, max, most) => {
      const q = question({ type });
      const full = `${"가".repeat(max - 2)}\n👍`;
      expect(answerProblem(q, value(full))).toBeNull();
      expect(answerProblem(q, value(`${full}나`))).toMatch(
        new RegExp(`at most ${String(max)}`, "u"),
      );
      const longest = `${"👍".repeat(most - 2)}\n가`;
      const explicit = question({ type, validation: { max_length: most } });
      expect(answerProblem(explicit, value(longest))).toBeNull();
      expect(answerProblem(explicit, value(`${longest}나`))).toMatch(
        new RegExp(`at most ${String(most)}`, "u"),
      );
      const bounded = question({
        type,
        validation: { min_length: 3, max_length: 5 },
      });
      expect(answerProblem(bounded, value("가\n👍"))).toBeNull();
      expect(answerProblem(bounded, value("가\r\n👍"))).toBeNull();
      expect(answerProblem(bounded, value("가\u2028👍\u2029나"))).toBeNull();
      expect(answerProblem(bounded, value("가\n👍\n나나"))).toMatch(
        /at most 5/u,
      );
      expect(answerProblem(bounded, value("가\n"))).toMatch(/at least 3/u);
      expect(answerProblem(bounded, value("가\n\u202e👍"))).toMatch(
        /hidden characters/u,
      );
      expect(answerProblem(bounded, value("가\n\0👍"))).toMatch(
        /hidden characters/u,
      );
    },
  );

  it("bounds free answers by code points including their line breaks", () => {
    const q = question({ type: "single_select", allow_other: true });
    const other = (text: string): Answer => ({
      state: "answered",
      other: text,
    });
    const full = `${"👍".repeat(498)}\n가`;
    expect(answerProblem(q, other(full))).toBeNull();
    expect(answerProblem(q, other(`${full}나`))).toMatch(/at most 500/u);
    expect(answerProblem(q, other("first\r\nlast"))).toBeNull();
    expect(answerProblem(q, other("\n \n"))).not.toBeNull();
    expect(answerProblem(q, other("first\n\u202elast"))).toMatch(
      /hidden characters/u,
    );
  });

  it("does not extend multiline text to locations", () => {
    const q = question({ type: "location" });
    for (const text of [
      "Seoul\nStation",
      "Seoul\rStation",
      "Seoul\u2028Station",
    ]) {
      expect(answerProblem(q, value(text))).toMatch(/hidden characters/u);
    }
  });

  it("measures steps from the lowest value and tolerates decimals", () => {
    const number = question({
      type: "number",
      validation: { min: 0.1, max: 1, step: 0.1 },
    });
    expect(answerProblem(number, value(0.3))).toBeNull();
    expect(answerProblem(number, value(0.35))).not.toBeNull();
    expect(answerProblem(number, value(1.1))).toMatch(/1 or less/u);
    expect(answerProblem(number, value(0))).toMatch(/0\.1 or more/u);
  });

  it("wants both dates, in order, also of an optional range", () => {
    const range = question({ type: "date_range", required: false });
    const dates = (start: string, end: string): Answer => ({
      state: "answered",
      value: { start, end },
    });
    expect(answerProblem(range, dates("2026-01-02", ""))).toMatch(/both/u);
    expect(answerProblem(range, dates("2026-01-02", "2026-01-01"))).toMatch(
      /on or after/u,
    );
    expect(answerProblem(range, dates("2026-01-02", "2026-01-02"))).toBeNull();
    expect(answerProblem(range, dates("", ""))).toBeNull();
  });

  it("accepts blank text only for an optional question", () => {
    expect(answerProblem(question({}), value("  "))).not.toBeNull();
    expect(
      answerProblem(question({ required: false }), value("  ")),
    ).toBeNull();
    expect(answerProblem(question({}), { state: "delegated" })).toBeNull();
  });

  it("refuses text that looks different from what it is", () => {
    expect(answerProblem(question({}), value("safe\u202etxt"))).toMatch(
      /hidden characters/u,
    );
  });
});

it("measures all answers together in bytes", () => {
  expect(tooLarge({ a: value("a".repeat(20_000)) })).toBe(false);
  expect(tooLarge({ a: value("가".repeat(20_000)) })).toBe(true);
});
