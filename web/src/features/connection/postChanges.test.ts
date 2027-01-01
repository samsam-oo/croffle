import { create } from "@bufbuild/protobuf";
import { describe, expect, it } from "vitest";

import {
  EventSchema,
  PostSchema,
} from "../../generated/croffle/v1/envelope_pb";
import { withChanges } from "./postChanges";
import type { ChatEvent } from "./types";

type Fields = Partial<Omit<NonNullable<ChatEvent["post"]>, "$typeName">>;

function event(kind: string, seq: number, text: string, fields: Fields = {}) {
  const { reactions = [], ...post } = fields;
  return create(EventSchema, {
    cursor: BigInt(seq),
    kind,
    text,
    imageCount: kind === "post" ? 1 : 0,
    post: create(PostSchema, {
      id: `p${String(seq)}`,
      author: "kai",
      roomSeq: BigInt(seq),
      reactions,
      ...post,
    }),
  });
}

const change = (kind: string, seq: number, text: string, fields: Fields = {}) =>
  event(kind, seq, text, { of: "p1", ...fields });

const shown = (post: ChatEvent, ...changes: ChatEvent[]) =>
  withChanges([post, ...changes], new Map([["p1", changes]]))[0];

describe("posts as later entries leave them", () => {
  it("counts only what the engine did not put in yet", () => {
    const post = event("post", 1, "Second", { edited: true, changed: 5n });
    const old = change("post_edit", 5, "First");
    expect(withChanges([post, old], new Map([["p1", [old]]]))).toEqual([post]);
    expect(shown(post, old, change("post_edit", 6, "Third"))).toMatchObject({
      text: "Third",
      post: { edited: true, changed: 6n },
    });
  });

  it("has one reaction of a person with each emoji", () => {
    const react = (seq: number, emoji: string, on: boolean, author = "lea") =>
      change("post_react", seq, "", { emoji, on, author });
    const post = event("post", 1, "Hi");
    const all = [
      react(2, "👍", true),
      react(3, "👍", true),
      react(4, "👍", true, "ben"),
      react(5, "🎉", true),
      react(6, "🎉", false),
    ];
    expect(shown(post, ...all)?.post?.reactions).toEqual([
      expect.objectContaining({ emoji: "👍", by: ["lea", "ben"] }),
    ]);
  });

  it("keeps a person's reactions separate from each of their bots", () => {
    const post = event("post", 1, "Hi");
    const react = (seq: number, authorBot: bigint, on = true) =>
      change("post_react", seq, "", {
        author: "owner",
        authorBot,
        emoji: "🧑🏽‍❤️‍💋‍🧑🏻",
        on,
      });
    const now = shown(
      post,
      react(2, 0n),
      react(3, 7n),
      react(4, 8n),
      react(5, 7n, false),
    );
    expect(now?.post?.reactions).toMatchObject([
      { emoji: "🧑🏽‍❤️‍💋‍🧑🏻", by: ["owner", "owner:8"] },
    ]);
  });

  it("does not reorder actors for a duplicate add", () => {
    const post = event("post", 1, "Hi");
    const react = (seq: number, author: string) =>
      change("post_react", seq, "", { author, emoji: "👍", on: true });
    expect(
      shown(post, react(2, "a"), react(3, "b"), react(4, "a"))?.post?.reactions,
    ).toMatchObject([{ emoji: "👍", by: ["a", "b"] }]);
  });

  it("keeps nothing of a deleted post, whatever comes after", () => {
    const post = event("post", 1, "Secret", { quote: "p0" });
    const now = shown(
      post,
      change("post_edit", 2, "Secret too"),
      change("post_delete", 3, ""),
      change("post_edit", 4, "Back"),
    );
    expect(now).toMatchObject({
      text: "",
      imageCount: 0,
      post: { deleted: true, quote: "", reactions: [] },
    });
  });

  it("changes all entries of one message to several bots", () => {
    const first = event("post", 1, "Ready?", { batch: "both" });
    const second = event("post", 2, "Ready?", { batch: "both" });
    const edit = change("post_edit", 3, "Set?");
    expect(
      withChanges([first, second], new Map([["p1", [edit]]])).map(
        ({ text }) => text,
      ),
    ).toEqual(["Set?", "Set?"]);
  });
});
