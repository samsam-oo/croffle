import {
  ArrowUp,
  CircleQuestionMark,
  Clock,
  Inbox,
  LoaderCircle,
  MessageCircle,
  ShieldAlert,
  X,
} from "lucide-react";
import {
  useEffect,
  useId,
  useState,
  type ComponentProps,
  type KeyboardEvent,
} from "react";

import { useT, type PlainKey } from "../../i18n";
import {
  CHANNEL_APPROVALS,
  type NotificationAlert,
} from "../../liveNotifications";
import { Button, Card, Textarea, cn } from "../../ui";
import type { Engine } from "../connection";
import { ChatAvatar } from "../roster/ChatAvatar";
import { openNotificationTarget } from "./notificationOpen";
import {
  loadNotificationChoices,
  NotificationProblem,
  sendNotificationResponse,
  type NotificationChoice,
  type NotificationResponse,
} from "./notificationReply";
import { useSendOnEnter } from "./useSendOnEnter";

/** What an alert is. */
interface Kind {
  readonly label: PlainKey;
  /**
   * What the engine calls it, in the language it sends to this device, which
   * may be another than the app shows now.
   */
  readonly tags: readonly string[];
}

const INBOX: Kind = { label: "notifications.kind.inbox", tags: [] };
const NEW_MESSAGE: Kind = { label: "notifications.kind.message", tags: [] };
const NEW_REPLY: Kind = { label: "notifications.kind.reply", tags: [] };
const ANSWER_NEEDED: Kind = {
  label: "notifications.kind.answer",
  tags: ["Answer needed", "답변 필요"],
};
const APPROVAL_NEEDED: Kind = {
  label: "notifications.kind.approval",
  tags: ["Approval needed", "승인 필요"],
};
const SCHEDULED: Kind = {
  label: "notifications.kind.scheduled",
  tags: ["Scheduled", "예약"],
};

/** How long the engine has to answer before the card can be used again. */
const LIMIT_MS = 15_000;

interface BannerProps {
  readonly alert: NotificationAlert;
  /** Bound to `alert`, as `hold` is: neither affects a newer one. */
  readonly dismiss: () => void;
  /** Keeps this alert in place while newer ones wait behind it. */
  readonly hold: (held: boolean) => void;
  /** The chat's bots, the lead first; empty while they are not known. */
  readonly names: readonly string[];
  readonly botIds: readonly number[];
  /** It is about a post in a friend or group chat, not a bot's question. */
  readonly friends?: boolean;
  readonly engine: Pick<Engine, "key" | "send" | "status">;
  /** Whether `key` is still this browser's pairing, also after unmounting. */
  readonly isCurrent: (key: string) => boolean;
}

/** What the quick actions opened: a field, or one question's choices. */
type Panel =
  | "write"
  | {
      readonly requestId: string;
      readonly choices: readonly NotificationChoice[];
    };

/**
 * What an alert is, who it is from and what it says. The engine also ends the
 * title with the first, for notifications that have no line for it, and
 * repeats it where it has no text to show.
 */
function headingOf(
  { kind, approval, scheduled, title, body, session_id }: NotificationAlert,
  friends: boolean,
) {
  const { label, tags } = friends
    ? NEW_MESSAGE
    : session_id === "inbox"
      ? INBOX
      : kind === "answer_needed"
        ? approval === true
          ? APPROVAL_NEEDED
          : ANSWER_NEEDED
        : scheduled === true
          ? SCHEDULED
          : NEW_REPLY;
  const suffix = tags
    .map((tag) => ` · ${tag}`)
    .find((end) => title.endsWith(end));
  return {
    label,
    name: suffix === undefined ? title : title.slice(0, -suffix.length),
    body: tags.includes(body) ? null : body,
  };
}

/** Takes the focus only from a control that has just gone. */
function takeFocus(node: HTMLElement | null) {
  if (document.activeElement === document.body) {
    node?.focus({ preventScroll: true });
  }
}

/** A quick action. It keeps the focus while it is busy. */
function Action({
  busy,
  className,
  onClick,
  ...props
}: Omit<ComponentProps<typeof Button>, "aria-disabled" | "size" | "variant"> & {
  readonly busy: boolean;
}) {
  return (
    <Button
      variant="secondary"
      size="sm"
      aria-disabled={busy || undefined}
      className={cn(
        "aria-disabled:cursor-not-allowed aria-disabled:opacity-50",
        className,
      )}
      onClick={busy ? undefined : onClick}
      {...props}
    />
  );
}

/**
 * In an HTTP tab and in an open phone app, where the system shows no push.
 * The latest alert floats under the chat header until dismissed:
 * at the right, or across a phone, where the header is up to 64px tall with
 * its status on a line of its own. All of its text opens the chat; the
 * dismiss button and the quick actions lie beside that, not inside it.
 */
export function NotificationBanner(props: BannerProps) {
  const { alert } = props;
  // A draft belongs to one alert, also when the next one reads the same.
  const [shown, setShown] = useState({ alert, turn: 0 });
  if (shown.alert !== alert) {
    setShown({ alert, turn: shown.turn + 1 });
  }
  return (
    <div
      className="
        pointer-events-none absolute inset-x-0 top-16 z-overlay flex justify-end
        edge-top edge-right edge-left px-3 pt-1
        sm:top-20 sm:px-6 sm:pt-0
      "
    >
      <AlertCard key={shown.turn} {...props} />
    </div>
  );
}

function AlertCard({
  alert,
  dismiss,
  hold,
  names,
  botIds,
  friends = false,
  engine,
  isCurrent,
}: BannerProps) {
  const t = useT();
  const id = useId();
  const summaryId = `${id}-summary`;
  const problemId = `${id}-problem`;
  const { label, name, body } = headingOf(alert, friends);
  const { question } = alert;
  const inbox = alert.session_id === "inbox";
  const asks = !inbox && !friends && alert.kind === "answer_needed";
  const Icon = inbox
    ? Inbox
    : asks
      ? alert.approval === true
        ? ShieldAlert
        : CircleQuestionMark
      : alert.scheduled === true
        ? Clock
        : MessageCircle;

  const [panel, setPanel] = useState<Panel | null>(null);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState<"loading" | "sending" | null>(null);
  const [problem, setProblem] = useState<NotificationProblem | null>(null);
  const [cancelled, setCancelled] = useState(false);

  // A newer alert waits for what is being written, sent or reported here.
  const held = panel !== null || busy !== null || problem !== null;
  useEffect(() => {
    hold(held);
  }, [hold, held]);

  // While it goes out nothing closes the card, so a failure is always seen
  // and the draft is still there.
  const sending = busy === "sending";
  /** Runs `task`; past the limit it has failed, and what it brings is late. */
  const run = <T,>(
    kind: "loading" | "sending",
    late: PlainKey,
    task: (inTime: () => boolean) => Promise<T>,
    done: (value: T) => void,
  ) => {
    let open = true;
    const settle = (then: () => void) => {
      if (!open) return;
      open = false;
      clearTimeout(limit);
      then();
    };
    const fail = (reason: NotificationProblem) => {
      settle(() => {
        setBusy(null);
        setProblem(reason);
      });
    };
    const limit = setTimeout(() => {
      fail(new NotificationProblem(late));
    }, LIMIT_MS);
    setBusy(kind);
    setProblem(null);
    void task(() => open).then(
      (value) => {
        settle(() => {
          done(value);
        });
      },
      (error: unknown) => {
        fail(
          error instanceof NotificationProblem
            ? error
            : new NotificationProblem("notifications.problem.unknown"),
        );
      },
    );
  };
  const respond = (response: NotificationResponse) => {
    if (busy !== null) return;
    run(
      "sending",
      // An answer may have arrived all the same; a reply has not.
      response.type === "reply"
        ? "notifications.problem.replyLate"
        : "notifications.problem.answerLate",
      // Too late to be reported is too late to be sent.
      (inTime) =>
        sendNotificationResponse(
          engine,
          alert,
          response,
          () => inTime() && isCurrent(engine.key),
        ),
      // It stays busy: the draft goes away with this alert.
      dismiss,
    );
  };
  const choose = (requestId: string) => {
    run(
      "loading",
      "notifications.problem.choices",
      () => loadNotificationChoices(engine.key, alert, requestId),
      (choices) => {
        setBusy(null);
        setPanel({ requestId, choices });
      },
    );
  };
  const openChat = () => {
    if (sending) return;
    dismiss();
    openNotificationTarget(alert);
  };

  const blank = draft.trim() === "";
  const send = () => {
    if (blank) return;
    respond(
      question === undefined
        ? { type: "reply", text: draft }
        : { type: "answer", request_id: question.request_id, text: draft },
    );
  };
  const enter = useSendOnEnter(send);
  const cancelOnEscape = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    if (sending) return;
    setPanel(null);
    setDraft("");
    setProblem(null);
    setCancelled(true);
  };

  const write = (text: string) => (
    <Action
      busy={busy !== null}
      autoFocus={cancelled}
      onClick={() => {
        setPanel("write");
      }}
    >
      {text}
    </Action>
  );
  const actions = () => {
    if (alert.kind === "reply_finished") return write(t("notifications.reply"));
    switch (question?.mode) {
      case "text":
        return write(t("notifications.answer"));
      case "boolean":
        return [true, false].map((value) => (
          <Action
            key={String(value)}
            busy={busy !== null}
            className="min-w-16"
            onClick={() => {
              respond({
                type: "answer",
                request_id: question.request_id,
                value,
              });
            }}
          >
            {t(value ? "notifications.yes" : "notifications.no")}
          </Action>
        ));
      case "choice":
        return (
          <Action
            busy={busy !== null}
            autoFocus={cancelled}
            onClick={() => {
              choose(question.request_id);
            }}
          >
            {t("notifications.choose")}
            {busy !== null ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-4 sign-in-spinner"
              />
            ) : null}
          </Action>
        );
      default:
        // An approval is decided where all of it can be read, as is what a
        // hidden chat asks.
        return (
          <Action busy={false} onClick={openChat}>
            {t(
              alert.approval === true || alert.session_id === CHANNEL_APPROVALS
                ? "notifications.review"
                : "notifications.openInChat",
            )}
          </Action>
        );
    }
  };

  return (
    <Card
      className="
        pointer-events-auto relative w-full bg-surface-raised shadow-md
        motion-safe:animate-rise-in
        sm:notification-width
      "
    >
      <Button
        variant="ghost"
        className="
          w-full flex-col items-stretch justify-start gap-2 rounded-xl p-3
          text-left font-normal whitespace-normal text-foreground
          aria-disabled:cursor-default
          aria-disabled:hover:bg-transparent
        "
        aria-disabled={sending || undefined}
        onClick={openChat}
      >
        <span className="sr-only">
          {t(
            inbox
              ? "notifications.openInbox"
              : alert.session_id === CHANNEL_APPROVALS
                ? "notifications.openChannelApprovals"
                : "notifications.openChat",
          )}
        </span>{" "}
        <span
          id={summaryId}
          role="status"
          className="flex min-w-0 flex-col gap-2"
        >
          <span
            className={cn(
              "flex items-center gap-1 pr-10 text-xs font-medium",
              asks ? "text-warning" : "text-muted-foreground",
            )}
          >
            <Icon aria-hidden="true" className="size-4 shrink-0" />
            {t(label)}
          </span>{" "}
          <span
            className={cn(
              "flex min-w-0 gap-3",
              body === null ? "items-center" : "items-start",
            )}
          >
            {names.length > 0 ? (
              <ChatAvatar names={names} botIds={botIds} large />
            ) : (
              <span
                aria-hidden="true"
                className="
                  flex h-10 w-10 shrink-0 items-center justify-center
                  rounded-full bg-accent text-muted-foreground
                "
              >
                <MessageCircle className="size-5" />
              </span>
            )}
            <span className="min-w-0 flex-1">
              <span
                className="
                  block truncate text-base font-semibold
                  pointer-coarse:pr-8
                "
              >
                {name}
              </span>{" "}
              {body === null ? null : (
                <span
                  className={cn(
                    "text-sm wrap-anywhere break-keep text-muted-foreground",
                    // What is answered right here is read in full first.
                    question === undefined && "line-clamp-3",
                  )}
                >
                  {body}
                </span>
              )}
            </span>
          </span>
        </span>
      </Button>
      <Button
        variant="ghost"
        size="icon"
        aria-label={t("notifications.dismiss")}
        className="
          absolute top-1 right-1
          aria-disabled:cursor-not-allowed aria-disabled:opacity-50
          pointer-coarse:top-0 pointer-coarse:right-0
        "
        aria-disabled={sending || undefined}
        onClick={sending ? undefined : dismiss}
      >
        <X aria-hidden="true" className="size-4" />
      </Button>

      {inbox ? null : panel === null ? (
        // Level with the name, beside the avatar's column.
        <div
          role="group"
          aria-label={t("notifications.quickActions")}
          aria-describedby={summaryId}
          className="flex flex-wrap gap-2 pr-3 pb-3 pl-16"
        >
          {actions()}
        </div>
      ) : panel === "write" ? (
        <form
          className="flex items-end gap-2 px-3 pb-3"
          onSubmit={(event) => {
            event.preventDefault();
            send();
          }}
        >
          <Textarea
            className="bg-background"
            autoFocus
            aria-label={
              question === undefined
                ? t("notifications.replyTo", { name })
                : t("notifications.yourAnswer")
            }
            aria-describedby={problem === null ? summaryId : problemId}
            aria-invalid={problem !== null}
            placeholder={t(
              question === undefined
                ? "notifications.reply"
                : "notifications.yourAnswer",
            )}
            readOnly={sending}
            value={draft}
            onChange={(event) => {
              setDraft(event.currentTarget.value);
              setProblem(null);
            }}
            {...enter}
            onKeyDown={(event) => {
              cancelOnEscape(event);
              enter.onKeyDown(event);
            }}
          />
          <Button
            type="submit"
            size="icon"
            aria-label={t("notifications.send")}
            disabled={sending || blank}
            className="
              mb-1
              pointer-coarse:mb-0
            "
            onMouseDown={(event) => {
              // Keeps the field focused, and a phone's keyboard open.
              event.preventDefault();
            }}
          >
            {sending ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-4 sign-in-spinner"
              />
            ) : (
              <ArrowUp aria-hidden="true" className="size-4" />
            )}
          </Button>
        </form>
      ) : (
        <div
          ref={takeFocus}
          role="group"
          aria-label={t("notifications.choices")}
          aria-describedby={summaryId}
          tabIndex={-1}
          className="
            flex notification-choices flex-col gap-1 overflow-y-auto
            overscroll-contain px-3 pt-1 pb-3
            focus-visible:outline-none
          "
          onKeyDown={cancelOnEscape}
        >
          {panel.choices.map((choice) => (
            <Action
              key={choice.id}
              busy={sending}
              className="justify-start py-2 text-left whitespace-normal"
              onClick={(event) => {
                // The second click of a double click on the button these
                // replaced picks nothing.
                if (event.detail > 1) return;
                respond({
                  type: "answer",
                  request_id: panel.requestId,
                  option: choice.id,
                });
              }}
            >
              <span className="min-w-0 wrap-anywhere">{choice.label}</span>
            </Action>
          ))}
        </div>
      )}
      {problem === null ? null : (
        <p
          id={problemId}
          role="alert"
          className="px-3 pb-3 text-xs wrap-anywhere text-destructive"
        >
          {problem.text()}
        </p>
      )}
    </Card>
  );
}
