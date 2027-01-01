import { Copy } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { dateFormat, t, type PlainKey } from "../../i18n";
import {
  Badge,
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  Textarea,
  useSettingsTarget,
} from "../../ui";
import { displayLabels } from "../labels";
import { APP_INBOX_ID, botPanelHref, CONNECTED_APPS_ID } from "./botPanels";
import * as api from "./connect";
import { Announcer, Confirm } from "./McpPage";
import { Problem } from "./Problem";
import { ScopeChecks } from "./ScopeChecks";

/** Texts longer than this many characters start out cut. */
const LONG_TEXT = 600;

const when = dateFormat({ dateStyle: "medium", timeStyle: "short" });

/**
 * Sends one change and shows the state the engine answers with, announcing
 * `done`; resolves to why it failed, or null when it did not.
 */
type Change = (
  change: api.ConnectChange,
  done: string,
) => Promise<PlainKey | null>;

function failureOf(code: string): PlainKey {
  switch (code) {
    case "invalid":
      return "connect.problem.refused";
    case "conflict":
      return "connect.problem.changed";
    case "limited":
      return "connect.problem.limited";
    case "forbidden":
    case "unauthorized":
      return "connect.problem.access";
    default:
      return "connect.problem.unconfirmed";
  }
}

function lengthProblem(value: string): string | null {
  return api.bytes(value.trim()) > api.MAX_TEXT_BYTES
    ? t("connect.tooLong", { size: String(api.MAX_TEXT_BYTES) })
    : null;
}

/** One change at a time of a row or form, with its outcome. */
function useRun(change: Change) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const run = (
    request: api.ConnectChange,
    done: string,
    onDone?: () => void,
  ) => {
    setBusy(true);
    setProblem(null);
    void change(request, done).then((failure) => {
      setBusy(false);
      setProblem(failure);
      if (failure === null) onDone?.();
    });
  };
  return { busy, problem, run };
}

/** What a row opened below itself; Escape closes it instead of Settings. */
function Panel({
  id,
  label,
  onClose,
  children,
}: {
  readonly id: string;
  readonly label: string;
  readonly onClose: () => void;
  readonly children: ReactNode;
}) {
  return (
    <div
      id={id}
      role="group"
      aria-label={label}
      data-settings-escape=""
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.nativeEvent.isComposing) {
          event.preventDefault();
          onClose();
        }
      }}
      className="mx-3 mb-2 flex flex-col gap-3 rounded-lg bg-surface-sunken p-3"
    >
      {children}
    </div>
  );
}

function TextField({
  label,
  value,
  problem,
  readOnly,
  onChange,
}: {
  readonly label: string;
  readonly value: string;
  readonly problem: string | null;
  /** Read-only, not disabled, while it is sent: the focus stays put. */
  readonly readOnly: boolean;
  readonly onChange: (value: string) => void;
}) {
  const id = useId();
  const noteId = useId();
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium text-foreground">
        {label}
      </label>
      <Textarea
        id={id}
        value={value}
        readOnly={readOnly}
        autoComplete="off"
        aria-invalid={problem !== null}
        aria-describedby={problem === null ? undefined : noteId}
        rows={3}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
      {problem === null ? null : (
        <p id={noteId} role="alert" className="text-xs text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}

/** Submit and, where the form can be left, Cancel. */
function FormButtons({
  submit,
  disabled,
  onCancel,
}: {
  readonly submit: string;
  readonly disabled: boolean;
  readonly onCancel?: (() => void) | undefined;
}) {
  return (
    <div className="flex flex-wrap gap-2">
      <Button type="submit" size="sm" disabled={disabled}>
        {submit}
      </Button>
      {onCancel === undefined ? null : (
        <Button variant="outline" size="sm" onClick={onCancel}>
          {t("connect.cancel")}
        </Button>
      )}
    </div>
  );
}

/** A form of one text; a refused text stays in the field. */
function TextForm({
  label,
  submit,
  change,
  request,
  done,
  onDone,
  onCancel,
}: {
  readonly label: string;
  readonly submit: string;
  readonly change: Change;
  readonly request: (text: string) => api.ConnectChange;
  readonly done: string;
  readonly onDone?: (() => void) | undefined;
  readonly onCancel?: (() => void) | undefined;
}) {
  const [value, setValue] = useState("");
  const { busy, problem, run } = useRun(change);
  const text = value.trim();
  const tooLong = lengthProblem(value);
  return (
    <form
      noValidate
      aria-busy={busy}
      onSubmit={(event) => {
        event.preventDefault();
        if (busy || text === "" || tooLong !== null) return;
        run(request(text), done, () => {
          setValue("");
          onDone?.();
        });
      }}
      className="flex flex-col gap-2"
    >
      <TextField
        label={label}
        value={value}
        problem={tooLong}
        readOnly={busy}
        onChange={setValue}
      />
      <Problem>{problem === null ? null : t(problem)}</Problem>
      <FormButtons
        submit={submit}
        disabled={busy || text === "" || tooLong !== null}
        onCancel={onCancel}
      />
    </form>
  );
}

/** Plain text, cut at first when it is long; `full` shows all of it. */
function LongText({
  text,
  full = false,
}: {
  readonly text: string;
  readonly full?: boolean | undefined;
}) {
  const [all, setAll] = useState(false);
  const long = text.length > LONG_TEXT && !full;
  return (
    <>
      <p
        className="
          max-w-full text-sm wrap-break-word whitespace-pre-wrap text-foreground
          select-text
        "
      >
        {long && !all ? `${text.slice(0, LONG_TEXT).trimEnd()}…` : text}
      </p>
      {long ? (
        <Button
          variant="ghost"
          size="sm"
          aria-expanded={all}
          onClick={() => {
            setAll((shown) => !shown);
          }}
        >
          {all ? t("connect.item.showLess") : t("connect.item.showAll")}
        </Button>
      ) : null}
    </>
  );
}

/**
 * One connected app: when it was last used, and under "Manage" its
 * permissions (each saved at once, never beyond what was allowed when it
 * connected), a message to it, and disconnecting, which asks first.
 */
function GrantRow({
  grant,
  name,
  change,
  onGone,
}: {
  readonly grant: api.Grant;
  /** The app's name, told apart from others with the same one. */
  readonly name: string;
  readonly change: Change;
  /** Called once it is disconnected, for the focus the row held. */
  readonly onGone: () => void;
}) {
  const panelId = useId();
  const opener = useRef<HTMLButtonElement>(null);
  /** The newest permission change; only its outcome shows. */
  const newest = useRef(0);
  const [open, setOpen] = useState(false);
  const [leaving, setLeaving] = useState(false);
  /** The permissions being saved; null while the saved ones show. */
  const [wanted, setWanted] = useState<readonly string[] | null>(null);
  const [refused, setRefused] = useState<PlainKey | null>(null);
  const { busy, problem, run } = useRun(change);
  const current = wanted ?? grant.scopes;
  const used =
    grant.lastUsedMs === null
      ? t("connect.app.unused")
      : t("connect.app.used", { time: when(grant.lastUsedMs) });
  // Whether it can chat and gets private information shows without opening
  // the row. An app allowed less under the same permission before has it off
  // until turned on.
  const mayChat = grant.allowedScopes.includes(api.CHAT);
  const facts = [
    current.includes(api.CHAT)
      ? t("connect.app.chat.on")
      : mayChat
        ? t("connect.app.chat.off")
        : t("connect.app.chat.never"),
    used,
  ];
  if (grant.allowedScopes.includes(api.KNOWLEDGE)) {
    facts.push(
      current.includes(api.KNOWLEDGE)
        ? t("connect.app.knowledge.on")
        : t("connect.app.knowledge.off"),
    );
  }

  const close = () => {
    setOpen(false);
    setLeaving(false);
    opener.current?.focus();
  };

  const allow = (next: string[]) => {
    newest.current += 1;
    const mine = newest.current;
    const turnsOn = (scope: string) =>
      next.includes(scope) && !current.includes(scope);
    setWanted(next);
    setRefused(null);
    void change(
      {
        op: "permissions",
        id: grant.id,
        scopes: next,
        ...(turnsOn(api.KNOWLEDGE) ? { enable_knowledge: true } : {}),
        ...(turnsOn(api.CHAT) ? { enable_chat: true } : {}),
      },
      t("connect.app.permissions.saved"),
    ).then((failure) => {
      if (mine !== newest.current) return;
      setWanted(null);
      setRefused(failure);
    });
  };

  return (
    <li>
      <SettingsRow
        label={name}
        description={facts.join(" · ")}
        control={
          <Button
            ref={opener}
            size="sm"
            variant="secondary"
            aria-label={t("connect.app.manageOf", { app: name })}
            aria-expanded={open}
            aria-controls={open ? panelId : undefined}
            onClick={() => {
              if (open) close();
              else setOpen(true);
            }}
          >
            {t("connect.app.manage")}
          </Button>
        }
      />
      {open ? (
        <Panel
          id={panelId}
          label={t("connect.app.settings", { app: name })}
          onClose={close}
        >
          {mayChat ? null : (
            <p className="text-sm text-foreground">
              {t("connect.app.reconnect")}
            </p>
          )}
          {grant.allowedScopes.length === 0 ? null : (
            <div
              role="group"
              aria-label={t("connect.app.permissions", { app: name })}
              className="flex flex-col items-start"
            >
              <ScopeChecks
                scopes={grant.allowedScopes}
                allowed={current}
                onChange={allow}
              />
            </div>
          )}
          <Problem>{refused === null ? null : t(refused)}</Problem>
          {grant.scopes.includes("messages:read") ? (
            <TextForm
              label={t("connect.app.message", { app: name })}
              submit={t("connect.app.message.send")}
              change={change}
              request={(text) => ({ op: "send", grant_id: grant.id, text })}
              done={t("connect.app.message.sent")}
            />
          ) : null}
          {leaving ? (
            <Confirm
              question={t("connect.app.disconnect.question", { app: name })}
              confirm={t("connect.app.disconnect.confirm")}
              keep={t("connect.app.disconnect.keep")}
              destructive
              busy={busy}
              onConfirm={() => {
                run(
                  { op: "disconnect", id: grant.id },
                  t("connect.app.disconnected", { app: name }),
                  onGone,
                );
              }}
              onKeep={() => {
                setLeaving(false);
                opener.current?.focus();
              }}
            />
          ) : (
            <div>
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  setLeaving(true);
                }}
              >
                {t("connect.app.disconnect")}
              </Button>
            </div>
          )}
          <Problem>{problem === null ? null : t(problem)}</Problem>
        </Panel>
      ) : null}
    </li>
  );
}

/**
 * What an item is, with the name of its app. Questions and answers are from
 * before apps could chat with the bot; newer ones are in that chat.
 */
const KINDS = {
  message: "connect.item.message",
  reply: "connect.item.reply",
  question: "connect.item.question",
  answer: "connect.item.answer",
  information: "connect.item.information",
  task: "connect.item.task",
  outgoing: "connect.item.outgoing",
} as const;

function itemTitle(kind: string, app: string): string {
  return Object.hasOwn(KINDS, kind)
    ? t(KINDS[kind as keyof typeof KINDS], { app })
    : `${kind} ${app}`;
}

function StatusBadge({ item }: { readonly item: api.Item }) {
  switch (item.status) {
    case "pending":
      return <Badge variant="warning">{t("connect.status.pending")}</Badge>;
    case "done":
      return <Badge variant="success">{t("connect.status.done")}</Badge>;
    case "declined":
      return (
        <Badge variant="secondary">
          {item.kind === "task"
            ? t("connect.status.declined")
            : t("connect.status.dismissed")}
        </Badge>
      );
    default:
      return null;
  }
}

/**
 * One message, question, task request, or piece of information of an app,
 * or an answer to it. Nothing here acts by itself: the owner replies or
 * dismisses it. A reply is offered only while the app is allowed to read it,
 * and never to information, which is only there to be read.
 */
function ItemRow({
  item,
  app,
  scopes,
  original,
  change,
}: {
  readonly item: api.Item;
  readonly app: string;
  /** The current permissions of its app. */
  readonly scopes: readonly string[];
  /** The text it answers, while that is still listed. */
  readonly original: string | undefined;
  readonly change: Change;
}) {
  const row = useRef<HTMLLIElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const panelId = useId();
  const [open, setOpen] = useState(false);
  const { busy, problem, run } = useRun(change);
  const pending = item.status === "pending";
  const task = item.kind === "task";
  const information = item.kind === "information";
  const replyable =
    !information && scopes.includes(task ? "tasks:read" : "messages:read");
  const expanded = open && pending && replyable;

  const close = () => {
    setOpen(false);
    opener.current?.focus();
  };
  // Its buttons leave once it is handled: keep the focus on the item.
  const handled = () => {
    setOpen(false);
    row.current?.focus();
  };

  return (
    <li
      ref={row}
      tabIndex={-1}
      aria-labelledby={titleId}
      className="
        rounded-xl
        focus:outline-none
      "
    >
      <SettingsRow
        label={<span id={titleId}>{itemTitle(item.kind, app)}</span>}
        description={when(item.createdMs)}
        control={<StatusBadge item={item} />}
      />
      <div className="flex flex-col items-start gap-2 px-3 pb-2">
        {original === undefined ? null : (
          <p className="max-w-full truncate text-xs text-muted-foreground">
            {t("connect.item.inReplyTo", {
              text: original.slice(0, LONG_TEXT),
            })}
          </p>
        )}
        <LongText text={item.text} full={expanded} />
        {pending && !information && !replyable ? (
          <p className="text-sm text-muted-foreground">
            {t("connect.item.noReply")}
          </p>
        ) : null}
        {pending ? (
          <div className="flex flex-wrap gap-2">
            {replyable ? (
              <Button
                ref={opener}
                variant="secondary"
                size="sm"
                aria-describedby={titleId}
                aria-expanded={expanded}
                aria-controls={expanded ? panelId : undefined}
                disabled={busy}
                onClick={() => {
                  setOpen(!expanded);
                }}
              >
                {t("connect.reply")}
              </Button>
            ) : null}
            <Button
              variant="ghost"
              size="sm"
              aria-describedby={titleId}
              disabled={busy}
              onClick={() => {
                run(
                  { op: "dismiss", id: item.id },
                  task ? t("connect.decline.done") : t("connect.dismiss.done"),
                  handled,
                );
              }}
            >
              {task ? t("connect.decline") : t("connect.dismiss")}
            </Button>
          </div>
        ) : null}
        <Problem>{problem === null ? null : t(problem)}</Problem>
      </div>
      {expanded ? (
        <Panel id={panelId} label={t("connect.reply")} onClose={close}>
          <TextForm
            label={
              task
                ? t("connect.result.for", { app })
                : t("connect.reply.to", { app })
            }
            submit={task ? t("connect.result.send") : t("connect.reply.send")}
            change={change}
            request={(text) => ({ op: "reply", id: item.id, text })}
            done={task ? t("connect.result.sent") : t("connect.reply.sent")}
            onDone={handled}
            onCancel={close}
          />
        </Panel>
      ) : null}
    </li>
  );
}

/**
 * On a bot's settings page: the apps connected to this bot over the engine's
 * MCP server. It shows the one URL an app is given (the bot is chosen when
 * signing in there), each connected app with its permissions, and what the
 * apps sent. What an app says to the bot is in their chat, not here. Loaded
 * when shown and on "Refresh"; every change answers with the new state.
 * Requests run one after another, so an older answer never replaces a newer
 * one. Mount it anew for another bot. Nothing shows on an engine without
 * connected apps, nor an inbox without one, unless a link or search opened
 * that part: then its place says why it is not there.
 */
export function ConnectedApps({
  engineKey,
  botId,
}: {
  readonly engineKey: string;
  readonly botId: number;
}) {
  const [state, setState] = useState<api.ConnectState | null>(null);
  /** The error code of the newest load, if it failed. */
  const [failure, setFailure] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);
  const [copy, setCopy] = useState<"idle" | "copied" | "refused">("idle");
  /** The newest request; the next one waits for it. It never rejects. */
  const queue = useRef<Promise<string | null>>(Promise.resolve(null));
  const refresh = useRef<HTMLButtonElement>(null);
  const targetId = useSettingsTarget()?.id;

  /** Resolves to the error code of a failed request, else to null. */
  const send = useCallback(
    (change: api.ConnectChange, done: string | null) => {
      const result = queue.current
        .then(() => api.changeConnect(engineKey, botId, change))
        .then(
          (next) => {
            setState(next);
            setFailure(null);
            setNote(done);
            return null;
          },
          (error: unknown) =>
            error instanceof api.RequestError ? error.code : "unavailable",
        );
      queue.current = result;
      return result;
    },
    [engineKey, botId],
  );

  useEffect(() => {
    void send({ op: "get" }, null).then(setFailure);
  }, [send]);

  const reload = () => {
    void send({ op: "get" }, t("connect.apps.refreshed")).then(setFailure);
  };
  const change: Change = async (request, done) => {
    const code = await send(request, done);
    if (code === "invalid" && request.op === "permissions") {
      // This page was out of date: show what is really allowed.
      setFailure(await send({ op: "get" }, null));
      return "connect.app.permissions.changed";
    }
    return code === null ? null : failureOf(code);
  };

  if (state === null) {
    const inboxOpened = targetId === APP_INBOX_ID;
    if (failure === "not_found") {
      return !inboxOpened && targetId !== CONNECTED_APPS_ID ? null : (
        <SettingsSection id={targetId} title={t("connect.apps")}>
          <SettingsGroup>
            <SettingsRow label={t("connect.apps.unsupported")} control={null} />
          </SettingsGroup>
        </SettingsSection>
      );
    }
    return (
      <SettingsSection
        id={CONNECTED_APPS_ID}
        href={botPanelHref(botId, CONNECTED_APPS_ID)}
        title={t("connect.apps")}
        busy={failure === null}
      >
        <SettingsGroup>
          <SettingsRow
            // While it loads, the inbox itself may still come.
            id={failure !== null && inboxOpened ? APP_INBOX_ID : undefined}
            label={
              failure === null ? (
                t("connect.apps.loading")
              ) : (
                <span role="alert">{t("connect.apps.failed")}</span>
              )
            }
            control={
              failure === null ? null : (
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label={t("connect.apps.retry")}
                  onClick={reload}
                >
                  {t("connect.retry")}
                </Button>
              )
            }
          />
        </SettingsGroup>
      </SettingsSection>
    );
  }

  const { url, grants, items } = state;
  const names = displayLabels(grants, ({ clientName }) =>
    api.appLabel(clientName),
  );
  const scopesOf = new Map(grants.map((grant) => [grant.id, grant.scopes]));
  const texts = new Map(items.map((item) => [item.id, item.text]));
  // Browsers offer the clipboard only on HTTPS or localhost.
  const canCopy = window.isSecureContext && "clipboard" in navigator;

  return (
    <>
      <SettingsSection
        id={CONNECTED_APPS_ID}
        href={botPanelHref(botId, CONNECTED_APPS_ID)}
        title={t("connect.apps")}
      >
        <SettingsGroup>
          <SettingsRow
            label={t("connect.url")}
            description={
              url === null ? (
                t("connect.url.insecure")
              ) : (
                <>
                  <code className="break-all text-foreground select-all">
                    {url}
                  </code>
                  {copy === "refused" ? (
                    <span role="alert"> {t("connect.url.refused")}</span>
                  ) : null}
                </>
              )
            }
            control={
              url === null || !canCopy ? null : (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    navigator.clipboard.writeText(url).then(
                      () => {
                        setCopy("copied");
                        setNote(t("connect.url.copied.note"));
                      },
                      () => {
                        setCopy("refused");
                      },
                    );
                  }}
                >
                  <Copy aria-hidden="true" className="size-4" />
                  {copy === "copied"
                    ? t("connect.url.copied")
                    : t("connect.url.copy")}
                </Button>
              )
            }
          />
          <SettingsRow
            label={
              grants.length === 0
                ? t("connect.apps.none")
                : t("connect.apps.count", { count: grants.length })
            }
            description={
              failure === null ? undefined : (
                <span role="alert">{t("connect.apps.refreshFailed")}</span>
              )
            }
            control={
              <Button
                ref={refresh}
                size="sm"
                variant="secondary"
                aria-label={t("connect.apps.refresh")}
                onClick={reload}
              >
                {t("connect.refresh")}
              </Button>
            }
          />
        </SettingsGroup>
        {grants.length === 0 ? null : (
          <SettingsGroup>
            <ul aria-label={t("connect.apps")} className="flex flex-col">
              {grants.map((grant) => (
                <GrantRow
                  key={grant.id}
                  grant={grant}
                  name={names.get(grant.id) ?? api.appLabel(grant.clientName)}
                  change={change}
                  onGone={() => {
                    refresh.current?.focus();
                  }}
                />
              ))}
            </ul>
          </SettingsGroup>
        )}
        <Announcer note={note} />
      </SettingsSection>
      {grants.length === 0 && targetId !== APP_INBOX_ID ? null : (
        <SettingsSection
          id={APP_INBOX_ID}
          href={botPanelHref(botId, APP_INBOX_ID)}
          title={t("connect.inbox")}
        >
          <SettingsGroup>
            {items.length === 0 ? (
              <SettingsRow
                label={
                  grants.length === 0
                    ? t("connect.inbox.noApps")
                    : t("connect.inbox.empty")
                }
                control={null}
              />
            ) : (
              <ul
                aria-label={t("connect.inbox")}
                className="flex flex-col gap-2"
              >
                {items.map((item) => (
                  <ItemRow
                    key={item.id}
                    item={item}
                    app={names.get(item.grantId) ?? t("connect.app.gone")}
                    scopes={scopesOf.get(item.grantId) ?? []}
                    original={
                      item.replyTo === null
                        ? undefined
                        : texts.get(item.replyTo)
                    }
                    change={change}
                  />
                ))}
              </ul>
            )}
          </SettingsGroup>
        </SettingsSection>
      )}
    </>
  );
}
