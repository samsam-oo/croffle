import { afterEach, beforeEach, expect, it, vi } from "vitest";

import type { RoomSignal } from "../connection";
import { LiveRooms, SILENT_MS, TYPING_MS } from "./live";

const ROOM = "room";

const part = (at: number, text: string): RoomSignal => ({
  kind: "part",
  room: ROOM,
  question: "asked",
  author: "kai",
  bot: 1,
  at,
  text,
});
const typing: RoomSignal = { kind: "typing", room: ROOM, author: "kai" };

let live: LiveRooms;
const texts = () => live.of(ROOM).answers.map(({ text }) => text);

beforeEach(() => {
  vi.useFakeTimers();
  live = new LiveRooms();
});
afterEach(() => {
  vi.useRealTimers();
});

it("shows who types until they stop for a while or post", () => {
  live.hear(typing);
  vi.advanceTimersByTime(TYPING_MS - 1);
  live.hear(typing);
  vi.advanceTimersByTime(TYPING_MS - 1);
  expect(live.of(ROOM).typing).toEqual(["kai"]);
  vi.advanceTimersByTime(1);
  expect(live.of(ROOM).typing).toEqual([]);

  live.hear(typing);
  live.posted(ROOM, "kai");
  expect(live.of(ROOM).typing).toEqual([]);
});

it("joins the parts of an answer by their place in bytes", () => {
  live.hear(part(0, ""));
  expect(texts()).toEqual([null]);
  live.hear(part(0, "네, "));
  live.hear(part(5, "noon"));
  expect(texts()).toEqual(["네, noon"]);
});

it("goes back to answering once a part is missing, until it starts over", () => {
  live.hear(part(0, "At "));
  live.hear(part(9, "then"));
  expect(texts()).toEqual([null]);
  live.hear(part(13, " or later"));
  expect(texts()).toEqual([null]);
  live.hear(part(0, "At noon"));
  expect(texts()).toEqual(["At noon"]);
});

it("lets go of an answer that ends, is posted, or falls silent", () => {
  live.hear(part(0, "At "));
  live.hear({
    kind: "gone",
    room: ROOM,
    question: "asked",
    author: "kai",
    bot: 1,
  });
  expect(texts()).toEqual([]);

  live.hear(part(0, "At "));
  live.posted(ROOM, "kai", "asked");
  expect(texts()).toEqual([]);

  live.hear(part(0, "At "));
  vi.advanceTimersByTime(SILENT_MS);
  expect(texts()).toEqual([]);
});

it("keeps only how far people read when signals may be missing", () => {
  live.hear({ kind: "read", room: ROOM, author: "kai", seq: 4 });
  live.hear({ kind: "read", room: ROOM, author: "kai", seq: 2 });
  live.hear(typing);
  live.hear(part(0, "At "));
  live.hear(null);
  expect(live.of(ROOM)).toEqual({
    typing: [],
    answers: [],
    reads: new Map([["kai", 4]]),
  });
});
