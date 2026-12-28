import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { approveRequest, PasskeyError } from "./Passkey";
import { PasskeySettings } from "./PasskeySettings";

it("does not treat a malformed or refused passkey challenge as permission to skip verification", async () => {
  const fetch = vi
    .fn<() => Promise<Response>>()
    .mockResolvedValueOnce(Response.json({ required: false }))
    .mockResolvedValueOnce(Response.json({ required: null }))
    .mockResolvedValueOnce(
      Response.json({ error: "private diagnostic" }, { status: 403 }),
    );
  vi.stubGlobal("fetch", fetch);
  const approve = () =>
    approveRequest(
      "paired",
      { op: "approve", id: "request", origin: "https://accounts.example" },
      new AbortController().signal,
    );
  await expect(approve()).resolves.toBeUndefined();
  await expect(approve()).rejects.toBeInstanceOf(PasskeyError);
  await expect(approve()).rejects.toEqual(new PasskeyError());
});

it("does not offer to replace or remove a passkey from a different croffle address", async () => {
  vi.stubGlobal("fetch", () =>
    Promise.resolve(Response.json({ origin: "https://vault.example:8443" })),
  );
  render(<PasskeySettings engineKey="paired" />);
  expect(await screen.findByText("Passkey required")).toBeVisible();
  expect(screen.getByText(/https:\/\/vault\.example:8443/)).toBeVisible();
  expect(screen.queryByRole("button", { name: /passkey/i })).toBeNull();
});
