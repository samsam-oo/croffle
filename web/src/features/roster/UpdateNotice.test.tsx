import { act, fireEvent, render, screen } from "@testing-library/react";
import { StrictMode } from "react";
import { describe, expect, it, onTestFinished, vi } from "vitest";

import { attachmentsOf } from "../chat/attachments";
import { RoomDrafts } from "../people/drafts";
import { unsentOf, UnsentTexts } from "../shell/unsent";
import { UpdateNotice } from "./UpdateNotice";

/** The document of the client built as `build`, as the engine serves it. */
function page(build: string) {
  return `<!doctype html><html><head>
    <script type="module" src="/assets/index-${build}.js"></script>
    <link rel="stylesheet" href="/assets/index-${build}.css">
    <script src="/assets/first-same.js"></script>
    </head><body><div id="root"></div></body></html>`;
}

const DEV_PAGE = `<!doctype html><html><head>
  <script type="module" src="/@vite/client"></script>
  <script type="module" src="/src/boot.ts"></script></head></html>`;

function html(body: string, init: ResponseInit = {}) {
  return new Response(body, {
    headers: { "Content-Type": "text/html; charset=utf-8" },
    ...init,
  });
}

/** Makes `source` the document this page was loaded as. */
function runningAs(source: string) {
  const { head } = new DOMParser().parseFromString(source, "text/html");
  const added = Array.from(head.children);
  document.head.append(...added);
  onTestFinished(() => {
    for (const element of added) element.remove();
  });
}

/** The notice on a page that runs client `a`, with the engine connected. */
function open(running = page("a")) {
  runningAs(running);
  const answer = vi.fn<typeof fetch>();
  vi.stubGlobal("fetch", answer);
  const notice = (online: boolean) => (
    <StrictMode>
      <UpdateNotice online={online} sending={false} />
    </StrictMode>
  );
  const { rerender } = render(notice(false));
  const connect = async (online: boolean) => {
    await act(async () => {
      rerender(notice(online));
      // The answer, its text and what they lead to.
      await new Promise((resolve) => setTimeout(resolve));
    });
  };
  return {
    answer,
    connect,
    /** Drops the connection and gets it back from an engine with `reply`. */
    reconnect: async (reply: Response) => {
      answer.mockResolvedValueOnce(reply);
      await connect(false);
      await connect(true);
    },
  };
}

const text = () => screen.queryByText("Croffle was updated");

describe("UpdateNotice", () => {
  it("looks for a newer client on reconnecting, not on the first connect", async () => {
    const { answer, connect, reconnect } = open();
    await connect(true);
    expect(answer).not.toHaveBeenCalled();

    await reconnect(html(page("a")));
    expect(answer).toHaveBeenCalledOnce();
    expect(answer.mock.calls[0]?.[0]).toBe("/");
    expect(answer.mock.calls[0]?.[1]).toMatchObject({ cache: "no-store" });
    expect(text()).toBeNull();

    await reconnect(html(page("b")));
    expect(text()).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Croffle was updated");
    expect(screen.getByRole("button", { name: "Reload" })).toBeEnabled();
  });

  it("takes files the page loaded later for no update", async () => {
    const { connect, reconnect } = open();
    await connect(true);
    runningAs('<link rel="stylesheet" href="/assets/ImageViewer-a.css">');

    await reconnect(html(page("a")));
    expect(text()).toBeNull();
  });

  it.each([
    ["a refusal", () => html(page("b"), { status: 503 })],
    ["another type", () => Response.json({ error: "not_found" })],
    ["the dev server", () => html(DEV_PAGE)],
  ])("ignores %s", async (_name, reply) => {
    const { connect, reconnect } = open();
    await connect(true);
    await reconnect(reply());
    expect(text()).toBeNull();
  });

  it("ignores an engine that does not answer, and looks again next time", async () => {
    const { answer, connect, reconnect } = open();
    await connect(true);
    answer.mockRejectedValueOnce(new TypeError("offline"));
    await connect(false);
    await connect(true);
    expect(answer).toHaveBeenCalledOnce();
    expect(text()).toBeNull();

    await reconnect(html(page("b")));
    expect(text()).toBeInTheDocument();
  });

  it("does not look on a page of the dev server", async () => {
    const { answer, connect } = open(DEV_PAGE);
    await connect(true);
    await connect(false);
    await connect(true);
    expect(answer).not.toHaveBeenCalled();
  });

  it("stops a check the connection broke, whose answer is outdated", async () => {
    const { answer, connect, reconnect } = open();
    await connect(true);
    let late: (reply: Response) => void = () => undefined;
    answer.mockReturnValueOnce(
      new Promise((resolve) => {
        late = resolve;
      }),
    );
    await connect(false);
    await connect(true);
    await reconnect(html(page("a")));
    expect(answer.mock.calls[0]?.[1]?.signal?.aborted).toBe(true);

    late(html(page("b")));
    await connect(true);
    expect(text()).toBeNull();
  });

  it("stays dismissed until a still newer client is served", async () => {
    const { connect, reconnect } = open();
    await connect(true);
    await reconnect(html(page("b")));
    fireEvent.click(screen.getByRole("button", { name: "Dismiss update" }));
    expect(text()).toBeNull();

    await reconnect(html(page("b")));
    expect(text()).toBeNull();
    await reconnect(html(page("c")));
    expect(text()).toBeInTheDocument();
  });

  it("offers the reload to a page the updated engine no longer understands", async () => {
    runningAs(page("a"));
    const answer = vi.fn<typeof fetch>();
    vi.stubGlobal("fetch", answer);
    const notice = (mismatches: number) => (
      <UpdateNotice online={false} mismatches={mismatches} sending={false} />
    );
    const { rerender } = render(notice(0));
    const fail = async (mismatches: number, reply: Response) => {
      answer.mockResolvedValueOnce(reply);
      await act(async () => {
        rerender(notice(mismatches));
        await new Promise((resolve) => setTimeout(resolve));
      });
    };
    expect(answer).not.toHaveBeenCalled();
    await fail(1, html("", { status: 503 }));
    expect(text()).toBeNull();
    await fail(2, html(page("b")));
    expect(text()).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Reload" })).toBeEnabled();
  });

  it("does not offer a reload while the engine is away", async () => {
    const { connect, reconnect } = open();
    await connect(true);
    await reconnect(html(page("b")));
    await connect(false);
    expect(text()).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Reload" })).toBeDisabled();
  });
});

describe("unsentOf", () => {
  it("tells of drafts in chats, their images and drafts in shared rooms", async () => {
    const texts = new UnsentTexts();
    const rooms = new RoomDrafts();
    const unsent = unsentOf(texts, rooms);
    const told = vi.fn();
    const stop = unsent.subscribe(told);
    expect(unsent.any()).toBe(false);

    texts.set(11n, "Hello");
    expect(told).toHaveBeenCalledOnce();
    expect(unsent.any()).toBe(true);
    texts.delete(11n);
    expect(unsent.any()).toBe(false);

    rooms.set("room", { text: "Hi", bots: undefined });
    expect(unsent.any()).toBe(true);
    rooms.set("room", { text: "", bots: undefined });
    expect(unsent.any()).toBe(false);

    // Being read, while its chat's field may be gone already.
    const attachments = attachmentsOf(texts);
    const adding = attachments.add(11n, [new File(["x"], "x.txt")], true);
    expect(unsent.any()).toBe(true);
    await adding;
    expect(unsent.any()).toBe(true);
    attachments.clear(11n);
    expect(unsent.any()).toBe(false);

    stop();
    told.mockClear();
    texts.set(12n, "Later");
    expect(told).not.toHaveBeenCalled();
  });
});
