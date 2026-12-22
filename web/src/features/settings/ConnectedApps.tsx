import { Copy } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  Badge,
  Button,
  Checkbox,
  Input,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  Textarea,
} from "../../ui";
import { displayLabels } from "../labels";
import * as api from "./connect";
import { Announcer, Confirm } from "./McpPage";
import { Problem } from "./Problem";

/** The DOM IDs Settings search jumps to. */
export const CONNECTED_APPS_ID = "connected-apps";
export const APP_SHARING_ID = "app-sharing";

/** Texts longer than this many characters start out cut. */
const LONG_TEXT = 600;

const when = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/**
 * Sends one change and shows the state the engine answers with, announcing
 * `done`; resolves to why it failed, or null when it did not.
 */
type Change = (
  change: api.ConnectChange,
  done: string,
) => Promise<string | null>;

function failureText(code: string): string {
  switch (code) {
    case "invalid":
      return "The engine refused this. Leave out passwords, keys, and other secrets, and refresh in case something changed.";
    case "conflict":
      return "Something changed first. Refresh and try again.";
    case "limited":
      return "A limit was reached. Remove something you no longer need, or wait a moment and try again.";
    case "forbidden":
    case "unauthorized":
      return "This device can no longer change connected apps.";
    default:
      return "Could not reach the engine. Refresh to see whether the change was made.";
  }
}

function lengthProblem(value: string, max: number): string | null {
  return api.bytes(value.trim()) > max
    ? `Use a shorter text, up to ${String(max)} bytes.`
    : null;
}

/** One change at a time of a row or form, with its outcome. */
function useRun(change: Change) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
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
  help,
  value,
  problem,
  multiline = false,
  readOnly,
  onChange,
}: {
  readonly label: string;
  readonly help?: string | undefined;
  readonly value: string;
  readonly problem: string | null;
  readonly multiline?: boolean | undefined;
  /** Read-only, not disabled, while it is sent: the focus stays put. */
  readonly readOnly: boolean;
  readonly onChange: (value: string) => void;
}) {
  const id = useId();
  const noteId = useId();
  const field = {
    id,
    value,
    readOnly,
    autoComplete: "off",
    "aria-invalid": problem !== null,
    "aria-describedby":
      problem === null && help === undefined ? undefined : noteId,
  };
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium text-foreground">
        {label}
      </label>
      {multiline ? (
        <Textarea
          {...field}
          rows={3}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      ) : (
        <Input
          {...field}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      )}
      {problem !== null ? (
        <p
          key="problem"
          id={noteId}
          role="alert"
          className="text-xs text-destructive"
        >
          {problem}
        </p>
      ) : help === undefined ? null : (
        <p key="help" id={noteId} className="text-xs text-muted-foreground">
          {help}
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
          Cancel
        </Button>
      )}
    </div>
  );
}

/** A form of one text; a refused text stays in the field. */
function TextForm({
  label,
  help,
  submit,
  max,
  multiline,
  change,
  request,
  done,
  onDone,
  onCancel,
}: {
  readonly label: string;
  readonly help?: string | undefined;
  readonly submit: string;
  /** The longest text, in UTF-8 bytes. */
  readonly max: number;
  readonly multiline?: boolean | undefined;
  readonly change: Change;
  readonly request: (text: string) => api.ConnectChange;
  readonly done: string;
  readonly onDone?: (() => void) | undefined;
  readonly onCancel?: (() => void) | undefined;
}) {
  const [value, setValue] = useState("");
  const { busy, problem, run } = useRun(change);
  const text = value.trim();
  const tooLong = lengthProblem(value, max);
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
        help={help}
        value={value}
        problem={tooLong}
        multiline={multiline}
        readOnly={busy}
        onChange={setValue}
      />
      <Problem>{problem}</Problem>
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
          {all ? "Show less" : "Show all"}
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
  const [refused, setRefused] = useState<string | null>(null);
  const { busy, problem, run } = useRun(change);
  const current = wanted ?? grant.scopes;
  const used =
    grant.lastUsedMs === null
      ? "Not used yet"
      : `Last used ${when.format(grant.lastUsedMs)}`;
  const on = `${String(current.length)} of ${String(grant.allowedScopes.length)} permissions on`;

  const close = () => {
    setOpen(false);
    setLeaving(false);
    opener.current?.focus();
  };

  const allow = (scope: string, allowed: boolean) => {
    const next = grant.allowedScopes.filter((entry) =>
      entry === scope ? allowed : current.includes(entry),
    );
    newest.current += 1;
    const mine = newest.current;
    setWanted(next);
    setRefused(null);
    void change(
      { op: "permissions", id: grant.id, scopes: next },
      "Permissions saved.",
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
        description={`${used} · ${on}`}
        control={
          <Button
            ref={opener}
            size="sm"
            variant="secondary"
            aria-label={`Manage ${name}`}
            aria-expanded={open}
            aria-controls={open ? panelId : undefined}
            onClick={() => {
              if (open) close();
              else setOpen(true);
            }}
          >
            Manage
          </Button>
        }
      />
      {open ? (
        <Panel id={panelId} label={`Settings of ${name}`} onClose={close}>
          <div
            role="group"
            aria-label={`Permissions of ${name}`}
            className="flex flex-col items-start"
          >
            {grant.allowedScopes.map((scope) => (
              <Checkbox
                key={scope}
                label={api.scopeLabels[scope] ?? scope}
                checked={current.includes(scope)}
                onCheckedChange={(checked) => {
                  allow(scope, checked);
                }}
              />
            ))}
          </div>
          <p className="text-xs text-muted-foreground">
            It can always read the profile below. To allow more than you did
            when connecting, or to choose another bot, connect the app again.
          </p>
          <Problem>{refused}</Problem>
          {grant.scopes.includes("messages:read") ? (
            <TextForm
              label={`Message to ${name}`}
              help="The app sees it the next time it checks its messages."
              submit="Send message"
              max={api.MAX_TEXT_BYTES}
              multiline
              change={change}
              request={(text) => ({ op: "send", grant_id: grant.id, text })}
              done="Message sent."
            />
          ) : (
            <p className="text-sm text-muted-foreground">
              You cannot write to this app: it is not allowed to read the
              messages you send it.
            </p>
          )}
          {leaving ? (
            <Confirm
              question={`Disconnect ${name}? It loses access at once, and its messages here are deleted.`}
              confirm="Disconnect"
              keep="Keep"
              destructive
              busy={busy}
              onConfirm={() => {
                run(
                  { op: "disconnect", id: grant.id },
                  `Disconnected ${name}.`,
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
                Disconnect app
              </Button>
            </div>
          )}
          <Problem>{problem}</Problem>
        </Panel>
      ) : null}
    </li>
  );
}

/** What an item is, before the name of its app. */
const KINDS: Readonly<Record<string, string>> = {
  message: "Message from",
  reply: "Reply from",
  question: "Question from",
  answer: "Bot's answer to",
  information: "Information from",
  task: "Task request from",
  outgoing: "You to",
};

function StatusBadge({ item }: { readonly item: api.Item }) {
  switch (item.status) {
    case "pending":
      return <Badge variant="warning">Waiting for you</Badge>;
    case "done":
      return <Badge variant="success">Done</Badge>;
    case "declined":
      return (
        <Badge variant="secondary">
          {item.kind === "task" ? "Declined" : "Dismissed"}
        </Badge>
      );
    default:
      return null;
  }
}

/**
 * One message, question, task request, or piece of information of an app,
 * or an answer to it. Nothing here acts by itself: the owner replies,
 * dismisses it, or keeps a piece of information as a shared note. A reply is
 * offered only while the app is allowed to read it.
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
  const readable = scopes.includes(task ? "tasks:read" : "messages:read");
  const expanded = open && pending && (information || readable);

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
        label={
          <span id={titleId}>{`${KINDS[item.kind] ?? item.kind} ${app}`}</span>
        }
        description={when.format(item.createdMs)}
        control={<StatusBadge item={item} />}
      />
      <div className="flex flex-col items-start gap-2 px-3 pb-2">
        {original === undefined ? null : (
          <p className="max-w-full truncate text-xs text-muted-foreground">
            {`In reply to: ${original.slice(0, LONG_TEXT)}`}
          </p>
        )}
        <LongText text={item.text} full={expanded} />
        {pending && !information && !readable ? (
          <p className="text-sm text-muted-foreground">
            You cannot reply: this app is not allowed to read your answer.
          </p>
        ) : null}
        {pending ? (
          <div className="flex flex-wrap gap-2">
            {information || readable ? (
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
                {information ? "Save as note" : "Reply"}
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
                  task ? "Task declined." : "Dismissed.",
                  handled,
                );
              }}
            >
              {task ? "Decline" : "Dismiss"}
            </Button>
          </div>
        ) : null}
        <Problem>{problem}</Problem>
      </div>
      {expanded ? (
        <Panel
          id={panelId}
          label={information ? "Save as note" : "Reply"}
          onClose={close}
        >
          {information ? (
            <TextForm
              label="Note title"
              help="Every connected app that may search notes can read this text."
              submit="Share note"
              max={api.MAX_TITLE_BYTES}
              change={change}
              request={(title) => ({ op: "publish", id: item.id, title })}
              done="Shared as a note."
              onDone={handled}
              onCancel={close}
            />
          ) : (
            <TextForm
              label={task ? `Result for ${app}` : `Reply to ${app}`}
              submit={task ? "Send result" : "Send reply"}
              max={api.MAX_TEXT_BYTES}
              multiline
              change={change}
              request={(text) => ({ op: "reply", id: item.id, text })}
              done={task ? "Result sent." : "Reply sent."}
              onDone={handled}
              onCancel={close}
            />
          )}
        </Panel>
      ) : null}
    </li>
  );
}

/** The name, description, and capabilities every connected app may read. */
function ProfileForm({
  profile,
  change,
  onClose,
}: {
  readonly profile: api.Profile;
  readonly change: Change;
  readonly onClose: () => void;
}) {
  const [name, setName] = useState(profile.name);
  const [description, setDescription] = useState(profile.description);
  const [lines, setLines] = useState(profile.capabilities.join("\n"));
  const { busy, problem, run } = useRun(change);
  const capabilities = lines
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "");
  const nameProblem = lengthProblem(name, api.MAX_NAME_BYTES);
  const descriptionProblem = lengthProblem(
    description,
    api.MAX_DESCRIPTION_BYTES,
  );
  let linesProblem: string | null = null;
  if (capabilities.length > api.MAX_CAPABILITIES) {
    linesProblem = `List up to ${String(api.MAX_CAPABILITIES)} capabilities.`;
  } else if (
    capabilities.some((line) => api.bytes(line) > api.MAX_CAPABILITY_BYTES)
  ) {
    linesProblem = `Use shorter lines, up to ${String(api.MAX_CAPABILITY_BYTES)} bytes each.`;
  }
  const blocked =
    busy ||
    name.trim() === "" ||
    nameProblem !== null ||
    descriptionProblem !== null ||
    linesProblem !== null;
  return (
    <form
      noValidate
      aria-busy={busy}
      onSubmit={(event) => {
        event.preventDefault();
        if (blocked) return;
        run(
          {
            op: "profile",
            name: name.trim(),
            description: description.trim(),
            capabilities,
          },
          "Profile saved.",
          onClose,
        );
      }}
      className="flex flex-col gap-3"
    >
      <TextField
        label="Name"
        value={name}
        problem={nameProblem}
        readOnly={busy}
        onChange={setName}
      />
      <TextField
        label="Description"
        help="What the bot is for. Leave out anything private."
        value={description}
        problem={descriptionProblem}
        multiline
        readOnly={busy}
        onChange={setDescription}
      />
      <TextField
        label="Capabilities"
        help="What apps may ask it about, one per line."
        value={lines}
        problem={linesProblem}
        multiline
        readOnly={busy}
        onChange={setLines}
      />
      <Problem>{problem}</Problem>
      <FormButtons
        submit="Save profile"
        disabled={blocked}
        onCancel={onClose}
      />
    </form>
  );
}

function NoteForm({
  change,
  onClose,
}: {
  readonly change: Change;
  readonly onClose: () => void;
}) {
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const { busy, problem, run } = useRun(change);
  const titleProblem = lengthProblem(title, api.MAX_TITLE_BYTES);
  const bodyProblem = lengthProblem(body, api.MAX_TEXT_BYTES);
  const blocked =
    busy ||
    title.trim() === "" ||
    body.trim() === "" ||
    titleProblem !== null ||
    bodyProblem !== null;
  return (
    <form
      noValidate
      aria-busy={busy}
      onSubmit={(event) => {
        event.preventDefault();
        if (blocked) return;
        run(
          { op: "share", title: title.trim(), body: body.trim() },
          "Note shared.",
          onClose,
        );
      }}
      className="flex flex-col gap-3"
    >
      <TextField
        label="Title"
        value={title}
        problem={titleProblem}
        readOnly={busy}
        onChange={setTitle}
      />
      <TextField
        label="Note"
        help="Leave out passwords, keys, and anything private."
        value={body}
        problem={bodyProblem}
        multiline
        readOnly={busy}
        onChange={setBody}
      />
      <Problem>{problem}</Problem>
      <FormButtons submit="Share note" disabled={blocked} onCancel={onClose} />
    </form>
  );
}

/** One shared note; removing it asks first, as its text is deleted. */
function NoteRow({
  note,
  change,
  onGone,
}: {
  readonly note: api.Note;
  readonly change: Change;
  /** Called once it is removed, for the focus the row held. */
  readonly onGone: () => void;
}) {
  const panelId = useId();
  const opener = useRef<HTMLButtonElement>(null);
  const [removing, setRemoving] = useState(false);
  const { busy, problem, run } = useRun(change);
  const close = () => {
    setRemoving(false);
    opener.current?.focus();
  };
  return (
    <li>
      <SettingsRow
        label={note.title}
        control={
          <Button
            ref={opener}
            size="sm"
            variant="ghost"
            aria-label={`Remove ${note.title}`}
            aria-expanded={removing}
            aria-controls={removing ? panelId : undefined}
            onClick={() => {
              if (removing) close();
              else setRemoving(true);
            }}
          >
            Remove
          </Button>
        }
      />
      <div className="flex flex-col items-start gap-2 px-3 pb-2">
        <LongText text={note.body} />
      </div>
      {removing ? (
        <Panel id={panelId} label={`Remove ${note.title}`} onClose={close}>
          <Confirm
            question={`Remove ${note.title}? Its text is deleted, and connected apps can no longer find it.`}
            confirm="Remove note"
            keep="Keep"
            destructive
            busy={busy}
            onConfirm={() => {
              run({ op: "unshare", id: note.id }, "Note removed.", onGone);
            }}
            onKeep={close}
          />
          <Problem>{problem}</Problem>
        </Panel>
      ) : null}
    </li>
  );
}

/**
 * On a bot's settings page: the apps connected to this bot over the engine's
 * MCP server. It shows the one URL an app is given (the bot is chosen when
 * signing in there), each connected app with its permissions, what the apps
 * sent, and the profile and notes they may read. Loaded when shown and on
 * "Refresh"; every change answers with the new state. Requests run one after
 * another, so an older answer never replaces a newer one. Mount it anew for
 * another bot. Nothing shows on an engine without connected apps.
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
  const [editing, setEditing] = useState<"profile" | "note" | null>(null);
  /** The newest request; the next one waits for it. It never rejects. */
  const queue = useRef<Promise<string | null>>(Promise.resolve(null));
  const refresh = useRef<HTMLButtonElement>(null);
  const editProfile = useRef<HTMLButtonElement>(null);
  const addNote = useRef<HTMLButtonElement>(null);
  const profileId = useId();
  const noteId = useId();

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
    void send({ op: "get" }, "Refreshed.").then(setFailure);
  };
  const change: Change = async (request, done) => {
    const code = await send(request, done);
    return code === null ? null : failureText(code);
  };

  if (state === null) {
    return failure === "not_found" ? null : (
      <SettingsSection
        id={CONNECTED_APPS_ID}
        title="Connected apps"
        busy={failure === null}
      >
        <SettingsGroup>
          <SettingsRow
            label={
              failure === null ? (
                "Loading connected apps…"
              ) : (
                <span role="alert">Could not load the connected apps.</span>
              )
            }
            control={
              failure === null ? null : (
                <Button
                  size="sm"
                  variant="secondary"
                  aria-label="Retry loading the connected apps"
                  onClick={reload}
                >
                  Retry
                </Button>
              )
            }
          />
        </SettingsGroup>
      </SettingsSection>
    );
  }

  const { url, profile, grants, notes, items } = state;
  const names = displayLabels(grants, ({ clientName }) => clientName);
  const scopesOf = new Map(grants.map((grant) => [grant.id, grant.scopes]));
  const texts = new Map(items.map((item) => [item.id, item.text]));
  // Browsers offer the clipboard only on HTTPS or localhost.
  const canCopy = window.isSecureContext && "clipboard" in navigator;
  const closeProfile = () => {
    setEditing(null);
    editProfile.current?.focus();
  };
  const closeNote = () => {
    setEditing(null);
    addNote.current?.focus();
  };

  return (
    <>
      <SettingsSection
        id={CONNECTED_APPS_ID}
        title="Connected apps"
        description="Add this URL to an app that supports MCP, such as Claude or ChatGPT. The app opens croffle in your browser, where you choose the bot it may use and what it may do. The URL is the same for every bot. Apps never see your chats, memory, or documents."
      >
        <SettingsGroup>
          <SettingsRow
            label="MCP server URL"
            description={
              url === null ? (
                "Open croffle over https:// to connect an app."
              ) : (
                <>
                  <code className="break-all text-foreground select-all">
                    {url}
                  </code>
                  {copy === "refused" ? (
                    <span role="alert">
                      {" "}
                      Copying was refused. Select the URL and copy it.
                    </span>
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
                        setNote("URL copied.");
                      },
                      () => {
                        setCopy("refused");
                      },
                    );
                  }}
                >
                  <Copy aria-hidden="true" className="size-4" />
                  {copy === "copied" ? "Copied" : "Copy URL"}
                </Button>
              )
            }
          />
          <SettingsRow
            label={
              grants.length === 0
                ? "No apps connected to this bot."
                : `${String(grants.length)} ${grants.length === 1 ? "app" : "apps"} connected`
            }
            description={
              failure === null ? undefined : (
                <span role="alert">
                  Could not refresh. Showing the last loaded state.
                </span>
              )
            }
            control={
              <Button
                ref={refresh}
                size="sm"
                variant="secondary"
                aria-label="Refresh connected apps"
                onClick={reload}
              >
                Refresh
              </Button>
            }
          />
        </SettingsGroup>
        {grants.length === 0 ? null : (
          <SettingsGroup>
            <ul aria-label="Connected apps" className="flex flex-col">
              {grants.map((grant) => (
                <GrantRow
                  key={grant.id}
                  grant={grant}
                  name={names.get(grant.id) ?? grant.clientName}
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
      {grants.length === 0 ? null : (
        <SettingsSection
          title="App inbox"
          description="What connected apps sent to this bot, newest first. Nothing here is acted on by itself: the bot does not see it, and you decide what happens."
        >
          <SettingsGroup>
            {items.length === 0 ? (
              <SettingsRow label="Nothing yet." control={null} />
            ) : (
              <ul aria-label="App inbox" className="flex flex-col gap-2">
                {items.map((item) => (
                  <ItemRow
                    key={item.id}
                    item={item}
                    app={names.get(item.grantId) ?? "a disconnected app"}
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
      <SettingsSection
        id={APP_SHARING_ID}
        title="Shared with apps"
        description="Every connected app can read the profile. Notes are found only by apps allowed to search them, and are used when such an app asks this bot a question."
      >
        <SettingsGroup>
          <SettingsRow
            label={`Profile: ${profile.name}`}
            description={
              <>
                <span className="wrap-break-word">
                  {profile.description === ""
                    ? "No description yet."
                    : profile.description}
                </span>
                {profile.capabilities.length === 0 ? null : (
                  <span className="block wrap-break-word">
                    {`Capabilities: ${profile.capabilities.join(", ")}`}
                  </span>
                )}
              </>
            }
            control={
              <Button
                ref={editProfile}
                size="sm"
                variant="secondary"
                aria-label="Edit profile"
                aria-expanded={editing === "profile"}
                aria-controls={editing === "profile" ? profileId : undefined}
                onClick={() => {
                  if (editing === "profile") closeProfile();
                  else setEditing("profile");
                }}
              >
                Edit
              </Button>
            }
          />
          {editing === "profile" ? (
            <Panel id={profileId} label="Edit profile" onClose={closeProfile}>
              <ProfileForm
                profile={profile}
                change={change}
                onClose={closeProfile}
              />
            </Panel>
          ) : null}
          <SettingsRow
            label="Shared notes"
            description={
              notes.length === 0
                ? "No notes shared."
                : `${String(notes.length)} ${notes.length === 1 ? "note" : "notes"} shared`
            }
            control={
              <Button
                ref={addNote}
                size="sm"
                variant="secondary"
                aria-expanded={editing === "note"}
                aria-controls={editing === "note" ? noteId : undefined}
                onClick={() => {
                  if (editing === "note") closeNote();
                  else setEditing("note");
                }}
              >
                Add note
              </Button>
            }
          />
          {editing === "note" ? (
            <Panel id={noteId} label="Add note" onClose={closeNote}>
              <NoteForm change={change} onClose={closeNote} />
            </Panel>
          ) : null}
        </SettingsGroup>
        {notes.length === 0 ? null : (
          <SettingsGroup>
            <ul aria-label="Shared notes" className="flex flex-col">
              {notes.map((entry) => (
                <NoteRow
                  key={entry.id}
                  note={entry}
                  change={change}
                  onGone={() => {
                    addNote.current?.focus();
                  }}
                />
              ))}
            </ul>
          </SettingsGroup>
        )}
      </SettingsSection>
    </>
  );
}
