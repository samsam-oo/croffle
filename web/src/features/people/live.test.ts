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

it("keeps the steps of an answer with its text, each as it stands now", () => {
  const work = (call: number, tool: string, status: "running" | "ok") =>
    ({
      kind: "work",
      room: ROOM,
      question: "asked",
      author: "kai",
      bot: 1,
      call,
      tool,
      status,
    }) as const;
  const steps = () => live.of(ROOM).answers[0]?.steps;
  live.hear(work(1, "/doc", "running"));
  live.hear(work(2, "/web", "running"));
  live.hear(work(1, "/doc", "ok"));
  live.hear(part(0, "At noon"));
  expect(steps()).toEqual([
    { call: 1, tool: "/doc", status: "ok" },
    { call: 2, tool: "/web", status: "running" },
  ]);
  live.hear(work(2, "/web", "ok"));
  expect(texts()).toEqual(["At noon"]);
  expect(steps()).toHaveLength(2);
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
