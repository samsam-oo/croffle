import { act, fireEvent, render, screen, within } from "@testing-library/react";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from "vitest";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import type { Bot, ChatTree, Engine } from "../connection";
import { changed } from "../connection/changes";
import { JobLogs } from "../jobs/JobLogs";
import { JobsProvider } from "../jobs/JobsProvider";
import { ScreenPanel } from "../screen/ScreenPanel";
import { PACE_MS } from "./store";
import { WorkChips } from "./WorkChips";
import { WorkProvider } from "./WorkProvider";

const NOW = 1_767_000_000_000;
const KEY = "key";
const CHAT = 10;
const bot: Bot = { id: 1, name: "Scout", sessionId: 10n };

interface Served {
  readonly id: number;
  readonly title: string;
  readonly state: string;
  readonly chats?: readonly number[];
  readonly pending?: { id: number; kind: string; text: string } | null;
  readonly steps?: readonly object[];
  readonly more?: boolean;
  readonly files?: readonly object[];
  readonly changed?: object;
  readonly result?: string | null;
  /** How long ago it began, and how long it took. */
  readonly age?: number;
  readonly ended?: number;
}

/** What the engine has; tests change it and say that there is news. */
let works: readonly Served[] = [];
let bodies: Readonly<Record<number, object>> = {};
/** Whether the engine is one that knows of this work. */
let coding = true;
let refuse: { status: number; code: string } | null = null;
let asked: { op: string; body: Record<string, unknown> }[] = [];

const OVER = ["done", "failed", "stopped"];
const summary = ({ id, title, state, chats = [CHAT], age, ended }: Served) => ({
  id,
  title,
  agent: "Claude Code",
  bot_id: 1,
  node: 2,
  node_name: "Studio",
  state,
  needs_user: state === "approval" || state === "question",
  created_at_ms: NOW - (age ?? 60_000),
  elapsed_ms: ended ?? 60_000,
  can_instruct: !OVER.includes(state) || state === "done",
  queued: 0,
  chat_id: chats[0],
  chats,
});

const step = (id: number, kind: string, text = "", more: object = {}) => ({
  id,
  kind,
  summary: text,
  file: null,
  added: null,
  removed: null,
  size: text.length,
  lines: null,
  cut: false,
  reason: null,
  ...more,
});

const file = (name: string, steps: readonly number[], added = 1) => ({
  file: `/home/shop/${name}`,
  added,
  removed: 0,
  edits: steps.length,
  steps,
});

function answer(op: string, body: Record<string, unknown>): object | null {
  if (op === "list") return { sessions: works.map(summary), more: false };
  const work = works.find(({ id }) => id === body["id"]);
  if (work === undefined) return null;
  const files = work.files ?? [];
  if (op === "body") return bodies[Number(body["step"])] ?? null;
  if (op !== "detail") return { ok: true };
  if (body["files"] !== undefined) return { files, more: false };
  return {
    session: {
      ...summary(work),
      folder: "shop",
      task: "Fix it",
      result: work.result ?? null,
      pending: work.pending ?? null,
      linked_chats: (work.chats ?? [CHAT]).map((id) => ({ id, title: "x" })),
    },
    steps: work.steps ?? [],
    more: work.more ?? false,
    changed: work.changed ?? { files: files.length, added: 0, removed: 0 },
    files: files.slice(0, 4),
  };
}

const fetched = (input: RequestInfo | URL, init?: RequestInit) => {
  const path = String(input instanceof Request ? input.url : input);
  if (path.startsWith("/api/jobs")) {
    return Promise.resolve(
      Response.json({ cursor: 1, jobs: [], ...(coding ? { acp: true } : {}) }),
    );
  }
  const op = path.replace("/api/acp/", "");
  const body = JSON.parse(
    typeof init?.body === "string" ? init.body : "{}",
  ) as Record<string, unknown>;
  asked.push({ op, body });
  if (refuse !== null && !["list", "detail", "body"].includes(op)) {
    return Promise.resolve(
      Response.json({ error: refuse.code }, { status: refuse.status }),
    );
  }
  const found = answer(op, body);
  return Promise.resolve(
    found === null
      ? Response.json({ error: "invalid" }, { status: 400 })
      : Response.json(found),
  );
};
const askedFor = (op: string) =>
  asked.filter((one) => one.op === op).map(({ body }) => body);

const wait = (ms = 0) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
/** The engine says that something changed, as often as it likes. */
const news = async () => {
  act(() => {
    changed(KEY, [RpcMethod.ACP_LIST, RpcMethod.ACP_DETAIL]);
  });
  await wait(PACE_MS);
};

const tree = {
  chats: [
    { id: 10, botId: 1, members: [], title: "Login" },
    { id: 20, botId: 1, members: [], title: "Payments" },
  ],
} as unknown as ChatTree;

const engine = (status: Engine["status"] = "online") =>
  ({
    key: KEY,
    status,
    bots: [bot],
    tree,
    events: [],
    nodes: [],
    defaultBrowser: false,
    deviceId: 1n,
    log: 0,
  }) as unknown as Engine;

const page = (status?: Engine["status"], chat = 10n) => (
  <JobsProvider engine={engine(status)}>
    <WorkProvider engine={engine(status)}>
      <JobLogs visible>
        <ScreenPanel
          engine={engine(status)}
          sessionId={chat}
          bot={bot}
          members={[]}
        />
        <WorkChips
          sessionId={chat}
          bot="Scout"
          nameOf={() => "Scout"}
          visible
        />
      </JobLogs>
    </WorkProvider>
  </JobsProvider>
);

/** Whether the screen is as wide as a computer's. */
function screenIs(wide: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: query.includes("min-width: 64rem") && wide,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  }));
}

async function show(wide = true) {
  screenIs(wide);
  const view = render(page());
  await wait();
  await wait();
  return view;
}

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const press = async (name: string | RegExp) => {
  fireEvent.click(button(name));
  await wait();
};
const chips = () =>
  within(screen.getByRole("region", { name: "Work" }))
    .getAllByRole("listitem")
    .map((chip) => chip.textContent);

const APPROVAL = {
  id: 7,
  kind: "approval",
  text: 'Bash {"command":"make deploy","description":"Ship it","timeout":5}',
};

beforeEach(() => {
  vi.useFakeTimers({ now: NOW });
  vi.stubGlobal("fetch", fetched);
  localStorage.clear();
  works = [];
  bodies = {};
  coding = true;
  refuse = null;
  asked = [];
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("with an engine from before it", () => {
  it("asks for nothing and shows nothing", async () => {
    coding = false;
    works = [{ id: 1, title: "Fix login", state: "running" }];
    const view = await show();
    expect(asked).toEqual([]);
    expect(screen.queryByRole("region", { name: "Work" })).toBeNull();
    // Once it is updated, the next connection finds the work.
    view.rerender(page("offline"));
    coding = true;
    view.rerender(page());
    await wait();
    await wait();
    expect(chips()).toEqual(["Fix login1m 00s", "See all"]);
  });
});

describe("the chips", () => {
  it("follow the work, and keep what ended until it was looked at", async () => {
    works = [
      { id: 2, title: "Deploy", state: "approval", pending: APPROVAL },
      { id: 1, title: "Fix login", state: "running" },
      { id: 3, title: "Elsewhere", state: "running", chats: [20] },
      { id: 4, title: "Long ago", state: "done", age: 3 * 86_400_000 },
    ];
    const view = await show();
    expect(chips()).toEqual([
      "DeployApproval needed",
      "Fix login1m 00s",
      "See all",
    ]);
    works = [{ id: 1, title: "Fix login", state: "done", result: "Fixed" }];
    await news();
    expect(chips()).toEqual(["Fix loginDone", "See all"]);
    await press(/^Fix login/u);
    expect(screen.getByText("Fixed")).toBeVisible();
    await press("Close screen");
    expect(screen.queryByRole("region", { name: "Work" })).toBeNull();
    // Also after the page is loaded again.
    view.unmount();
    await show();
    expect(screen.queryByRole("region", { name: "Work" })).toBeNull();
  });

  it("read the list at most once a second, and again after an outage", async () => {
    works = [{ id: 1, title: "Fix login", state: "running" }];
    const view = await show();
    expect(askedFor("list")).toHaveLength(1);
    for (let index = 0; index < 20; index += 1) {
      act(() => {
        changed(KEY, [RpcMethod.ACP_LIST]);
      });
      await wait(100);
    }
    expect(askedFor("list").length).toBeLessThanOrEqual(3);
    view.rerender(page("offline"));
    // What is known stays meanwhile.
    expect(chips()[0]).toContain("Fix login");
    works = [{ id: 1, title: "Fix login", state: "failed" }];
    view.rerender(page());
    await wait(PACE_MS);
    expect(chips()).toEqual(["Fix loginFailed", "See all"]);
  });
});

describe("on a phone", () => {
  const sheet = () => screen.getByRole("dialog");
  const whole = () => sheet().getAttribute("data-stop");

  it("decides only under the whole request, then shows the next or closes", async () => {
    works = [
      { id: 1, title: "Deploy", state: "approval", pending: APPROVAL },
      {
        id: 2,
        title: "Start",
        state: "approval",
        pending: { id: 9, kind: "start", text: "Claude Code · shop\nFix it" },
      },
    ];
    await show(false);
    expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
    await press(/^Deploy/u);
    expect(whole()).toBe("half");
    expect(sheet()).toHaveTextContent("make deploy timeout: 5");
    expect(sheet()).toHaveTextContent("Claude Code: Ship it");
    await press("Approve");
    expect(askedFor("decide")).toEqual([{ id: 1, request_id: 7, allow: true }]);
    expect(sheet()).toHaveTextContent("Claude Code · shop Fix it");
    await wait(300);
    await press("Deny");
    expect(askedFor("decide")[1]).toEqual({
      id: 2,
      request_id: 9,
      allow: false,
    });
    works = [];
    await news();
    await wait(1000);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("opens a long request at its first line, also in a sheet already open", async () => {
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(2000);
    onTestFinished(() => {
      vi.restoreAllMocks();
    });
    const command = `first\n${"echo ok\n".repeat(60)}`;
    const pending = {
      ...APPROVAL,
      text: `Bash ${JSON.stringify({ command })}`,
    };
    const top = () =>
      sheet().querySelector("article")?.closest(".overflow-y-auto")?.scrollTop;
    works = [{ id: 1, title: "Deploy", state: "approval", pending }];
    await show(false);
    await press(/^Deploy/u);
    expect(sheet()).toHaveTextContent("first");
    expect(top()).toBe(0);
    works = [{ id: 1, title: "Deploy", state: "running" }];
    await news();
    works = [
      {
        id: 1,
        title: "Deploy",
        state: "approval",
        pending: { ...pending, id: 8 },
      },
    ];
    await news();
    expect(top()).toBe(0);
  });

  it("takes a double press for one decision", async () => {
    works = [
      { id: 1, title: "Deploy", state: "approval", pending: APPROVAL },
      {
        id: 2,
        title: "Start",
        state: "approval",
        pending: { ...APPROVAL, id: 9 },
      },
    ];
    await show(false);
    await press(/^Deploy/u);
    await press("Approve");
    await press("Approve");
    expect(askedFor("decide")).toHaveLength(1);
    await wait(300);
    await press("Approve");
    expect(askedFor("decide")[1]).toMatchObject({ id: 2, request_id: 9 });
  });

  it("shows hidden characters in the task of a new session", async () => {
    const text = "Claude Code · shop\nFix it\u{E0072} ❤\u{FE0F}";
    works = [
      {
        id: 1,
        title: "Start",
        state: "approval",
        pending: { id: 9, kind: "start", text },
      },
    ];
    await show(false);
    await press(/^Start/u);
    expect(sheet()).toHaveTextContent("U+E0072");
    expect(sheet()).not.toHaveTextContent("U+FE0F");
    expect(sheet()).toHaveTextContent(/hidden characters/iu);
  });

  it("says when a decision came too late, and shows what is asked now", async () => {
    works = [{ id: 1, title: "Deploy", state: "approval", pending: APPROVAL }];
    await show(false);
    await press(/^Deploy/u);
    refuse = { status: 409, code: "conflict" };
    works = [
      {
        id: 1,
        title: "Deploy",
        state: "approval",
        pending: { ...APPROVAL, id: 8, text: 'Bash {"command":"ls"}' },
      },
    ];
    await press("Approve");
    await wait(PACE_MS);
    expect(screen.getByRole("alert")).toHaveTextContent("went on meanwhile");
    expect(sheet()).toHaveTextContent("ls");
    refuse = null;
    await press("Approve");
    expect(askedFor("decide").at(-1)).toMatchObject({ request_id: 8 });
  });

  it("answers a question with an option, own words, or leaves it to the bot", async () => {
    const pending = {
      id: 5,
      kind: "question",
      text: "Which?\n- Red (Recommended): Loud\n- Blue: Calm",
    };
    works = [{ id: 1, title: "Colors", state: "question", pending }];
    await show(false);
    await press(/^Colors/u);
    expect(screen.getByRole("radio", { name: "Red" })).toBeChecked();
    await press("Send answer");
    expect(askedFor("answer")).toEqual([
      { id: 1, request_id: 5, text: "Red (Recommended)" },
    ]);
    works = [{ ...works[0], pending: { ...pending, id: 6 } } as Served];
    await news();
    await press(/^Colors/u);
    fireEvent.click(screen.getByRole("radio", { name: "Write your own" }));
    expect(button("Send answer")).toBeDisabled();
    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: " Green " },
    });
    await press("Send answer");
    expect(askedFor("answer")[1]).toEqual({
      id: 1,
      request_id: 6,
      text: "Green",
    });
    works = [{ ...works[0], pending: { ...pending, id: 8 } } as Served];
    await news();
    await press(/^Colors/u);
    await press("Let Scout decide");
    expect(askedFor("answer")[2]).toEqual({
      id: 1,
      request_id: 8,
      delegate: true,
    });
  });

  it("instructs, and stops only on the second press", async () => {
    works = [{ id: 1, title: "Fix login", state: "running" }];
    await show(false);
    await press(/^Fix login/u);
    const field = screen.getByRole("textbox", { name: "Add an instruction" });
    fireEvent.change(field, { target: { value: "Also lint" } });
    await press("Send instruction");
    expect(askedFor("instruct")).toEqual([{ id: 1, text: "Also lint" }]);
    expect(field).toHaveValue("");
    await press("Stop: Fix login");
    expect(askedFor("stop")).toEqual([]);
    await wait(300);
    await press("Confirm: Stop: Fix login");
    expect(askedFor("stop")).toEqual([{ id: 1 }]);
  });

  it("is pulled up to all of it, and shows one file as a whole", async () => {
    works = [
      {
        id: 1,
        title: "Deploy",
        state: "approval",
        pending: APPROVAL,
        files: [file("a.ts", [1, 2], 12), file("b.ts", [3])],
      },
    ];
    bodies = {
      1: { text: "+one\n", size: 5, cut: false },
      2: { text: "+two\n", size: 90_000, cut: true },
      3: { text: "+three\n", size: 7, cut: false },
    };
    await show(false);
    await press(/^Deploy/u);
    const grip = sheet().querySelector("[data-sheet-grip]");
    const touch = (
      kind: "touchStart" | "touchMove" | "touchEnd",
      y: number,
    ) => {
      const points = [{ clientX: 9, clientY: y }];
      fireEvent[kind](grip ?? sheet(), {
        touches: kind === "touchEnd" ? [] : points,
        changedTouches: points,
      });
    };
    touch("touchStart", 400);
    touch("touchMove", 390);
    touch("touchMove", 300);
    touch("touchEnd", 300);
    expect(whole()).toBe("full");
    await press("Shrink to half");
    await press(/^2 changed files/u);
    expect(whole()).toBe("full");
    expect(askedFor("body")).toEqual([]);
    await press(/^a\.ts/u);
    await press("Show all 12 lines");
    expect(sheet()).toHaveTextContent("+ one");
    expect(sheet()).toHaveTextContent("+ two");
    expect(sheet()).toHaveTextContent("only a part is shown");
    expect(sheet()).toHaveTextContent("1 / 2");
    // Nothing is decided beside a file.
    expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
    await press("Next file");
    expect(sheet()).toHaveTextContent("+ three");
    await press("See and decide");
    expect(button("Approve")).toBeEnabled();
  });
});

describe("the page of a session", () => {
  const files = Array.from({ length: 30 }, (_, index) =>
    file(`web/src/f${String(index)}.ts`, [100 + index]),
  );
  const open = async (work: Partial<Served>) => {
    works = [{ id: 1, title: "Dates", state: "running", ...work }];
    await show();
    await press(/^Dates/u);
  };
  const rows = () =>
    within(
      screen.getByRole("region", { name: "30 changed files" }),
    ).getAllByRole("listitem");

  it("shows four files, the others and their edits only once asked for", async () => {
    await open({ files });
    bodies = Object.fromEntries(
      files.map((_, index) => [
        100 + index,
        {
          text: Array.from(
            { length: 40 },
            (_, line) => `+l${String(line)}\n`,
          ).join(""),
          size: 200,
          cut: false,
        },
      ]),
    );
    expect(rows()).toHaveLength(4);
    expect(askedFor("detail").some((body) => "files" in body)).toBe(false);
    await press("Show 26 more");
    expect(rows()).toHaveLength(30);
    expect(askedFor("body")).toEqual([]);
    await press(/^f0\.ts/u);
    expect(askedFor("body")).toEqual([{ id: 1, step: 100 }]);
    const shown = () =>
      screen
        .queryAllByRole("region", { name: /^Edits of/u })
        .map((edits) => edits.textContent);
    expect(shown()).toEqual([
      expect.stringMatching(/^\+ l0.*\+ l9$/u) as unknown as string,
    ]);
    // Another one takes its place, and what was read is not read again.
    await press(/^f1\.ts/u);
    await press(/^f0\.ts/u);
    expect(shown()).toHaveLength(1);
    expect(askedFor("body")).toHaveLength(2);
    await press("Collapse");
    expect(rows()).toHaveLength(4);
  });

  it("folds many tools and every output, and reads one on opening it", async () => {
    await open({
      steps: [
        ...[1, 2, 3, 4].map((id) => step(id, "step", `Read ${String(id)}`)),
        step(5, "step", "pnpm test"),
        step(6, "output", "", { size: 900, lines: 1284 }),
      ],
    });
    bodies = {
      6: {
        text: Array.from({ length: 20 }, (_, line) => `o${String(line)}`).join(
          "\n",
        ),
        size: 900,
        cut: false,
      },
    };
    expect(screen.getByText("Used 4 tools")).toBeVisible();
    expect(screen.queryByText("Read 1")).toBeNull();
    fireEvent.click(screen.getByText("1,284 lines of output"));
    await wait();
    expect(askedFor("body")).toEqual([{ id: 1, step: 6 }]);
    const end = screen.getByRole("region", { name: "Output" });
    expect(end.textContent).toBe("o12o13o14o15o16o17o18o19");
    await press("Show all 20 lines");
    expect(screen.getByRole("region", { name: "Output" })).toHaveTextContent(
      /^o0.*o19$/u,
    );
  });

  it("goes on live without losing the earlier steps it read", async () => {
    const all = Array.from({ length: 6 }, (_, index) =>
      step(index + 1, "message", `Said ${String(index + 1)}`),
    );
    await open({ steps: all.slice(2, 4), more: true });
    const said = () =>
      screen.getAllByText(/^Said \d/u).map((line) => line.textContent);
    works = [
      { id: 1, title: "Dates", state: "running", steps: all.slice(0, 2) },
    ];
    await press("Show earlier steps");
    expect(askedFor("detail").at(-1)).toEqual({ id: 1, before: 3 });
    expect(said()).toEqual(["Said 1", "Said 2", "Said 3", "Said 4"]);
    works = [
      {
        id: 1,
        title: "Dates",
        state: "running",
        steps: all.slice(3, 6),
        more: true,
      },
    ];
    await news();
    expect(said()).toEqual(all.map(({ summary: text }) => text));
  });

  it("says why it ended, and names the other chats it belongs to", async () => {
    await open({ state: "failed", result: "login_required", chats: [10, 20] });
    expect(screen.getByText(/Claude Code is not signed in/u)).toBeVisible();
    expect(button("Payments")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Login" })).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
  });
});

describe("beside the chat", () => {
  /** What of the row of tabs is in sight, by its name; else all is. */
  let hide: ((names: readonly string[]) => void) | null = null;

  beforeEach(() => {
    hide = null;
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        readonly #tell: (entries: readonly object[]) => void;
        readonly #seen: Element[] = [];
        constructor(tell: (entries: readonly object[]) => void) {
          this.#tell = tell;
        }
        observe(element: Element) {
          this.#seen.push(element);
          if (!element.hasAttribute("data-sight")) return;
          hide = (names) => {
            this.#tell(
              this.#seen.map((target) => ({
                target,
                intersectionRatio: names.includes(
                  target.getAttribute("data-sight") ?? "",
                )
                  ? 0
                  : 1,
              })),
            );
          };
        }
        disconnect() {
          this.#seen.length = 0;
        }
      },
    );
  });

  const shown = () => screen.queryByRole("dialog") ?? document.body;
  const tab = (name: RegExp) =>
    within(shown())
      .getAllByRole("button", { name })
      .find((one) => one.closest("[data-work]") !== null);

  it("has a tab for each, and for what waits in any chat", async () => {
    works = [
      {
        id: 2,
        title: "Payment error",
        state: "approval",
        chats: [20],
        pending: APPROVAL,
      },
      {
        id: 1,
        title: "Fix login",
        state: "running",
        files: [file("a.ts", [1, 2], 9)],
      },
    ];
    bodies = { 1: { text: "+one\n", size: 5, cut: false } };
    await show();
    await press(/^Fix login/u);
    expect(tab(/^Fix login/u)).toHaveAttribute("aria-current", "true");
    expect(tab(/^Payment error/u)).toHaveTextContent("Payment errorPayments");
    act(() => {
      hide?.(["w:2"]);
    });
    await press("1 task needs you");
    expect(tab(/^Payment error/u)).toHaveAttribute("aria-current", "true");
    expect(button("Approve")).toBeEnabled();
    fireEvent.click(tab(/^Fix login/u) ?? document.body);
    await wait();
    await press(/^a\.ts/u);
    await press("Show all 9 lines");
    expect(tab(/^a\.ts/u)).toHaveAttribute("aria-current", "true");
    // Closed, it gives way to its neighbor; the last one closes the window.
    await press("Close a.ts");
    await press(/^Close (?:Payment|Fix)/u);
    await press(/^Close (?:Payment|Fix)/u);
    expect(screen.queryByRole("button", { name: "Close screen" })).toBeNull();
  });

  it("finds all of it by name, and decides nothing in the list", async () => {
    works = [
      {
        id: 2,
        title: "Payment error",
        state: "approval",
        chats: [20],
        pending: APPROVAL,
      },
      { id: 1, title: "Fix login", state: "running" },
      { id: 3, title: "Tidy up", state: "done", ended: 1000 },
    ];
    await show();
    await press("See all");
    expect(screen.getByRole("region", { name: "Needs you" })).toHaveTextContent(
      "Payment errorClaude Code · PaymentsApproval needed",
    );
    expect(screen.getByRole("region", { name: "Ended" })).toHaveTextContent(
      "Tidy up",
    );
    expect(screen.queryByRole("button", { name: "Approve" })).toBeNull();
    fireEvent.change(screen.getByRole("searchbox"), {
      target: { value: "TIDY" },
    });
    expect(screen.queryByRole("region", { name: "Needs you" })).toBeNull();
    fireEvent.click(
      within(screen.getByRole("region", { name: "Ended" })).getByRole("button"),
    );
    await wait();
    expect(tab(/^Tidy up/u)).toHaveAttribute("aria-current", "true");
  });

  it("is open only in the chat it was opened in", async () => {
    works = [{ id: 1, title: "Fix login", state: "running", chats: [10, 20] }];
    const view = await show();
    await press(/^Fix login/u);
    expect(button("Screen")).toHaveAttribute("aria-expanded", "true");
    view.rerender(page("online", 20n));
    await wait();
    expect(button("Screen")).toHaveAttribute("aria-expanded", "false");
    view.rerender(page());
    await wait();
    expect(tab(/^Fix login/u)).toHaveAttribute("aria-current", "true");
    // The button of the header leads back to the chat alone.
    await press("Screen");
    expect(button("Screen")).toHaveAttribute("aria-expanded", "false");
  });
});
