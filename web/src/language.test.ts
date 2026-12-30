import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

import type { EngineStatus } from "./features/connection";
import { setLocale } from "./i18n";
import { useEngineLanguage } from "./language";

afterEach(async () => {
  await act(() => setLocale("en"));
  localStorage.clear();
  vi.unstubAllGlobals();
});

it("tells the engine the language on each connection and change, only online", async () => {
  // An engine from before the language refuses it.
  const fetch = vi.fn<(path: string, init: RequestInit) => Promise<Response>>(
    () => Promise.resolve(new Response(`{"error":"invalid"}`, { status: 400 })),
  );
  vi.stubGlobal("fetch", fetch);
  const sent = () =>
    fetch.mock.calls.map(([path, { method, body }]) => [method, path, body]);
  const told = (language: string) => [
    "POST",
    "/api/inbox/alerts",
    JSON.stringify({ language }),
  ];
  const { rerender } = renderHook(useEngineLanguage, {
    initialProps: { status: "connecting" as EngineStatus, key: "test key" },
  });
  expect(sent()).toEqual([]);

  rerender({ status: "online", key: "test key" });
  rerender({ status: "online", key: "test key" });
  expect(sent()).toEqual([told("en")]);

  await act(() => setLocale("ko"));
  expect(sent()).toEqual([told("en"), told("ko")]);

  rerender({ status: "offline", key: "test key" });
  await act(() => setLocale("en"));
  expect(sent()).toHaveLength(2);

  rerender({ status: "online", key: "test key" });
  expect(sent()).toEqual([told("en"), told("ko"), told("en")]);
});
