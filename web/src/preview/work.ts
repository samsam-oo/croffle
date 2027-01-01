import { RpcMethod } from "../generated/croffle/v1/rpc_pb";
import { changed } from "../features/connection/changes";
import { locale } from "../i18n";
import { JOBS_BOT, JOBS_CHAT, SNAPSHOT_CHAT } from "./jobs";

/**
 * Coding sessions of the preview: one at work, one that waits for an approval
 * with thirty changed files and a long output, one with a question, one in
 * another chat that waits too, one done and one that failed. They take every
 * action. `?work=off` stands for an engine without them, `?work=calm` for one
 * where nothing waits.
 */

const OPTIONS = new URLSearchParams(window.location.search);
const MODE = OPTIONS.get("work");
const CALM = MODE === "calm";

const WORDS = {
  en: {
    login: "Fix the login bug",
    loginTask:
      "When the login button is pressed twice quickly, send one request only, and add a test.",
    dates: "Same dates everywhere",
    datesTask:
      "Show dates and times the same way on every screen, and change them with the language.",
    payments: "Look into the payment error",
    paymentsTask: "Find out why some payments are recorded twice.",
    images: "Compress images",
    imagesTask: "Make the pictures of the site smaller.",
    readme: "Tidy the README",
    readmeTask: "Shorten the setup part of the README.",
    readmeDone:
      "The setup part is half as long\nThree steps are left. The commands were tried once.",
    node: "Dev server",
    question: "How should the second press look?",
    choices: [
      ["Dim the button (Recommended)", "It cannot be pressed meanwhile"],
      ["Show a spinner in it", "The label stays"],
    ],
    where: "Put the test into the existing file, or a new one?",
    answer: "Into the existing LoginForm.test.tsx.",
    why: "Repository guide",
    install: "I'll install what the test needs.",
    again: "I'll check the error once more before changing anything.",
    found: "Found where a payment is recorded twice.",
    read: "Read",
    edit: "Edit",
    test: "Run the tests",
  },
  ko: {
    login: "로그인 버그 수정",
    loginTask:
      "로그인 버튼을 빠르게 두 번 눌러도 요청이 한 번만 가게 고치고 테스트를 추가해줘.",
    dates: "날짜 표시 통일",
    datesTask:
      "모든 화면의 날짜와 시간을 같은 모양으로 맞추고, 언어를 바꾸면 함께 바뀌게 해줘.",
    payments: "결제 오류 조사",
    paymentsTask: "결제가 두 번 기록되는 이유를 찾아줘.",
    images: "이미지 압축",
    imagesTask: "사이트 이미지 용량을 줄여줘.",
    readme: "README 정리",
    readmeTask: "README의 설치 부분을 짧게 정리해줘.",
    readmeDone:
      "설치 부분이 절반으로 줄었어요\n단계는 세 개만 남겼고, 명령은 한 번씩 실행해 봤어요.",
    node: "개발 서버",
    question: "두 번째 누름을 어떻게 보여줄까요?",
    choices: [
      ["버튼을 흐리게 하고 막기 (추천)", "그동안은 누를 수 없어요"],
      ["버튼 안에 도는 표시 넣기", "글자는 그대로예요"],
    ],
    where: "테스트는 기존 파일에 넣을까요, 새로 만들까요?",
    answer: "기존 LoginForm.test.tsx에 넣어요.",
    why: "저장소 규칙 문서",
    install: "테스트에 필요한 도구를 설치할게요.",
    again: "고치기 전에 오류를 다시 확인할게요.",
    found: "결제 요청이 두 번 기록된 부분을 찾았어요.",
    read: "파일 읽기",
    edit: "파일 수정",
    test: "테스트 실행",
  },
} as const;
const words = WORDS[locale()];

const LOADED = Date.now();
const MINUTE = 60_000;

interface Made {
  readonly kind: string;
  readonly text: string;
  readonly file?: string;
  readonly reason?: string;
}

interface Session {
  readonly id: number;
  readonly title: string;
  readonly task: string;
  readonly chats: readonly number[];
  readonly started: number;
  ended: number | null;
  state: string;
  pending: { id: number; kind: string; text: string } | null;
  result: string | null;
  steps: (Made & { readonly id: number })[];
}

let lastStep = 0;
const made = (steps: readonly Made[]) =>
  steps.map((step) => ({ ...step, id: ++lastStep }));

const step = (text: string): Made => ({ kind: "step", text });
const diff = (file: string, text: string): Made => ({
  kind: "diff",
  file: `/home/dev/shop/${file}`,
  text,
});

const LOGIN_DIFF = `-  <Button type="submit">
+  const busy = login.isPending;
+  <Button disabled={busy}>
`;

const DATE_DIFF = `-import { format } from "./legacy";
+import { formatter, type Style } from "./locale";
-export function formatDate(ms: number) {
-  return format(ms, "yyyy-MM-dd");
+export function formatDate(
+  ms: number,
+  style: Style = "day",
+): string {
+  const date = new Date(ms);
+  return formatter(style).format(date);
`;
const many = (sign: string, count: number) =>
  Array.from(
    { length: count },
    (_, index) => `${sign}  case ${String(index + 1)}: return "day";\n`,
  ).join("");

const DATE_FILES = [
  ["web/src/features/people/PeopleList.tsx", 8, 3],
  ["web/src/features/people/RosterRow.tsx", 11, 7],
  ["web/src/features/screen/ScreenPanel.tsx", 11, 7],
  ["web/src/features/screen/ShotStrip.tsx", 8, 5],
  ["web/src/features/chat/timeline.ts", 64, 37],
  ["web/src/features/chat/timeline.test.ts", 142, 29],
  ["web/src/features/chat/rows.ts", 31, 19],
  ["web/src/i18n/ko/common.ts", 16, 4],
  ["web/src/i18n/en/common.ts", 16, 4],
  ["web/src/i18n/ko/chat.ts", 12, 6],
  ["web/src/i18n/en/chat.ts", 12, 6],
  ...Array.from(
    { length: 15 },
    (_, index) => [`web/src/pages/Page${String(index + 1)}.tsx`, 9, 6] as const,
  ),
  ["web/src/features/chat/DayDivider.tsx", 12, 9],
  ["web/src/ui/DateText.tsx", 41, 18],
  ["web/src/lib/formatDate.test.ts", 312, 48],
] as const;

const TESTS = [
  ...Array.from(
    { length: 300 },
    (_, index) => ` ✓ src/pages/Page${String(index + 1)}.test.tsx (12)`,
  ),
  " ✓ src/lib/formatDate.test.ts (48)",
  "",
  " Test Files  86 passed (86)",
  "      Tests  1126 passed (1126)",
  "   Duration  41.27s",
].join("\n");

const question = `${words.question}\n${words.choices
  .map(([label, detail]) => `- ${label}: ${detail}`)
  .join("\n")}`;

const bash = (command: string, description: string) =>
  `Bash ${JSON.stringify({ command, description })}`;

const sessions: Session[] = [
  {
    id: 1,
    title: words.login,
    task: words.loginTask,
    chats: [JOBS_CHAT],
    started: LOADED - 3.2 * MINUTE,
    ended: null,
    state: "running",
    pending: null,
    result: null,
    steps: made([
      step(`${words.read} LoginForm.tsx`),
      step(`${words.edit} LoginForm.tsx`),
      diff("web/src/LoginForm.tsx", LOGIN_DIFF),
      { kind: "question", text: words.where },
      { kind: "bot_answer", text: words.answer, reason: words.why },
      step(words.test),
    ]),
  },
  {
    id: 2,
    title: words.dates,
    task: words.datesTask,
    chats: [JOBS_CHAT, SNAPSHOT_CHAT],
    started: LOADED - 18.7 * MINUTE,
    ended: null,
    state: CALM ? "running" : "approval",
    pending: null,
    result: null,
    steps: made([
      step("completed: 1"),
      ...DATE_FILES.flatMap(([file, added, removed]) => [
        step(`${words.edit} ${file.slice(file.lastIndexOf("/") + 1)}`),
        diff(file, many("-", removed) + many("+", added)),
      ]),
      step(`${words.edit} formatDate.ts`),
      diff("web/src/lib/formatDate.ts", DATE_DIFF),
      diff("web/src/lib/formatDate.ts", many("-", 110) + many("+", 230)),
      step("pnpm test"),
      { kind: "output", text: TESTS },
      ...(CALM
        ? []
        : [
            {
              kind: "approval",
              text: bash("pnpm add -D timezone-mock", words.install),
            },
          ]),
    ]),
  },
  {
    id: 3,
    title: words.images,
    task: words.imagesTask,
    chats: [JOBS_CHAT],
    started: LOADED - 6 * MINUTE,
    ended: null,
    state: CALM ? "running" : "question",
    pending: null,
    result: null,
    steps: made([
      step(`${words.read} hero.png`),
      ...(CALM ? [] : [{ kind: "question", text: question }]),
    ]),
  },
  {
    id: 4,
    title: words.payments,
    task: words.paymentsTask,
    chats: [SNAPSHOT_CHAT],
    started: LOADED - 9 * MINUTE,
    ended: null,
    state: CALM ? "running" : "approval",
    pending: null,
    result: null,
    steps: made([
      step(`${words.read} payments.log`),
      { kind: "message", text: words.found },
      ...(CALM
        ? []
        : [
            {
              kind: "approval",
              text: bash("pnpm test payments --run", words.again),
            },
          ]),
    ]),
  },
  {
    id: 5,
    title: words.readme,
    task: words.readmeTask,
    chats: [JOBS_CHAT],
    started: LOADED - 40 * MINUTE,
    ended: LOADED - 31 * MINUTE,
    state: "done",
    pending: null,
    result: words.readmeDone,
    steps: made([
      step(`${words.edit} README.md`),
      diff("README.md", many("-", 48) + many("+", 21)),
      { kind: "done", text: words.readmeDone },
    ]),
  },
  {
    id: 6,
    title: `${words.images} 2`,
    task: words.imagesTask,
    chats: [SNAPSHOT_CHAT],
    started: LOADED - 80 * MINUTE,
    ended: LOADED - 78 * MINUTE,
    state: "failed",
    pending: null,
    result: "login_required",
    steps: made([{ kind: "failed", text: "login_required" }]),
  },
];
for (const session of sessions) {
  const last = session.steps.at(-1);
  if (session.state === "approval" || session.state === "question") {
    session.pending =
      last === undefined
        ? null
        : { id: last.id, kind: session.state, text: last.text };
  }
}

const sizeOf = (text: string) => new TextEncoder().encode(text).length;
const signed = (text: string, sign: string) =>
  text.split("\n").filter((line) => line.startsWith(sign)).length;

const summaryOf = (session: Session) => ({
  id: session.id,
  title: session.title,
  agent: "Claude Code",
  bot_id: JOBS_BOT,
  node: 2,
  node_name: words.node,
  state: session.state,
  needs_user: session.state === "approval" || session.state === "question",
  created_at_ms: Math.round(session.started),
  elapsed_ms: Math.round((session.ended ?? Date.now()) - session.started),
  can_instruct:
    session.ended === null
      ? session.state !== "stopping"
      : session.state === "done",
  queued: 0,
  chat_id: session.chats[0],
  chats: session.chats,
});

const stepOf = ({
  id,
  kind,
  text,
  file,
  reason,
}: Session["steps"][number]) => ({
  id,
  kind,
  summary: kind === "diff" || kind === "output" ? "" : text.slice(0, 240),
  file: file ?? null,
  added: kind === "diff" ? signed(text, "+") : null,
  removed: kind === "diff" ? signed(text, "-") : null,
  size: sizeOf(text),
  lines: kind === "output" ? text.split("\n").length : null,
  cut: false,
  reason: reason ?? null,
  created_at_ms: LOADED,
});

function filesOf(session: Session) {
  const files = new Map<
    string,
    { added: number; removed: number; steps: number[] }
  >();
  for (const { id, kind, text, file } of session.steps) {
    if (kind !== "diff" || file === undefined) continue;
    const held = files.get(file) ?? { added: 0, removed: 0, steps: [] };
    files.set(file, {
      added: held.added + signed(text, "+"),
      removed: held.removed + signed(text, "-"),
      steps: [...held.steps, id],
    });
  }
  return [...files]
    .map(([file, held]) => ({ file, ...held, edits: held.steps.length }))
    .sort((a, b) => (b.steps.at(-1) ?? 0) - (a.steps.at(-1) ?? 0));
}

/** As in fixtures.ts, whose engine the page is connected to. */
const KEY = "design-preview-key-not-a-secret";
const news = () => {
  changed(KEY, [RpcMethod.ACP_LIST, RpcMethod.ACP_DETAIL]);
};
const add = (session: Session, more: readonly Made[]) => {
  session.steps = [...session.steps, ...made(more)];
};

const refuse = (status: number, error: string) =>
  Response.json({ error }, { status });

/** Answers what the app asks of `/acp`; undefined for anything else. */
export function work(path: string, body: unknown): unknown {
  if (!path.startsWith("/api/acp/")) return undefined;
  const fields = (typeof body === "string" ? JSON.parse(body) : {}) as Readonly<
    Record<string, unknown>
  >;
  const op = path.slice("/api/acp/".length);
  if (op === "list") {
    const rank = ({ state, ended }: Session) =>
      state === "approval" || state === "question" ? 0 : ended === null ? 1 : 2;
    return {
      sessions: [...sessions]
        .sort((a, b) => rank(a) - rank(b) || b.id - a.id)
        .map(summaryOf),
      more: false,
    };
  }
  const session = sessions.find(({ id }) => id === fields["id"]);
  if (session === undefined) return refuse(400, "invalid");
  switch (op) {
    case "detail": {
      const files = filesOf(session);
      if (typeof fields["files"] === "number") {
        return { files: files.slice(fields["files"]), more: false };
      }
      const before = Number(fields["before"] ?? Number.MAX_SAFE_INTEGER);
      const older = session.steps.filter(({ id }) => id < before);
      const steps = older.slice(-40).map(stepOf);
      return {
        session: {
          ...summaryOf(session),
          folder: "shop",
          task: session.task,
          result: session.result,
          pending: session.pending,
          linked_chats: session.chats.map((id) => ({ id, title: "" })),
        },
        steps,
        more: older.length > 40,
        ...(fields["before"] === undefined
          ? {
              changed: {
                files: files.length,
                added: files.reduce((sum, { added }) => sum + added, 0),
                removed: files.reduce((sum, { removed }) => sum + removed, 0),
              },
              files: files.slice(0, 4),
            }
          : {}),
      };
    }
    case "body": {
      const found = session.steps.find(({ id }) => id === fields["step"]);
      return found === undefined
        ? refuse(400, "invalid")
        : { text: found.text, size: sizeOf(found.text), cut: false };
    }
    case "decide":
    case "answer":
      if (session.pending?.id !== fields["request_id"]) {
        return refuse(409, "conflict");
      }
      add(session, [
        op === "decide"
          ? { kind: fields["allow"] === true ? "approved" : "denied", text: "" }
          : fields["delegate"] === true
            ? { kind: "bot_answer", text: words.answer, reason: words.why }
            : { kind: "user_answer", text: String(fields["text"]) },
        step(words.test),
      ]);
      session.pending = null;
      session.state = "running";
      break;
    case "instruct":
      add(session, [{ kind: "instruction", text: String(fields["text"]) }]);
      session.ended = null;
      session.result = null;
      session.state = "running";
      break;
    case "stop":
      session.state = "stopping";
      session.pending = null;
      window.setTimeout(() => {
        session.state = "stopped";
        session.result = "request";
        session.ended = Date.now();
        news();
      }, 1500);
      break;
    default:
      return undefined;
  }
  window.setTimeout(news, 50);
  return { ok: true };
}
