import { create } from "@bufbuild/protobuf";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { EventSchema } from "../../generated/croffle/v1/envelope_pb";
import type { ChatEvent } from "../connection";
import { JobLogs } from "./JobLogs";
import type { JobState } from "./jobs";
import { JobStrip } from "./JobStrip";
import { JobStore } from "./store";
import { POLL_MS } from "./useJobLog";
import { JobsContext } from "./useJobs";

const NOW = 1_767_000_000_000;
let events: readonly ChatEvent[] = [];

function tell(
  store: JobStore,
  id: number,
  state: JobState,
  { name = "Links", started = NOW - 60_000, ended = NOW - 5000 } = {},
) {
  events = [
    ...events,
    create(EventSchema, {
      cursor: BigInt(events.length + 1),
      kind: "job_state",
      sessionId: 10n,
      botId: 1n,
      text: JSON.stringify({ id, state, name, started, ended }),
    }),
  ];
  act(() => {
    store.take(events, 0);
  });
}

function show(store: JobStore) {
  return render(
    <JobsContext value={store}>
      <JobLogs visible>
        <JobStrip sessionId={10n} bot="Scout" nameOf={() => "Scout"} visible />
      </JobLogs>
    </JobsContext>,
  );
}

const job = (state: JobState) => ({
  id: 1,
  session_id: 10,
  bot_id: 1,
  state,
  name: "Links",
  started_at_ms: NOW - 60_000,
  ended_at_ms: state === "running" || state === "stopping" ? null : NOW,
});
const log = (state: JobState, more: object = {}) => ({
  job: job(state),
  command: "make links",
  output: "",
  cut: false,
  withheld: false,
  online: true,
  ...more,
});

let answers: () => Response = () => Response.json(log("running"));
const fetched = vi.fn(() => Promise.resolve(answers()));
const wait = (ms: number) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
const strip = () => screen.queryByRole("region", { name: "Background tasks" });
const press = (name: string) => {
  fireEvent.click(screen.getByRole("button", { name }));
  return wait(0);
};

beforeEach(() => {
  vi.useFakeTimers({ now: NOW });
  events = [];
  fetched.mockClear();
  answers = () => Response.json(log("running"));
  vi.stubGlobal("fetch", fetched);
});

afterEach(() => {
  vi.useRealTimers();
});

describe("the strip", () => {
  it("lists what runs with what ended since, and goes with the last", async () => {
    const store = new JobStore("key");
    tell(store, 1, "running");
    tell(store, 2, "running", { name: "Images", started: NOW - 3000 });
    tell(store, 3, "succeeded", { name: "Texts", started: NOW - 43_000 });
    tell(store, 4, "failed", { name: "Old", ended: NOW - 90_000 });
    show(store);
    expect(strip()).toHaveTextContent("2 background tasks running1m 00s");
    await press("2 background tasks running");
    expect(
      screen.getAllByRole("listitem").map((row) => row.textContent),
    ).toEqual([
      "Links1m 00sView logStopConfirm",
      "Images3sView logStopConfirm",
      "TextsDone · 38sView logStopConfirm",
    ]);
    await wait(1000);
    expect(strip()).toHaveTextContent("1m 01s");
    tell(store, 1, "succeeded");
    tell(store, 2, "stopped");
    expect(strip()).toBeNull();
    // The next one finds it closed.
    tell(store, 5, "running");
    expect(screen.queryByRole("listitem")).toBeNull();
  });

  it("stops once after asking, and tells a failure in the row", async () => {
    const store = new JobStore("key");
    tell(store, 1, "running");
    show(store);
    await press("1 background task running");
    answers = () => Response.json({ error: "unavailable" }, { status: 503 });
    await press("Stop: Links");
    expect(fetched).not.toHaveBeenCalled();
    await wait(300);
    await press("Confirm: Stop: Links");
    const row = screen.getByRole("listitem");
    expect(within(row).getByRole("alert")).toHaveTextContent(
      "Could not stop it. Try again.",
    );
    answers = () => Response.json(job("stopping"));
    await press("Stop: Links");
    await wait(300);
    await press("Confirm: Stop: Links");
    expect(screen.queryByRole("alert")).toBeNull();
    const button = screen.getByRole("button", { name: "Stopping: Links" });
    expect(button).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(button);
    expect(fetched).toHaveBeenCalledTimes(2);
  });
});

describe("the log", () => {
  const dialog = () => screen.getByRole("dialog", { name: "Links" });

  async function open(store: JobStore) {
    tell(store, 1, "running");
    show(store);
    await press("1 background task running");
    await press("View log: Links");
  }

  it("goes on while it runs in sight, and stays when the strip goes", async () => {
    const store = new JobStore("key");
    let output = "one";
    answers = () => Response.json(log("running", { output, cut: true }));
    await open(store);
    expect(dialog()).toHaveTextContent("make links");
    expect(dialog()).toHaveTextContent("Older output is left out.");
    output = "one\ntwo";
    await wait(POLL_MS);
    expect(
      within(dialog()).getByRole("region", { name: "Output" }),
    ).toHaveTextContent("one two");
    const visibility = vi
      .spyOn(document, "visibilityState", "get")
      .mockReturnValue("hidden");
    await wait(POLL_MS);
    const before = fetched.mock.calls.length;
    await wait(10 * POLL_MS);
    expect(fetched).toHaveBeenCalledTimes(before);
    visibility.mockReturnValue("visible");
    fireEvent(document, new Event("visibilitychange"));
    await wait(0);
    expect(fetched).toHaveBeenCalledTimes(before + 1);
    // Its end is asked for at once, and then nothing more.
    output = "all done";
    answers = () => Response.json(log("succeeded", { output }));
    tell(store, 1, "succeeded");
    await wait(0);
    expect(strip()).toBeNull();
    expect(dialog()).toHaveTextContent("all done");
    expect(within(dialog()).queryByRole("button", { name: /Stop/ })).toBeNull();
    const last = fetched.mock.calls.length;
    await wait(10 * POLL_MS);
    expect(fetched).toHaveBeenCalledTimes(last);
  });

  it.each([
    ["No output yet.", log("running")],
    ["It wrote no output.", log("succeeded")],
    [
      /looks like it has a password/u,
      log("running", { output: null, withheld: true }),
    ],
    [/is offline/u, log("running", { output: null, online: false })],
    ["The log is no longer available.", log("failed", { output: null })],
  ])("says %s", async (text, answer) => {
    answers = () => Response.json(answer);
    await open(new JobStore("key"));
    expect(within(dialog()).getByText(text)).toBeVisible();
  });

  it("keeps what it has when an update fails, and can try again", async () => {
    answers = () => Response.json({ error: "unavailable" }, { status: 503 });
    await open(new JobStore("key"));
    expect(dialog()).toHaveTextContent("Could not load the log.");
    answers = () => Response.json(log("running", { output: "one" }));
    await press("Try again");
    expect(dialog()).toHaveTextContent("one");
    expect(within(dialog()).queryByRole("alert")).toBeNull();
    answers = () => Response.json({ error: "unavailable" }, { status: 503 });
    await wait(POLL_MS);
    expect(dialog()).toHaveTextContent("one");
    expect(dialog()).toHaveTextContent("Could not update the log.");
  });
});
