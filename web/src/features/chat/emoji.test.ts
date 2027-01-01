import { expect, it } from "vitest";

import { isReactionEmoji } from "../connection/chatReactions";
import { emojiByGroup, searchEmoji } from "./emoji";

const found = (query: string) => searchEmoji(query).map(({ emoji }) => emoji);

it("finds emoji in Korean and in English", () => {
  expect(found("하트")).toContain("❤️");
  expect(found("red heart")[0]).toBe("❤️");
  expect(found("좋아요")).toContain("👍");
  expect(found("KOREA")).toContain("🇰🇷");
  expect(found("대한민국")).toContain("🇰🇷");
  expect(found("no such emoji")).toEqual([]);
});

it("finds a word while its last syllable is still being typed", () => {
  // "핱" on the way to "하트", and the lone consonants a phone shows.
  expect(found("핱")).toContain("❤️");
  expect(found("ㅎㅏㅌ")).toContain("❤️");
});

it("finds an emoji by itself, in any skin tone", () => {
  expect(found("👍🏽")).toEqual(["👍"]);
});

it("has nothing that the engine refuses for its length, tones included", () => {
  const all = [...emojiByGroup().values()].flat();
  expect(all.length).toBeGreaterThan(1_800);
  expect(
    all
      .flatMap(({ emoji, tones }) => [emoji, ...tones])
      .filter((emoji) => !isReactionEmoji(emoji)),
  ).toEqual([]);
});
