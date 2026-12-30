import { useId, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, Checkbox, cn, Textarea } from "../../ui";
import { ChoiceRow, type Choices } from "./ChannelRows";
import {
  allowsRoom,
  RequestError,
  type ChannelConfig,
  type Decision,
  type Incoming,
} from "./channels";
import { Problem } from "./Problem";

/** What the engine's decision codes mean. */
const REASONS: Readonly<Record<string, PlainKey>> = {
  dm: "channelRules.reason.dm",
  mention: "channelRules.reason.mention",
  reply: "channelRules.reason.reply",
  keyword: "channelRules.reason.keyword",
  all: "channelRules.reason.all",
  follow: "channelRules.reason.follow",
  receive_only: "channelRules.reason.receiveOnly",
  disabled: "channelRules.reason.disabled",
  invalid: "channelRules.reason.invalid",
  self: "channelRules.reason.self",
  unauthorized: "channelRules.reason.unauthorized",
  threads_off: "channelRules.reason.threadsOff",
  other_mention: "channelRules.reason.otherMention",
  other_bot: "channelRules.reason.otherBot",
  unmatched: "channelRules.reason.unmatched",
  bot: "channelRules.reason.bot",
  bots_off: "channelRules.reason.botsOff",
  webhooks_off: "channelRules.reason.webhooksOff",
  edits_off: "channelRules.reason.editsOff",
};

/** What the bot does with the message. */
function outcomeKey(
  { action, reason, thread }: Decision,
  sent: Incoming,
): PlainKey {
  if (action === "ignore") return "channelRules.outcome.ignored";
  if (reason === "edited") return "channelRules.outcome.edited";
  if (action === "store") return "channelRules.outcome.kept";
  if (thread === null) {
    return sent.dm
      ? "channelRules.outcome.direct"
      : "channelRules.outcome.channel";
  }
  return thread === sent.id
    ? "channelRules.outcome.newThread"
    : "channelRules.outcome.sameThread";
}

/** The decision in sentences; a code unknown here is left out, never shown. */
function outcome(decision: Decision, sent: Incoming): readonly PlainKey[] {
  const why = REASONS[decision.reason];
  const what = outcomeKey(decision, sent);
  return why === undefined ? [what] : [what, why];
}

function testFailure(error: unknown): PlainKey {
  switch (error instanceof RequestError ? error.code : "") {
    case "unauthorized":
      return "channelRules.testFailed.access";
    case "conflict":
      return "channelRules.testFailed.changed";
    case "limited":
      return "channelRules.testFailed.limited";
    default:
      return "channelRules.testFailed.other";
  }
}

/** Made-up IDs in each platform's own form; none of them is ever used. */
const SAMPLES = {
  discord: {
    id: "100000000000000002",
    thread: "100000000000000001",
    direct: "100000000000000003",
    room: "100000000000000005",
    sender: "100000000000000004",
    bot: "100000000000000006",
  },
  slack: {
    id: "1700000000.000200",
    thread: "1700000000.000100",
    direct: "D00000000",
    room: "C00000000",
    sender: "U00000000",
    bot: "B00000000",
  },
} as const;

/** Select values that no platform ID can be. */
const DIRECT = "direct";
const ANYWHERE = "anywhere";
const NOBODY = "nobody";

type Writer = "person" | "bot" | "webhook";
const WRITERS: readonly (readonly [Writer, PlainKey])[] = [
  ["person", "channelRules.test.writer.person"],
  ["bot", "channelRules.test.writer.bot"],
  ["webhook", "channelRules.test.writer.webhook"],
];

/** IDs as choices; the blocked ones say so. */
function idChoices(ids: readonly string[], blocked: boolean): Choices<string> {
  return ids.map(
    (id) =>
      [id, blocked ? t("channelRules.test.blocked", { id }) : id] as const,
  );
}

/** What the bot would do with a made-up message, asked of the engine. */
export function ChannelTester({
  config,
  provider,
  test,
}: {
  readonly config: ChannelConfig;
  readonly provider: keyof typeof SAMPLES;
  readonly test: ((message: Incoming) => Promise<Decision>) | undefined;
}) {
  const textId = useId();
  // Only what the current mode of access looks at makes a difference.
  const { all_rooms: anywhere, all_users: everyone } = config;
  const places: Choices<string> = anywhere
    ? [
        [ANYWHERE, t("channelRules.test.place.any")],
        ...idChoices(
          Object.keys(config.overrides).filter((id) => allowsRoom(config, id)),
          false,
        ),
        ...idChoices(config.blocked_rooms, true),
        [DIRECT, t("channelRules.test.place.direct")],
      ]
    : [
        ...idChoices(config.rooms, false),
        [DIRECT, t("channelRules.test.place.direct")],
      ];
  const people: Choices<string> = everyone
    ? [
        [NOBODY, t("channelRules.test.sender.anyone")],
        ...idChoices(config.blocked_users, true),
      ]
    : [
        ...idChoices(config.users, false),
        [NOBODY, t("channelRules.test.sender.notListed")],
      ];
  const roles = everyone ? config.blocked_roles : config.roles;
  const [text, setText] = useState("");
  const [room, setRoom] = useState<string | null>(null);
  const [user, setUser] = useState<string | null>(null);
  const [role, setRole] = useState(NOBODY);
  const [writer, setWriter] = useState<Writer>("person");
  const [thread, setThread] = useState(false);
  const [mentioned, setMentioned] = useState(true);
  const [replied, setReplied] = useState(false);
  const [other, setOther] = useState(false);
  const [edited, setEdited] = useState(false);
  const [busy, setBusy] = useState(false);
  /** The last answer, with all it depended on. */
  const [answer, setAnswer] = useState<{
    readonly asked: string;
    readonly sentences: readonly PlainKey[];
    readonly failed: boolean;
  } | null>(null);

  // A choice whose ID left the connection falls back to one still there.
  const pick = (choices: Choices<string>, value: string | null) =>
    (choices.find(([id]) => id === value) ?? choices[0])?.[0];
  const place = pick(places, room) ?? DIRECT;
  const sender = pick(people, user) ?? NOBODY;
  const held = roles.includes(role) ? role : NOBODY;
  const dm = place === DIRECT;
  const sample = SAMPLES[provider];
  // Bots and webhooks are never heard in direct messages.
  const by = dm ? "person" : writer;
  const message: Incoming = {
    id: sample.id,
    room: dm ? sample.direct : place === ANYWHERE ? sample.room : place,
    thread: thread && !dm ? sample.thread : null,
    sender:
      sender !== NOBODY ? sender : by === "person" ? sample.sender : sample.bot,
    roles: held === NOBODY || dm ? [] : [held],
    text,
    dm,
    mentioned,
    replied,
    other_mention: other,
    bot: by === "bot",
    webhook: by === "webhook",
    edited,
  };
  const asked = JSON.stringify([config, message]);
  const shown = !busy && answer?.asked === asked ? answer : null;
  const shownText = shown?.sentences.map((key) => t(key)).join(" ");

  const check = () => {
    if (test === undefined || busy) return;
    setBusy(true);
    test(message).then(
      (decision) => {
        setBusy(false);
        setAnswer({
          asked,
          sentences: outcome(decision, message),
          failed: false,
        });
      },
      (error: unknown) => {
        setBusy(false);
        setAnswer({ asked, sentences: [testFailure(error)], failed: true });
      },
    );
  };

  return (
    <>
      <div className="flex flex-col gap-1 px-3 py-2">
        <label
          htmlFor={textId}
          className="text-base font-medium text-foreground"
        >
          {t("channelRules.test.message")}
        </label>
        <Textarea
          id={textId}
          value={text}
          rows={2}
          maxLength={2000}
          placeholder={t("channelRules.test.message.placeholder")}
          onChange={(event) => {
            setText(event.target.value);
          }}
        />
      </div>
      <ChoiceRow
        label={t("channelRules.test.place")}
        value={place}
        choices={places}
        disabled={false}
        onChange={setRoom}
      />
      <ChoiceRow
        label={t("channelRules.test.sender")}
        value={sender}
        choices={people}
        disabled={false}
        onChange={setUser}
      />
      {dm ? null : (
        <ChoiceRow
          label={t("channelRules.test.writer")}
          value={writer}
          choices={WRITERS.map(([id, label]) => [id, t(label)] as const)}
          disabled={false}
          onChange={setWriter}
        />
      )}
      {roles.length === 0 || dm ? null : (
        <ChoiceRow
          label={t("channelRules.test.role")}
          value={held}
          choices={[
            [
              NOBODY,
              t(
                everyone
                  ? "channelRules.test.role.noneBlocked"
                  : "channelRules.test.role.noneListed",
              ),
            ],
            ...idChoices(roles, everyone),
          ]}
          disabled={false}
          onChange={setRole}
        />
      )}
      <div className="flex flex-wrap gap-x-5 px-3 py-1">
        <Checkbox
          label={t("channelRules.test.mentions")}
          checked={mentioned}
          onCheckedChange={setMentioned}
        />
        <Checkbox
          label={t("channelRules.test.replies")}
          checked={replied}
          onCheckedChange={setReplied}
        />
        <Checkbox
          label={t("channelRules.test.other")}
          checked={other}
          onCheckedChange={setOther}
        />
        <Checkbox
          label={t("channelRules.test.edited")}
          checked={edited}
          onCheckedChange={setEdited}
        />
        {dm ? null : (
          <Checkbox
            label={t("channelRules.test.thread")}
            checked={thread}
            onCheckedChange={setThread}
          />
        )}
      </div>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2">
        <Button
          size="sm"
          variant="secondary"
          disabled={test === undefined}
          aria-busy={busy}
          onClick={check}
        >
          {t("channelRules.test.check")}
        </Button>
        {shown?.failed === true ? (
          <Problem>{shownText ?? null}</Problem>
        ) : (
          <p
            role="status"
            className={cn(
              "min-w-0 flex-1 basis-1/2 text-sm",
              shown === null
                ? "text-muted-foreground"
                : "font-medium text-foreground",
            )}
          >
            {test === undefined
              ? t("channelRules.test.unavailable")
              : busy
                ? t("channelRules.test.checking")
                : shownText}
          </p>
        )}
      </div>
    </>
  );
}
