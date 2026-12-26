import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import * as api from "./api";
import { MemoryMap } from "./MemoryMap";

function memory(id: number, title: string, links: number[]): api.Entry {
  return {
    id,
    title,
    links,
    summary: "",
    snippet: "",
    tags: ["개발"],
    updated_at: "2026-12-26T04:00:00Z",
    status: "active",
    role: null,
    version: 1,
    enabled: false,
  };
}

afterEach(() => {
  vi.restoreAllMocks();
});

it("follows explicit links, not similar names or a shared topic, and opens the new center", async () => {
  const user = userEvent.setup();
  const open = vi.fn();
  render(
    <MemoryMap
      engineKey=""
      botId={1}
      online
      searching={false}
      onOpen={open}
      items={[
        memory(1, "계정", [2]),
        memory(2, "계정 설정", [1, 3]),
        memory(3, "계정 공유", [2]),
      ]}
    />,
  );
  expect(
    screen.queryByRole("button", { name: "Explore 계정 공유" }),
  ).toBeNull();
  await user.click(screen.getByRole("button", { name: "Explore 계정 설정" }));
  expect(
    screen.getByRole("button", { name: "Explore 계정 공유" }),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Open 계정 설정" }));
  expect(open).toHaveBeenCalledWith(2);
});

it("reaches a paged neighbor outside the search results and can follow its link back", async () => {
  const user = userEvent.setup();
  const targets = [2, 3, 4, 5, 6].map((id) =>
    memory(id, `Note ${String(id)}`, [1]),
  );
  vi.spyOn(api, "listEntries").mockImplementation(
    (_key, _bot, _section, q, offset, limit, linkedTo) =>
      Promise.resolve(
        q === "" && linkedTo === 1
          ? {
              items: targets.slice(offset, offset + limit),
              total: targets.length,
            }
          : { items: [], total: 0 },
      ),
  );
  render(
    <MemoryMap
      engineKey=""
      botId={1}
      online
      searching
      onOpen={vi.fn()}
      items={[
        memory(
          1,
          "계정",
          targets.map((item) => item.id),
        ),
      ]}
    />,
  );
  await screen.findByRole("button", { name: "Explore Note 2" });
  await user.click(screen.getByRole("button", { name: "Next links" }));
  await user.click(
    await screen.findByRole("button", { name: "Explore Note 6" }),
  );
  expect(screen.getByRole("button", { name: "Explore 계정" })).toBeVisible();
});
