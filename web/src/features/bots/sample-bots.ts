export type BotState =
  "idle" | "thinking" | "working" | "waiting" | "blocked" | "done";

export type BotMark = "scout" | "quill" | "harbor" | "fern" | "tally" | "moss";

export type ThreadEntry =
  | {
      readonly id: string;
      readonly kind: "user" | "bot";
      readonly time: string;
      readonly text: string;
    }
  | {
      readonly id: string;
      readonly kind: "step";
      readonly step: "browser" | "shell" | "file";
      readonly text: string;
    };

export interface SampleBot {
  readonly id: string;
  readonly name: string;
  readonly role: string;
  readonly state: BotState;
  readonly mark: BotMark;
  readonly session: string;
  readonly thread: readonly ThreadEntry[];
}

export const stateLabels: Readonly<Record<BotState, string>> = {
  idle: "Idle",
  thinking: "Thinking",
  working: "Working",
  waiting: "Waiting for you",
  blocked: "Blocked",
  done: "Done",
};

/** Static sample content for the preview. Nothing here comes from an engine. */
export const sampleBots: readonly [SampleBot, ...SampleBot[]] = [
  {
    id: "scout",
    name: "Scout",
    role: "Research",
    state: "working",
    mark: "scout",
    session: "Browser session",
    thread: [
      {
        id: "scout-1",
        kind: "user",
        time: "09:12",
        text: "Collect the latest release notes from the three vendor pages and tell me what changed.",
      },
      {
        id: "scout-2",
        kind: "bot",
        time: "09:12",
        text: "On it. I will open each page in my browser session and note the version numbers as I go.",
      },
      {
        id: "scout-3",
        kind: "step",
        step: "browser",
        text: "Opened docs.example.com/changelog",
      },
      {
        id: "scout-4",
        kind: "step",
        step: "browser",
        text: "Opened status.example.org/releases",
      },
      {
        id: "scout-5",
        kind: "bot",
        time: "09:14",
        text: "Two of three pages are read. Both list a minor release this week; the third page is loading now.",
      },
    ],
  },
  {
    id: "quill",
    name: "Quill",
    role: "Writing",
    state: "thinking",
    mark: "quill",
    session: "Files session",
    thread: [
      {
        id: "quill-1",
        kind: "user",
        time: "08:47",
        text: "Draft a short welcome note for people joining the project next week.",
      },
      {
        id: "quill-2",
        kind: "step",
        step: "file",
        text: "Read notes/onboarding.md",
      },
      {
        id: "quill-3",
        kind: "bot",
        time: "08:48",
        text: "I have the onboarding notes. Outlining a three-paragraph draft with a short checklist at the end.",
      },
    ],
  },
  {
    id: "harbor",
    name: "Harbor",
    role: "Operations",
    state: "waiting",
    mark: "harbor",
    session: "Shell session",
    thread: [
      {
        id: "harbor-1",
        kind: "user",
        time: "08:30",
        text: "Check the sample service and restart it if it looks stuck.",
      },
      {
        id: "harbor-2",
        kind: "step",
        step: "shell",
        text: "Ran a health check on the sample service",
      },
      {
        id: "harbor-3",
        kind: "bot",
        time: "08:31",
        text: "The service has not answered for four minutes. A restart is a risky action, so I am waiting for your approval.",
      },
    ],
  },
  {
    id: "fern",
    name: "Fern",
    role: "Accounts",
    state: "blocked",
    mark: "fern",
    session: "Browser session",
    thread: [
      {
        id: "fern-1",
        kind: "user",
        time: "Yesterday",
        text: "Download last month’s invoice from portal.example.net.",
      },
      {
        id: "fern-2",
        kind: "step",
        step: "browser",
        text: "Opened portal.example.net/sign-in",
      },
      {
        id: "fern-3",
        kind: "bot",
        time: "Yesterday",
        text: "The sign-in page asks for a one-time code. I cannot continue on my own; this is a good moment to take over the screen.",
      },
    ],
  },
  {
    id: "tally",
    name: "Tally",
    role: "Bookkeeping",
    state: "done",
    mark: "tally",
    session: "Files session",
    thread: [
      {
        id: "tally-1",
        kind: "user",
        time: "Mon",
        text: "Reconcile the sample ledger against the bank export.",
      },
      {
        id: "tally-2",
        kind: "step",
        step: "file",
        text: "Compared ledger.csv with export.csv",
      },
      {
        id: "tally-3",
        kind: "bot",
        time: "Mon",
        text: "Done. 42 rows checked, no mismatches. The summary is saved next to the ledger.",
      },
    ],
  },
  {
    id: "moss",
    name: "Moss",
    role: "General",
    state: "idle",
    mark: "moss",
    session: "No session yet",
    thread: [],
  },
];
