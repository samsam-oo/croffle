import { Check, TriangleAlert } from "lucide-react";
import {
  useId,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Checkbox,
  DialogBody,
  DialogCancel,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  SettingsSelect,
  Textarea,
  useUnsaved,
  type InputProps,
  type SettingsSelectProps,
  type TextareaProps,
} from "../../ui";
import type { Bot, NodeInfo } from "../connection";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { FormProblem } from "./FormProblem";
import * as api from "./mcp";
import { nodeTrouble, shellTrouble } from "./mcpNodes";

interface Segment<T extends string> {
  readonly value: T;
  readonly label: string;
}

/** How a node reaches a server. */
type Transport = "http" | "stdio";

const TRANSPORTS: readonly Segment<Transport>[] = [
  { value: "http", label: "HTTP" },
  { value: "stdio", label: "Stdio" },
];

/** A server that tells the time, run with uvx; short enough for a phone. */
const COMMAND_EXAMPLE = "uvx";
const ARGS_EXAMPLE = "mcp-server-time\n--local-timezone=UTC";

/** Two choices side by side; pressing the current one again does nothing. */
function Segments<T extends string>({
  label,
  choices,
  chosen,
  disabled,
  onChoice,
}: {
  readonly label: string;
  readonly choices: readonly Segment<T>[];
  readonly chosen: T;
  readonly disabled: boolean;
  readonly onChoice: (choice: T) => void;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="grid grid-cols-2 gap-0.5 rounded-lg bg-input p-0.5"
    >
      {choices.map(({ value, label: text }) => {
        const pressed = value === chosen;
        return (
          <Button
            key={value}
            variant="ghost"
            size="sm"
            aria-pressed={pressed}
            disabled={disabled}
            onClick={() => {
              if (!pressed) onChoice(value);
            }}
            className="
              min-w-0 px-1 text-sm
              aria-pressed:bg-accent aria-pressed:text-accent-foreground
              aria-pressed:hover:bg-accent
              aria-pressed:hover:text-accent-foreground
              aria-pressed:active:bg-accent
            "
          >
            {pressed ? (
              <Check aria-hidden="true" className="size-4 shrink-0" />
            ) : null}
            {text}
          </Button>
        );
      })}
    </div>
  );
}

/**
 * Who may use a server, a connected account, a node, or a Vault entry: All
 * (every bot, including later ones), or the checked bots of the live roster.
 * Under All every bot is checked, and unchecking one names the others;
 * checking each bot never turns All on. Every change is reported at once, IDs
 * ascending.
 */
export function AccessFields({
  selectLabel,
  listLabel,
  access,
  bots,
  labels,
  disabled,
  preserveUnknown = false,
  allowed = null,
  onChange,
}: {
  readonly selectLabel: string;
  readonly listLabel: string;
  readonly access: api.Access;
  readonly bots: readonly Pick<Bot, "id" | "name">[];
  readonly labels: ReadonlyMap<number, string>;
  readonly disabled: boolean;
  /** Keeps chosen bots that the roster does not hold yet. */
  readonly preserveUnknown?: boolean;
  /** What may be chosen at most: a list rules out All and any other bot. */
  readonly allowed?: api.Access | undefined;
  readonly onChange: (value: api.Access) => void;
}) {
  const futureId = useId();
  const lockedId = useId();
  const all = access === null;
  let chosen: readonly number[];
  if (all) chosen = bots.map((bot) => bot.id);
  else if (preserveUnknown) chosen = access;
  else chosen = access.filter((id) => bots.some((bot) => bot.id === id));
  // Every bot but one would still be more than can be named.
  const locked = all && bots.length - 1 > api.MAX_BOTS;
  const full = !all && chosen.length >= api.MAX_BOTS;
  const fixed =
    disabled ||
    locked ||
    (allowed !== null && !bots.some(({ id }) => allowed.includes(id)));
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div className="flex min-w-0 flex-col rounded-lg bg-input">
        {/* Outside the list, so it stays in reach while the bots scroll. */}
        <div
          role="group"
          aria-label={selectLabel}
          className="flex min-w-0 items-center border-b border-border p-1"
        >
          <Checkbox
            label={t("mcp.access.all")}
            aria-describedby={futureId}
            checked={all}
            disabled={disabled || allowed !== null}
            onCheckedChange={(next) => {
              onChange(next ? null : []);
            }}
            className="
              flex-1 px-2
              enabled:hover:bg-secondary
            "
          />
          <span id={futureId} className="px-2 text-xs text-muted-foreground">
            {t("mcp.access.all.hint")}
          </span>
        </div>
        {bots.length === 0 ? (
          <p className="px-3 py-2 text-sm text-muted-foreground">
            {t("mcp.bots.empty")}
          </p>
        ) : (
          <ul
            aria-label={listLabel}
            aria-describedby={locked ? lockedId : undefined}
            // With every box disabled, the list itself takes the keyboard to
            // scroll.
            tabIndex={fixed ? 0 : -1}
            className="
              flex bot-access-list flex-col overflow-y-auto rounded-lg p-1
              focus-visible:outline-2 focus-visible:outline-offset-2
              focus-visible:outline-ring
            "
          >
            {bots.map(({ id, name }) => {
              const checked = all || chosen.includes(id);
              return (
                <li key={id} className="min-w-0">
                  <Checkbox
                    label={labels.get(id) ?? name}
                    checked={checked}
                    disabled={
                      fixed ||
                      (!checked && full) ||
                      (allowed !== null && !allowed.includes(id))
                    }
                    onCheckedChange={(next) => {
                      const ids = chosen.filter((other) => other !== id);
                      if (next) ids.push(id);
                      onChange(ids.sort((a, b) => a - b));
                    }}
                    className="
                      w-full px-2
                      enabled:hover:bg-secondary
                    "
                  />
                </li>
              );
            })}
          </ul>
        )}
      </div>
      {locked ? (
        <p id={lockedId} className="text-xs text-muted-foreground">
          {t("mcp.access.locked")}
        </p>
      ) : null}
    </div>
  );
}

/** A field's help, if any, which a problem replaces. */
function FieldNote({
  id,
  help,
  problem,
}: {
  readonly id: string;
  readonly help?: string | undefined;
  readonly problem: string | null;
}) {
  if (problem !== null) {
    return (
      <p
        key="problem"
        id={id}
        role="alert"
        className="text-xs text-destructive"
      >
        {problem}
      </p>
    );
  }
  return help === undefined ? null : (
    <p key="help" id={id} className="text-xs text-muted-foreground">
      {help}
    </p>
  );
}

/** A labelled text field over its help, if any, which a problem replaces. */
export function Field({
  label,
  help,
  problem,
  ...input
}: Omit<InputProps, "id" | "className"> & {
  readonly label: string;
  readonly help?: string | undefined;
  readonly problem: string | null;
}) {
  const id = useId();
  const noteId = useId();
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium text-foreground">
        {label}
      </label>
      <Input
        id={id}
        aria-invalid={problem !== null}
        aria-describedby={
          problem === null && help === undefined ? undefined : noteId
        }
        {...input}
      />
      <FieldNote id={noteId} help={help} problem={problem} />
    </div>
  );
}

/** A program's arguments, one per line; a long one scrolls, never wraps. */
function ArgumentsField({
  problem,
  ...input
}: Omit<TextareaProps, "id" | "className"> & {
  readonly problem: string | null;
}) {
  const id = useId();
  const noteId = useId();
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium text-foreground">
        {t("mcp.form.args")}
      </label>
      <Textarea
        id={id}
        aria-invalid={problem !== null}
        aria-describedby={noteId}
        className="overflow-x-auto whitespace-pre"
        {...input}
      />
      <FieldNote id={noteId} help={t("mcp.form.args.hint")} problem={problem} />
    </div>
  );
}

/** A label beside its select, over its problem, if any. */
function SelectField({
  label,
  problem,
  ...select
}: Omit<SettingsSelectProps, "id"> & {
  readonly label: string;
  readonly problem: string | null;
}) {
  const id = useId();
  const noteId = useId();
  return (
    <div className="flex flex-col gap-1">
      <div className="flex min-w-0 items-center justify-between gap-3">
        <label
          htmlFor={id}
          className="shrink-0 text-sm font-medium text-foreground"
        >
          {label}
        </label>
        <SettingsSelect
          id={id}
          aria-invalid={problem !== null}
          aria-describedby={problem === null ? undefined : noteId}
          {...select}
        />
      </div>
      <FieldNote id={noteId} problem={problem} />
    </div>
  );
}

/** What the form of a server says about how it is reached, as typed. */
export interface Connection {
  /** The node that calls it; undefined for the engine. */
  readonly nodeId: number | undefined;
  /** Counts only for a node. */
  readonly transport: Transport;
  readonly url: string;
  readonly command: string;
  /** One per line. */
  readonly args: string;
}

const NO_CONNECTION: Connection = {
  nodeId: undefined,
  transport: "http",
  url: "",
  command: "",
  args: "",
};

/** How a registered server is reached, as its form shows it. */
function connectionOf({ nodeId, url, stdio }: api.McpServer): Connection {
  return {
    nodeId,
    transport: stdio === undefined ? "http" : "stdio",
    url: url ?? "",
    command: stdio?.command ?? "",
    args: stdio?.args.join("\n") ?? "",
  };
}

/** The target typed, not checked yet; the arguments `stored` has stay exact. */
function targetIn(
  { nodeId, transport, url, command, args }: Connection,
  stored: api.McpServer | undefined,
): api.Target {
  if (nodeId === undefined || transport === "http") return url.trim();
  const kept = stored?.stdio?.args;
  return {
    command: command.trim(),
    args: kept?.join("\n") === args ? kept : api.splitArgs(args),
  };
}

/** Whether `connection` still reaches `server` as it is registered. */
function isStored(connection: Connection, server: api.McpServer): boolean {
  return api.isAt(server, targetIn(connection, server), connection.nodeId);
}

/**
 * Whether a form with `connection` reaches another target or from another
 * caller than the `stored` server, and whether the chosen node may not run
 * the command it has: that node may lose Shell while the form is open.
 */
function standing(
  nodes: readonly NodeInfo[],
  stored: api.McpServer | undefined,
  connection: Connection,
) {
  const { nodeId, transport } = connection;
  const moved = stored === undefined || !isStored(connection, stored);
  const blocked =
    moved &&
    nodeId !== undefined &&
    transport === "stdio" &&
    shellTrouble(nodes.find((node) => node.id === nodeId)) !== null;
  return { moved, blocked };
}

interface ServerFormProps {
  /** For a submit button outside the form. */
  readonly id?: string;
  /** The paired nodes, any of which may call the server once it offers MCP. */
  readonly nodes: readonly NodeInfo[];
  readonly servers: readonly api.McpServer[];
  /** The registered server that the form changes; undefined for a new one. */
  readonly stored?: api.McpServer;
  readonly name: string;
  readonly connection: Connection;
  /** The form is being sent: it waits. */
  readonly busy: boolean;
  readonly onName: (name: string) => void;
  readonly onConnection: (connection: Connection) => void;
  /**
   * `target` is the server's URL, or the command that runs it on `nodeId`,
   * the node that calls it; undefined for the engine.
   */
  readonly onSubmit: (
    name: string,
    target: api.Target,
    nodeId: number | undefined,
  ) => void;
  /** What follows the fields. */
  readonly children: ReactNode;
  /**
   * The footer of the dialog that is this form; without it the form only is a
   * part of a dialog's body.
   */
  readonly footer?: ReactNode;
}

/**
 * The fields of a server, new or `stored`: a name, who connects to it (the
 * engine or a node), and its endpoint. A node reaches an HTTP endpoint, or
 * runs a stdio server from a command entered here, which waits while the node
 * lacks Shell. A node that cannot connect now is listed with the reason. Only
 * what the form shows is ever sent. The submit button (or Enter in a one-line
 * field) checks and sends it; a refused field takes the focus. How a `stored`
 * server is reached is neither checked nor respelled until it is changed, so
 * it can be renamed whatever its node or the rules for a new one say.
 */
function ServerForm({
  id,
  nodes,
  servers,
  stored,
  name,
  connection,
  busy,
  onName,
  onConnection,
  onSubmit,
  children,
  footer,
}: ServerFormProps) {
  const { nodeId, transport, url, command, args } = connection;
  const [problem, setProblem] = useState<{
    readonly field: "name" | "url" | "command" | "args";
    readonly key: PlainKey;
  } | null>(null);
  const nameField = useRef<HTMLInputElement>(null);
  const nodeField = useRef<HTMLButtonElement>(null);
  const urlField = useRef<HTMLInputElement>(null);
  const commandField = useRef<HTMLInputElement>(null);
  const argsField = useRef<HTMLTextAreaElement>(null);

  const nodeNames = displayLabels(nodes, nodeLabel);
  const chosenNode = nodes.find((node) => node.id === nodeId);
  const missingNodes = [...new Set([stored?.nodeId, nodeId])]
    .filter((id) => id !== undefined)
    .filter((id) => nodes.every((node) => node.id !== id));
  const { moved, blocked } = standing(nodes, stored, connection);
  // The chosen node may go offline or lose MCP while the form is open.
  const nodeText =
    nodeId === undefined || !moved
      ? null
      : (nodeTrouble(chosenNode)?.text ?? null);
  const stdio = nodeId !== undefined && transport === "stdio";

  const problemOf = (field: "name" | "url" | "command" | "args") =>
    problem?.field === field ? t(problem.key) : null;

  const change = (next: Partial<Connection>) => {
    setProblem(null);
    onConnection({ ...connection, ...next });
  };

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || blocked) return;
    const trimmed = name.trim();
    const lower = trimmed.toLowerCase();
    const nameKey =
      api.nameProblemKey(trimmed) ??
      (servers.some(
        (server) =>
          server.id !== stored?.id && server.name.toLowerCase() === lower,
      )
        ? "mcp.nameTaken"
        : null);
    if (nameKey !== null) {
      setProblem({ field: "name", key: nameKey });
      nameField.current?.focus();
      return;
    }
    if (stored !== undefined && !moved) {
      onSubmit(trimmed, api.targetOf(stored), stored.nodeId);
      return;
    }
    if (nodeText !== null) {
      nodeField.current?.focus();
      return;
    }
    let target = targetIn(connection, stored);
    if (typeof target === "string") {
      const urlKey =
        nodeId === undefined
          ? api.urlProblemKey(target)
          : api.nodeUrlProblemKey(target);
      if (urlKey !== null) {
        setProblem({ field: "url", key: urlKey });
        urlField.current?.focus();
        return;
      }
      // A node takes its endpoints only in their canonical spelling.
      if (nodeId !== undefined) target = new URL(target).href;
    } else {
      const programKey = api.commandProblemKey(target.command);
      if (programKey !== null) {
        setProblem({ field: "command", key: programKey });
        commandField.current?.focus();
        return;
      }
      const argsKey = api.argsProblemKey(target.command, target.args);
      if (argsKey !== null) {
        setProblem({ field: "args", key: argsKey });
        argsField.current?.focus();
        return;
      }
    }
    onSubmit(trimmed, target, nodeId);
  };

  const fields = (
    <>
      {/* Read-only, not disabled, while it runs: the focus stays put. */}
      <Field
        ref={nameField}
        label={t("mcp.form.name")}
        problem={problemOf("name")}
        placeholder={t("mcp.form.name.example")}
        value={name}
        autoComplete="off"
        enterKeyHint="next"
        readOnly={busy}
        onChange={(event) => {
          setProblem(null);
          onName(event.target.value);
        }}
      />
      <SelectField
        ref={nodeField}
        label={t("mcp.form.from")}
        problem={nodeText}
        value={nodeId ?? ""}
        disabled={busy}
        options={[
          { value: "", label: t("mcp.engine") },
          ...nodes.map((node) => {
            const trouble = nodeTrouble(node);
            const label = nodeNames.get(node.id) ?? nodeLabel(node);
            return {
              value: node.id,
              label: trouble === null ? label : `${label} · ${trouble.state}`,
              // The way back to the node that calls it stays open.
              disabled: trouble !== null && node.id !== stored?.nodeId,
            };
          }),
          ...missingNodes.map((id) => ({
            value: id,
            label: t("mcp.node.missing"),
            disabled: id !== stored?.nodeId,
          })),
        ]}
        onValueChange={(value) => {
          const next = value === "" ? undefined : Number(value);
          // What one computer runs is not meant for another.
          const own =
            stored !== undefined && next === stored.nodeId
              ? connectionOf(stored)
              : NO_CONNECTION;
          change({ nodeId: next, command: own.command, args: own.args });
        }}
      />
      {nodeId === undefined ? null : (
        <Segments
          label={t("mcp.form.type")}
          choices={TRANSPORTS}
          chosen={transport}
          disabled={busy}
          onChoice={(choice) => {
            change({ transport: choice });
          }}
        />
      )}
      {stdio ? (
        <>
          <Field
            ref={commandField}
            label={t("mcp.form.command")}
            problem={problemOf("command")}
            placeholder={COMMAND_EXAMPLE}
            value={command}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            enterKeyHint="next"
            disabled={blocked && stored === undefined}
            readOnly={busy}
            onChange={(event) => {
              change({ command: event.target.value });
            }}
          />
          <ArgumentsField
            ref={argsField}
            problem={problemOf("args")}
            rows={2}
            placeholder={ARGS_EXAMPLE}
            value={args}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            disabled={blocked && stored === undefined}
            readOnly={busy}
            onChange={(event) => {
              change({ args: event.target.value });
            }}
          />
          {blocked ? (
            <p role="status" className="text-xs text-warning">
              {t("mcp.form.shell")}
            </p>
          ) : null}
        </>
      ) : (
        <Field
          ref={urlField}
          label={t("mcp.form.url")}
          problem={problemOf("url")}
          type="url"
          inputMode="url"
          placeholder={
            nodeId === undefined
              ? "https://mcp.example.com/mcp"
              : "http://127.0.0.1:3845/mcp"
          }
          value={url}
          maxLength={api.MAX_URL_BYTES}
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          enterKeyHint="go"
          readOnly={busy}
          onChange={(event) => {
            change({ url: event.target.value });
          }}
        />
      )}
      {children}
    </>
  );

  return (
    <form
      id={id}
      noValidate
      aria-busy={busy}
      onSubmit={submit}
      className="contents"
    >
      {footer === undefined ? (
        fields
      ) : (
        <>
          <DialogBody>{fields}</DialogBody>
          {footer}
        </>
      )}
    </form>
  );
}

/** What was typed over a registered server's own values; null for nothing. */
export interface ServerDraft {
  readonly name: string | null;
  /** Kept as a whole: its parts only make sense together. */
  readonly connection: Connection | null;
}

export const NO_SERVER_DRAFT: ServerDraft = { name: null, connection: null };

/**
 * What stays of `draft` once `before` became `server`, also on another
 * device: only what differs from both, so untouched fields show the new
 * values.
 */
export function rebased(
  draft: ServerDraft,
  before: api.McpServer,
  server: api.McpServer,
): ServerDraft {
  const { name, connection } = draft;
  const typed = name?.trim();
  return {
    name: typed === before.name || typed === server.name ? null : name,
    connection:
      connection === null ||
      isStored(connection, before) ||
      isStored(connection, server)
        ? null
        : connection,
  };
}

/** Whether `draft` changes `server`, and whether it cannot be sent now. */
export function draftState(
  nodes: readonly NodeInfo[],
  server: api.McpServer,
  { name, connection }: ServerDraft,
) {
  const { moved, blocked } = standing(
    nodes,
    server,
    connection ?? connectionOf(server),
  );
  return {
    moved,
    blocked,
    changed: moved || (name ?? server.name).trim() !== server.name,
  };
}

/**
 * Changes a registered server's name, caller, and target; its bots have a
 * section of their own. What was typed is the parent's, so that it outlives a
 * refusal and a turned phone. The button that saves it is the parent's too,
 * in the footer of its dialog.
 */
export function EditServer({
  id,
  nodes,
  servers,
  server,
  draft,
  signedIn,
  saving,
  saved,
  onDraft,
  onSave,
}: {
  /** Of the form, for the button that submits it. */
  readonly id: string;
  readonly nodes: readonly NodeInfo[];
  readonly servers: readonly api.McpServer[];
  readonly server: api.McpServer;
  readonly draft: ServerDraft;
  /** A sign-in is stored or runs, which another target or caller ends. */
  readonly signedIn: boolean;
  /** This form is being saved. */
  readonly saving: boolean;
  /** The last change was saved. */
  readonly saved: boolean;
  readonly onDraft: (draft: ServerDraft) => void;
  readonly onSave: ServerFormProps["onSubmit"];
}) {
  const name = draft.name ?? server.name;
  const connection = draft.connection ?? connectionOf(server);
  const { changed, moved } = draftState(nodes, server, draft);
  let status = "";
  if (saving) status = t("mcp.saving");
  else if (saved && !changed) status = t("mcp.saved");
  return (
    <ServerForm
      id={id}
      nodes={nodes}
      servers={servers}
      stored={server}
      name={name}
      connection={connection}
      busy={saving}
      onName={(next) => {
        onDraft({ ...draft, name: next });
      }}
      onConnection={(next) => {
        onDraft({ ...draft, connection: next });
      }}
      onSubmit={onSave}
    >
      {signedIn && moved ? (
        <p
          role="status"
          className="flex items-start gap-2 text-xs text-warning"
        >
          <TriangleAlert aria-hidden="true" className="size-4 shrink-0" />
          <span>{t("mcp.form.endsSignIn")}</span>
        </p>
      ) : null}
      <p
        role="status"
        className="
          text-xs text-muted-foreground
          empty:-mt-4
        "
      >
        {status}
      </p>
    </ServerForm>
  );
}

interface AddServerProps extends Pick<ServerFormProps, "nodes" | "servers"> {
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly botId: number | undefined;
  /** A request of the page runs: the form waits. */
  readonly busy: boolean;
  /** That request is this form's: the dialog stays until it is answered. */
  readonly adding: boolean;
  /** Why the engine refused the registration, if it did. */
  readonly failure: string | null;
  readonly onAdd: (
    name: string,
    target: api.Target,
    access: api.Access,
    nodeId: number | undefined,
  ) => void;
}

/**
 * The panel of the "Add MCP server" dialog; its parent owns the `Dialog`,
 * which Cancel closes at once and anything else only asks to, once something
 * was entered. Every opening starts with an empty form. React bubbles its
 * keys through the portal to the Settings window, whose shortcuts
 * (Ctrl/Cmd+F) would leave the page under the dialog, so they stop here;
 * Radix hears Escape on the document first.
 */
export function AddServer(props: AddServerProps) {
  return (
    <DialogContent
      aria-describedby={undefined}
      aria-busy={props.adding || undefined}
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
    >
      <DialogHeader>
        <DialogTitle>{t("mcp.form.title")}</DialogTitle>
      </DialogHeader>
      <AddServerForm {...props} />
    </DialogContent>
  );
}

/**
 * A new server: its fields, called by the engine unless a node is chosen, and
 * its bots, the chat's bot checked by default and never every bot unless
 * chosen.
 */
function AddServerForm({
  nodes,
  bots,
  labels,
  botId,
  servers,
  busy,
  adding,
  failure,
  onAdd,
}: AddServerProps) {
  const [name, setName] = useState("");
  const [connection, setConnection] = useState(NO_CONNECTION);
  const [suggested] = useState<api.Access>(() =>
    botId !== undefined && bots.some((bot) => bot.id === botId) ? [botId] : [],
  );
  const [access, setAccess] = useState(suggested);
  const { blocked } = standing(nodes, undefined, connection);
  useUnsaved(
    name.trim() !== "" ||
      connection.nodeId !== undefined ||
      connection.url.trim() !== "" ||
      access?.join() !== suggested?.join(),
  );

  return (
    <ServerForm
      nodes={nodes}
      servers={servers}
      name={name}
      connection={connection}
      busy={busy}
      onName={setName}
      onConnection={setConnection}
      onSubmit={(trimmed, target, nodeId) => {
        onAdd(
          trimmed,
          target,
          access === null
            ? null
            : bots
                .map((bot) => bot.id)
                .filter((id) => access.includes(id))
                .sort((a, b) => a - b),
          nodeId,
        );
      }}
      footer={
        <DialogFooter>
          <DialogCancel disabled={adding} />
          <Button type="submit" disabled={busy || blocked}>
            {t("mcp.form.add")}
          </Button>
        </DialogFooter>
      }
    >
      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium text-foreground">
          {t("mcp.access.title")}
        </span>
        <AccessFields
          selectLabel={t("mcp.access")}
          listLabel={t("mcp.bots")}
          access={access}
          bots={bots}
          labels={labels}
          disabled={busy}
          onChange={setAccess}
        />
      </div>
      <FormProblem>{failure}</FormProblem>
    </ServerForm>
  );
}
