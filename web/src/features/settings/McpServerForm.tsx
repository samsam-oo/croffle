import { Check, TriangleAlert } from "lucide-react";
import {
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";

import {
  Button,
  Checkbox,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  SettingsSelect,
  Textarea,
  type InputProps,
  type SettingsSelectProps,
  type TextareaProps,
} from "../../ui";
import type { Bot, NodeInfo } from "../connection";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import * as api from "./mcp";
import { MISSING_NODE, nodeTrouble, shellTrouble } from "./mcpNodes";
import { Problem } from "./Problem";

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
 * Who may use a server, a connected account, or a node: All (every bot,
 * including later ones), or the checked bots of the live roster. Under All
 * every bot is checked, and unchecking one names the others; checking each
 * bot never turns All on. Every change is reported at once, IDs ascending.
 */
export function AccessFields({
  selectLabel,
  listLabel,
  access,
  bots,
  labels,
  disabled,
  preserveUnknown = false,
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
            label="All"
            aria-describedby={futureId}
            checked={all}
            disabled={disabled}
            onCheckedChange={(next) => {
              onChange(next ? null : []);
            }}
            className="
              flex-1 px-2
              enabled:hover:bg-secondary
            "
          />
          <span id={futureId} className="px-2 text-xs text-muted-foreground">
            Includes future bots
          </span>
        </div>
        {bots.length === 0 ? (
          <p className="px-3 py-2 text-sm text-muted-foreground">
            No bots yet.
          </p>
        ) : (
          <ul
            aria-label={listLabel}
            aria-describedby={locked ? lockedId : undefined}
            // With every box disabled, the list itself takes the keyboard to
            // scroll.
            tabIndex={disabled || locked ? 0 : -1}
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
                    disabled={disabled || locked || (!checked && full)}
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
          To choose individual bots, clear All first.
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
  readonly help: string | undefined;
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
  readonly help?: string;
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
        Arguments
      </label>
      <Textarea
        id={id}
        aria-invalid={problem !== null}
        aria-describedby={noteId}
        className="overflow-x-auto whitespace-pre"
        {...input}
      />
      <FieldNote
        id={noteId}
        help="One per line, without quotes. Spaces are kept."
        problem={problem}
      />
    </div>
  );
}

/** A label beside its select, over its help, which a problem replaces. */
function SelectField({
  label,
  help,
  problem,
  ...select
}: Omit<SettingsSelectProps, "id"> & {
  readonly label: string;
  readonly help?: string | undefined;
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
          aria-describedby={
            problem === null && help === undefined ? undefined : noteId
          }
          {...select}
        />
      </div>
      <FieldNote id={noteId} help={help} problem={problem} />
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

interface ServerFormProps {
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
  /**
   * What follows the fields, with the submit button. `blocked` tells that the
   * chosen node may not run what was entered, `moved` that the target or the
   * caller is not the `stored` one.
   */
  readonly children: (state: {
    readonly blocked: boolean;
    readonly moved: boolean;
  }) => ReactNode;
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
}: ServerFormProps) {
  const { nodeId, transport, url, command, args } = connection;
  const [problem, setProblem] = useState<{
    readonly field: "name" | "url" | "command" | "args";
    readonly text: string;
  } | null>(null);
  const nameField = useRef<HTMLInputElement>(null);
  const nodeField = useRef<HTMLButtonElement>(null);
  const urlField = useRef<HTMLInputElement>(null);
  const commandField = useRef<HTMLInputElement>(null);
  const argsField = useRef<HTMLTextAreaElement>(null);

  const nodeNames = useMemo(() => displayLabels(nodes, nodeLabel), [nodes]);
  const chosenNode = nodes.find((node) => node.id === nodeId);
  const missingNodes = [...new Set([stored?.nodeId, nodeId])]
    .filter((id) => id !== undefined)
    .filter((id) => nodes.every((node) => node.id !== id));
  const moved = stored === undefined || !isStored(connection, stored);
  // The chosen node may go offline or lose MCP while the form is open.
  const nodeText =
    nodeId === undefined || !moved
      ? null
      : (nodeTrouble(chosenNode)?.text ?? null);
  const stdio = nodeId !== undefined && transport === "stdio";
  // It may lose Shell too: a command typed before stays, but cannot be sent.
  const blocked = stdio && moved && shellTrouble(chosenNode) !== null;
  let nodeHelp: string | undefined;
  if (nodes.length === 0) {
    nodeHelp =
      "To use a server on another computer, pair it in Nodes and allow MCP.";
  } else if (nodes.every((node) => nodeTrouble(node) !== null)) {
    nodeHelp =
      "To connect from a node, it must be online with MCP allowed in Nodes.";
  }

  const change = (next: Partial<Connection>) => {
    setProblem(null);
    onConnection({ ...connection, ...next });
  };

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy || blocked) return;
    const trimmed = name.trim();
    const lower = trimmed.toLowerCase();
    const nameText =
      api.nameProblem(trimmed) ??
      (servers.some(
        (server) =>
          server.id !== stored?.id && server.name.toLowerCase() === lower,
      )
        ? "Another server already has this name."
        : null);
    if (nameText !== null) {
      setProblem({ field: "name", text: nameText });
      nameField.current?.focus();
      return;
    }
    if (!moved) {
      onSubmit(trimmed, api.targetOf(stored), stored.nodeId);
      return;
    }
    if (nodeText !== null) {
      nodeField.current?.focus();
      return;
    }
    let target = targetIn(connection, stored);
    if (typeof target === "string") {
      const urlText =
        nodeId === undefined
          ? api.urlProblem(target)
          : api.nodeUrlProblem(target);
      if (urlText !== null) {
        setProblem({ field: "url", text: urlText });
        urlField.current?.focus();
        return;
      }
      // A node takes its endpoints only in their canonical spelling.
      if (nodeId !== undefined) target = new URL(target).href;
    } else {
      const programText = api.commandProblem(target.command);
      if (programText !== null) {
        setProblem({ field: "command", text: programText });
        commandField.current?.focus();
        return;
      }
      const argsText = api.argsProblem(target.command, target.args);
      if (argsText !== null) {
        setProblem({ field: "args", text: argsText });
        argsField.current?.focus();
        return;
      }
    }
    onSubmit(trimmed, target, nodeId);
  };

  return (
    <form
      noValidate
      aria-busy={busy}
      onSubmit={submit}
      className="flex flex-col gap-3"
    >
      {/* Read-only, not disabled, while it runs: the focus stays put. */}
      <Field
        ref={nameField}
        label="Server name"
        problem={problem?.field === "name" ? problem.text : null}
        placeholder="Docs search"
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
        label="Connect from"
        help={nodeHelp}
        problem={nodeText}
        value={nodeId ?? ""}
        disabled={busy}
        options={[
          { value: "", label: "Engine" },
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
            label: MISSING_NODE,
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
          label="Connection type"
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
            label="Command"
            help="A program on the node, such as npx, or its full path."
            problem={problem?.field === "command" ? problem.text : null}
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
            problem={problem?.field === "args" ? problem.text : null}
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
              Enable Shell for this node in Settings → Nodes.
            </p>
          ) : (
            <p
              role="note"
              className="flex items-start gap-2 text-xs text-warning"
            >
              <TriangleAlert aria-hidden="true" className="size-4 shrink-0" />
              <span>
                Runs as the node’s user when a bot lists or calls its tools. No
                secrets: every paired device can see it.
              </span>
            </p>
          )}
        </>
      ) : (
        <Field
          ref={urlField}
          label="Endpoint URL"
          help={
            nodeId === undefined
              ? "Streamable HTTP over HTTPS. No secrets."
              : "A local address on this node, such as Figma’s http://127.0.0.1:3845/mcp. Other addresses must be listed in its CROFFLE_NODE_MCP_ENDPOINTS."
          }
          problem={problem?.field === "url" ? problem.text : null}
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
      {children({ blocked, moved })}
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

/**
 * Changes a registered server's name, caller, and target; its bots have a
 * section of their own. What was typed is the parent's, so that it outlives a
 * refusal and a turned phone.
 */
export function EditServer({
  nodes,
  servers,
  server,
  draft,
  signedIn,
  locked,
  saving,
  saved,
  onDraft,
  onSave,
}: {
  readonly nodes: readonly NodeInfo[];
  readonly servers: readonly api.McpServer[];
  readonly server: api.McpServer;
  readonly draft: ServerDraft;
  /** A sign-in is stored or runs, which another target or caller ends. */
  readonly signedIn: boolean;
  /** Another request runs: nothing can be saved now. */
  readonly locked: boolean;
  /** This form is being saved. */
  readonly saving: boolean;
  /** The last change was saved. */
  readonly saved: boolean;
  readonly onDraft: (draft: ServerDraft) => void;
  readonly onSave: ServerFormProps["onSubmit"];
}) {
  const name = draft.name ?? server.name;
  const connection = draft.connection ?? connectionOf(server);
  return (
    <ServerForm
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
      {({ blocked, moved }) => {
        const changed = moved || name.trim() !== server.name;
        let status = "";
        if (saving) status = "Saving…";
        else if (saved && !changed) status = "Saved.";
        return (
          <>
            {signedIn && moved ? (
              <p
                role="status"
                className="flex items-start gap-2 text-xs text-warning"
              >
                <TriangleAlert aria-hidden="true" className="size-4 shrink-0" />
                <span>Saving this ends the server’s sign-in.</span>
              </p>
            ) : null}
            <div
              className="
                flex flex-col gap-2
                sm:flex-row sm:items-center
              "
            >
              <Button
                type="submit"
                size="sm"
                disabled={!changed || blocked || locked}
              >
                Save
              </Button>
              <p
                role="status"
                className="
                  text-xs text-muted-foreground
                  empty:-mt-2
                "
              >
                {status}
              </p>
            </div>
          </>
        );
      }}
    </ServerForm>
  );
}

interface AddServerProps extends Pick<ServerFormProps, "nodes" | "servers"> {
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly botId: number | undefined;
  /** The registration runs: the form waits. */
  readonly busy: boolean;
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
 * which Cancel, Escape and the close button dismiss. Every opening starts
 * with an empty form. React bubbles its keys through the portal to the
 * Settings window, whose shortcuts (Ctrl/Cmd+F) would leave the page under
 * the dialog, so they stop here; Radix hears Escape on the document first.
 */
export function AddServer(props: AddServerProps) {
  return (
    <DialogContent
      aria-describedby={undefined}
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
      className="mcp-dialog-width gap-3 overflow-clip p-4"
    >
      <DialogHeader>
        <DialogTitle>Add MCP server</DialogTitle>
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
  failure,
  onAdd,
}: AddServerProps) {
  const [name, setName] = useState("");
  const [connection, setConnection] = useState(NO_CONNECTION);
  const [access, setAccess] = useState<api.Access>(() =>
    botId !== undefined && bots.some((bot) => bot.id === botId) ? [botId] : [],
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
    >
      {({ blocked }) => (
        <>
          <div className="flex flex-col gap-1">
            <span className="text-sm font-medium text-foreground">
              Bot access
            </span>
            <AccessFields
              selectLabel="Access"
              listLabel="Bots"
              access={access}
              bots={bots}
              labels={labels}
              disabled={busy}
              onChange={setAccess}
            />
          </div>
          {/* Stays in reach at the bottom while a long form scrolls. It stops at
          the overlay's bottom padding, so its fill goes on below it, over
          the form there; the dialog clips that at its own end. */}
          <div
            className="
              sticky bottom-0 z-sticky -mx-4 -mb-4 flex flex-col gap-2
              bg-surface-raised px-4 py-3
              after:absolute after:inset-x-0 after:-bottom-10 after:h-10
              after:bg-surface-raised
            "
          >
            <Problem>{failure}</Problem>
            <DialogFooter className="flex-row justify-end">
              <DialogClose asChild>
                <Button variant="secondary" size="sm">
                  Cancel
                </Button>
              </DialogClose>
              <Button type="submit" size="sm" disabled={busy || blocked}>
                Add server
              </Button>
            </DialogFooter>
          </div>
        </>
      )}
    </ServerForm>
  );
}
