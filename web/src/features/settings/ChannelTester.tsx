import { useId, useState } from "react";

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
const REASONS: Readonly<Record<string, string>> = {
  dm: "It is a direct message.",
  mention: "It mentions the bot.",
  reply: "It replies to the bot.",
  keyword: "It matches a keyword.",
  all: "Every message here is answered.",
  follow: "It goes on with a conversation.",
  receive_only: "Automatic answers are off.",
  disabled: "The connection is off.",
  invalid: "The message is not complete.",
  self: "The bot sent it.",
  unauthorized: "This person or place is not allowed.",
  threads_off: "Threads are never answered.",
  other_mention: "It is meant for someone else.",
  other_bot: "Another bot is in this conversation.",
  unmatched: "Nothing in it starts an answer.",
  bot: "Bots and webhooks are only read here.",
  bots_off: "Other bots are not read here.",
  webhooks_off: "Webhooks are not read here.",
  edits_off: "Edits are not followed here.",
};

/** The decision in words; a code unknown here is left out, never shown. */
function outcome({ action, reason, thread }: Decision, sent: Incoming): string {
  const known = REASONS[reason];
  const why = known === undefined ? "" : ` ${known}`;
  if (action === "ignore") return `No answer.${why}`;
  if (reason === "edited") {
    return "No answer. An edit only corrects the message if it was kept.";
  }
  if (action === "store") {
    return `No answer, but the message is kept as context.${why}`;
  }
  const place =
    thread === null
      ? sent.dm
        ? "in the direct message"
        : "in the channel"
      : thread === sent.id
        ? "in a new thread"
        : "in the same thread";
  return `The bot answers ${place}.${why}`;
}

function testFailure(error: unknown): string {
  switch (error instanceof RequestError ? error.code : "") {
    case "unauthorized":
      return "This device can no longer use this connection.";
    case "conflict":
      return "The connection just changed. Try again.";
    case "limited":
      return "Too many requests. Wait a moment and try again.";
    default:
      return "The message could not be checked. Try again.";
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
const WRITERS: Choices<Writer> = [
  ["person", "A person"],
  ["bot", "Another bot"],
  ["webhook", "A webhook"],
];

/** IDs as choices; the blocked ones say so. */
function idChoices(ids: readonly string[], blocked: boolean): Choices<string> {
  return ids.map((id) => [id, blocked ? `${id} (blocked)` : id] as const);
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
        [ANYWHERE, "Any channel"],
        ...idChoices(
          Object.keys(config.overrides).filter((id) => allowsRoom(config, id)),
          false,
        ),
        ...idChoices(config.blocked_rooms, true),
        [DIRECT, "Direct message"],
      ]
    : [...idChoices(config.rooms, false), [DIRECT, "Direct message"]];
  const people: Choices<string> = everyone
    ? [[NOBODY, "Anyone"], ...idChoices(config.blocked_users, true)]
    : [...idChoices(config.users, false), [NOBODY, "Someone not listed"]];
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
    readonly text: string;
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

  const check = () => {
    if (test === undefined || busy) return;
    setBusy(true);
    test(message).then(
      (decision) => {
        setBusy(false);
        setAnswer({ asked, text: outcome(decision, message), failed: false });
      },
      (error: unknown) => {
        setBusy(false);
        setAnswer({ asked, text: testFailure(error), failed: true });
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
          Message
        </label>
        <Textarea
          id={textId}
          value={text}
          rows={2}
          maxLength={2000}
          placeholder="What someone writes"
          onChange={(event) => {
            setText(event.target.value);
          }}
        />
      </div>
      <ChoiceRow
        label="Sent in"
        value={place}
        choices={places}
        disabled={false}
        onChange={setRoom}
      />
      <ChoiceRow
        label="Sent by"
        value={sender}
        choices={people}
        disabled={false}
        onChange={setUser}
      />
      {dm ? null : (
        <ChoiceRow
          label="Written by"
          value={writer}
          choices={WRITERS}
          disabled={false}
          onChange={setWriter}
        />
      )}
      {roles.length === 0 || dm ? null : (
        <ChoiceRow
          label="Their role"
          value={held}
          choices={[
            [NOBODY, everyone ? "No blocked role" : "No listed role"],
            ...idChoices(roles, everyone),
          ]}
          disabled={false}
          onChange={setRole}
        />
      )}
      <div className="flex flex-wrap gap-x-5 px-3 py-1">
        <Checkbox
          label="Mentions the bot"
          checked={mentioned}
          onCheckedChange={setMentioned}
        />
        <Checkbox
          label="Replies to the bot"
          checked={replied}
          onCheckedChange={setReplied}
        />
        <Checkbox
          label="Mentions someone else"
          checked={other}
          onCheckedChange={setOther}
        />
        <Checkbox
          label="Edited later"
          checked={edited}
          onCheckedChange={setEdited}
        />
        {dm ? null : (
          <Checkbox
            label="In a new thread"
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
          Check message
        </Button>
        {shown?.failed === true ? (
          <Problem>{shown.text}</Problem>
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
              ? "Available once the channel is on and saved."
              : busy
                ? "Checking…"
                : (shown?.text ?? "Nothing is sent or stored.")}
          </p>
        )}
      </div>
    </>
  );
}
