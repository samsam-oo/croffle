import {
  act,
  createEvent,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";

import { PNG } from "../../../test/socket";
import { RequestError } from "../../connection/http";
import { AskCard } from "./AskCard";
import { AskSummary } from "./AskSummary";
import { parseResolved } from "./resolved";
import { SubmitError } from "./SubmitError";
import type { Question, Submission } from "./types";

const REQUEST_ID = "0a".repeat(16);
const router: Question = {
  id: "router",
  type: "photo",
  title: "Show the router",
};
const screenshot: Question = {
  id: "screen",
  type: "photo",
  title: "Show the screen",
  required: false,
};

/** The last byte of each photo uploaded, in order; one named here fails. */
let uploaded: number[] = [];
let failing: number | null = null;
let release: Promise<void> = Promise.resolve();

const idOf = (last: number, turn: number) =>
  `${String(turn)}${String(last)}`.padStart(32, "0");

beforeEach(() => {
  uploaded = [];
  failing = null;
  release = Promise.resolve();
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
    expect(path).toBe("/api/chat/images");
    const bytes = new Uint8Array(await (init.body as Blob).arrayBuffer());
    const last = bytes.at(-1) ?? 0;
    uploaded.push(last);
    await release;
    return last === failing
      ? Response.json({ error: "unavailable" }, { status: 503 })
      : Response.json({ id: idOf(last, uploaded.length) });
  });
});

const photo = (last: number, size = PNG.length + 1) => {
  const bytes = new Uint8Array(size);
  bytes.set(PNG);
  bytes[size - 1] = last;
  return new File([bytes], "photo.png", { type: "image/png" });
};

function ask(...questions: Question[]) {
  const onSubmit = vi.fn<(submission: Submission) => Promise<void>>(() =>
    Promise.resolve(),
  );
  render(
    <AskCard
      request={{
        request_id: REQUEST_ID,
        session_id: "10",
        bot_id: "1",
        turn: "20",
        expires_at_ms: null,
        prompt: { title: "The internet drops", questions },
      }}
      botName="Scout"
      deviceKey="test-key"
      onSubmit={onSubmit}
      onOpenBrowser={vi.fn()}
    />,
  );
  return { onSubmit, user: userEvent.setup() };
}

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const photos = () => screen.queryAllByRole("button", { name: /^Open photo/u });

async function choose(title: string, files: readonly File[]) {
  const before = photos().length;
  fireEvent.change(screen.getByLabelText(title, { selector: "input" }), {
    target: { files },
  });
  await waitFor(() => {
    expect(photos()).toHaveLength(before + files.length);
  });
}

it("uploads the photos only with the answer, and names them by question", async () => {
  const { onSubmit, user } = ask(router, screenshot);
  await choose(router.title, [photo(1), photo(2)]);
  await choose(screenshot.title, [photo(3)]);
  expect(uploaded).toEqual([]);

  const [first] = screen.getAllByRole("button", { name: "Remove photo 1" });
  if (first === undefined) throw new Error("No way to remove it");
  await user.click(first);
  await user.click(button("Send answers"));
  await waitFor(() => {
    expect(onSubmit).toHaveBeenCalledExactlyOnceWith({
      request_id: REQUEST_ID,
      status: "answered",
      answers: {
        router: { state: "answered", image_ids: [idOf(2, 1)] },
        screen: { state: "answered", image_ids: [idOf(3, 2)] },
      },
    });
  });
});

it("asks for a photo, and sends an optional question without one as skipped", async () => {
  const { onSubmit, user } = ask(router, screenshot);
  await user.click(button("Send answers"));
  expect(screen.getByRole("alert")).toHaveTextContent("Add a photo.");
  expect(onSubmit).not.toHaveBeenCalled();
  await choose(router.title, [photo(1)]);
  await user.click(button("Send answers"));
  await waitFor(() => {
    expect(onSubmit).toHaveBeenCalledOnce();
  });
  expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({
    answers: { screen: { state: "skipped" } },
  });
});

it("keeps every photo when one fails, and goes on from that one", async () => {
  const { onSubmit, user } = ask(router);
  await choose(router.title, [photo(1), photo(2), photo(3)]);
  failing = 2;
  await user.click(button("Send answer"));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "1 photo was not uploaded. Remove it or send again.",
  );
  expect(screen.getByText("Failed")).toBeVisible();
  expect(onSubmit).not.toHaveBeenCalled();
  expect(photos()).toHaveLength(3);

  failing = null;
  await user.click(button("Send again"));
  await waitFor(() => {
    expect(onSubmit).toHaveBeenCalledOnce();
  });
  // The first one is not uploaded twice.
  expect(uploaded).toEqual([1, 2, 2, 3]);
  expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({
    answers: {
      router: { image_ids: [idOf(1, 1), idOf(2, 3), idOf(3, 4)] },
    },
  });
});

it("says how far it is, and takes no change meanwhile", async () => {
  let go: () => void = () => undefined;
  release = new Promise((resolve) => {
    go = resolve;
  });
  const { user } = ask(router);
  await choose(router.title, [photo(1), photo(2)]);
  await user.click(button("Send answer"));
  expect(await screen.findByRole("status")).toHaveTextContent(
    "Uploading photo 1 of 2…",
  );
  expect(screen.getByText("Waiting")).toBeVisible();
  expect(button("Sending…")).toBeDisabled();
  expect(button("Remove photo 1")).toBeDisabled();
  go();
  expect(await screen.findByText("Answer sent")).toBeVisible();
});

it("uploads again what the engine no longer has", async () => {
  const { onSubmit, user } = ask(router);
  onSubmit.mockRejectedValueOnce(
    new SubmitError("chatAsking.send.photosGone", {
      cause: new RequestError(400, "invalid_upload"),
    }),
  );
  await choose(router.title, [photo(1)]);
  await user.click(button("Send answer"));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    /can no longer be used/u,
  );
  await user.click(button("Send answer"));
  await waitFor(() => {
    expect(onSubmit).toHaveBeenCalledTimes(2);
  });
  expect(uploaded).toEqual([1, 1]);
});

it("keeps the uploads for a retry when only the reply was lost", async () => {
  const { onSubmit, user } = ask(router);
  onSubmit.mockRejectedValueOnce(new SubmitError("chatAsking.send.failed"));
  await choose(router.title, [photo(1)]);
  await user.click(button("Send answer"));
  await screen.findByRole("alert");
  await user.click(button("Send answer"));
  await waitFor(() => {
    expect(onSubmit).toHaveBeenCalledTimes(2);
  });
  expect(uploaded).toEqual([1]);
  expect(onSubmit.mock.calls[1]).toEqual(onSubmit.mock.calls[0]);
});

it("shares six photos and 8 MB between its questions, and takes only pictures", async () => {
  ask(router, screenshot);
  await choose(
    router.title,
    [1, 2, 3, 4].map((last) => photo(last)),
  );
  fireEvent.change(
    screen.getByLabelText(screenshot.title, { selector: "input" }),
    { target: { files: [new File(["a"], "a.txt"), photo(5)] } },
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(/image/iu);
  expect(photos()).toHaveLength(5);
  fireEvent.change(
    screen.getByLabelText(screenshot.title, { selector: "input" }),
    { target: { files: [photo(6), photo(7)] } },
  );
  await waitFor(() => {
    expect(screen.getByRole("alert")).toHaveTextContent(/Some were left out/u);
  });
  expect(photos()).toHaveLength(6);
  expect(screen.queryByRole("button", { name: "Add photo" })).toBeNull();
});

it("takes photos pasted on the card or dropped on the question", async () => {
  ask(router);
  const card = screen.getByRole("article");
  const paste = createEvent.paste(card, {
    clipboardData: { types: ["Files"], files: [photo(1)] },
  });
  fireEvent(card, paste);
  // Nor does the message field get it.
  expect(paste.defaultPrevented).toBe(true);
  await waitFor(() => {
    expect(photos()).toHaveLength(1);
  });
  const transfer = { types: ["Files"], files: [photo(2)], dropEffect: "none" };
  const list = screen.getByRole("list", { name: router.title });
  fireEvent.dragOver(list, { dataTransfer: transfer });
  expect(screen.getByText("Drop to attach")).toBeVisible();
  fireEvent.drop(list, { dataTransfer: transfer });
  await waitFor(() => {
    expect(photos()).toHaveLength(2);
  });
});

it("keeps small photos below a question answered with them", async () => {
  const asked: string[] = [];
  vi.stubGlobal("fetch", (path: string) => {
    asked.push(path);
    return Promise.resolve(
      new Response(new Uint8Array(PNG), {
        headers: { "Content-Type": "image/png" },
      }),
    );
  });
  const resolved = parseResolved(
    JSON.stringify({
      request_id: REQUEST_ID,
      status: "answered",
      title: "The internet drops",
      summary: "Show the router: 2 photos",
      image_count: 2,
    }),
  );
  if (resolved === null) throw new Error("Not read");
  await act(async () => {
    render(
      <AskSummary
        resolved={resolved}
        cursor={77n}
        engine={{ key: "test-key" }}
        actor="You"
      />,
    );
    await Promise.resolve();
  });
  expect(screen.getByText("2 photos")).toBeVisible();
  expect(
    await screen.findAllByRole("button", { name: /^Open image/u }),
  ).toHaveLength(2);
  expect(asked).toEqual(["/api/chat/images/77/0", "/api/chat/images/77/1"]);
});
