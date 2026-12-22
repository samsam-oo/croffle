import {
  Check,
  ChevronDown,
  Clock,
  Folder,
  Globe,
  Monitor,
  Pencil,
  SquareTerminal,
  Undo2,
  WifiOff,
  type LucideIcon,
} from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
  cn,
} from "../../ui";
import type { Device, Engine, NodeInfo } from "../connection";
import { MESSAGES } from "../connection/client";
import { displayLabels } from "../labels";
import { AddNode } from "../screen/AddNode";
import { NodeNameField } from "../screen/NodeNameField";
import { nodeLabel } from "../screen/nodeLabel";
import {
  BROWSER,
  DEFAULT_SCOPES,
  FILES,
  SCOPES,
  SCREEN,
  SHELL,
} from "../screen/scopes";
import { Problem } from "./Problem";

/** The page's ID in Settings and the DOM ID its search result jumps to. */
export const NODES_ID = "nodes";

/** What the Nodes page reads from and does with the engine. */
export type NodesEngine = Pick<
  Engine,
  | "status"
  | "error"
  | "key"
  | "nodes"
  | "devices"
  | "grant"
  | "revoke"
  | "renameNode"
>;

const when = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});

/** How many nodes wait for approval. */
export function pendingNodes(nodes: readonly NodeInfo[]): number {
  return nodes.filter((node) => node.scopes === 0).length;
}

const SCOPE_ICONS: Readonly<
  Record<(typeof SCOPES)[number]["bit"], LucideIcon>
> = {
  [SHELL]: SquareTerminal,
  [FILES]: Folder,
  [SCREEN]: Monitor,
  [BROWSER]: Globe,
};

/** The monitor that leads a node's row and the empty list. */
function Tile() {
  return (
    <span
      aria-hidden="true"
      className="
        flex h-10 w-10 shrink-0 items-center justify-center rounded-lg
        bg-secondary text-secondary-foreground
      "
    >
      <Monitor className="size-5" />
    </span>
  );
}

/** What an approved node may do, one token per scope. */
function AllowedScopes({ scopes }: { readonly scopes: number }) {
  return (
    <div
      role="group"
      aria-label="Allowed scopes"
      className="col-span-2 col-start-2 flex min-w-0 flex-wrap gap-1"
    >
      {SCOPES.filter(({ bit }) => (scopes & bit) !== 0).map(
        ({ bit, label }) => {
          const Icon = SCOPE_ICONS[bit];
          return (
            <Badge key={bit} variant="secondary">
              <Icon
                aria-hidden="true"
                className="size-4 text-muted-foreground"
              />
              {label}
            </Badge>
          );
        },
      )}
    </div>
  );
}

function ScopeChoices({
  node,
  value,
  onChange,
  disabled,
}: {
  readonly node: NodeInfo;
  readonly value: number;
  readonly onChange: (value: number) => void;
  readonly disabled: boolean;
}) {
  // An engine from before the Browser scope refuses to grant it.
  const choices =
    node.effective === undefined
      ? SCOPES.filter(({ bit }) => bit !== BROWSER)
      : SCOPES;
  return (
    <div className="flex flex-wrap gap-x-4">
      {choices.map(({ bit, label }) => (
        <Checkbox
          key={bit}
          label={label}
          checked={(value & bit) !== 0}
          disabled={disabled}
          onCheckedChange={(checked) => {
            onChange(checked ? value | bit : value & ~bit);
          }}
        />
      ))}
    </div>
  );
}

function Fact({
  label,
  wide = false,
  children,
}: {
  readonly label: string;
  /** Takes a whole line where the facts stand in two columns. */
  readonly wide?: boolean;
  readonly children: ReactNode;
}) {
  return (
    <div
      className={cn(
        "flex min-w-0 items-baseline gap-3",
        wide && "lg:col-span-2",
      )}
    >
      <dt className="w-24 shrink-0 text-muted-foreground">{label}</dt>
      <dd className="min-w-0 flex-1 wrap-anywhere text-foreground">
        {children}
      </dd>
    </div>
  );
}

function Time({ time }: { readonly time: number }) {
  return (
    <time dateTime={new Date(time).toISOString()} className="tabular-nums">
      {when.format(time)}
    </time>
  );
}

/**
 * What the engine knows about a node. `device` is its entry among the paired
 * devices, which may load after the node itself.
 */
function Details({
  node,
  device,
  disabled,
  onRename,
  onUnsaved,
}: {
  readonly node: NodeInfo;
  readonly device: Device | undefined;
  readonly disabled: boolean;
  readonly onRename: Engine["renameNode"];
  /** Told whether the name field holds text that is not saved yet. */
  readonly onUnsaved: (unsaved: boolean) => void;
}) {
  const connected = device?.last_connected_at ?? null;
  const address = device?.last_ip ?? null;
  // The node was last reported before the engine connection was lost.
  let connection = "Unknown while the engine is offline";
  if (!disabled) connection = node.online ? "Online" : "Offline";
  return (
    <dl
      className="
        grid gap-x-6 gap-y-2 text-sm
        lg:grid-cols-2
      "
    >
      {onRename === undefined ? null : (
        <Fact label="Name" wide>
          <NodeNameField
            node={node}
            disabled={disabled}
            onRename={onRename}
            onUnsaved={onUnsaved}
          />
        </Fact>
      )}
      {node.hostname === undefined ? null : (
        <Fact label="Host name">{node.hostname}</Fact>
      )}
      <Fact label="Connection">{connection}</Fact>
      {address === null ? null : (
        <Fact label={connected === null ? "Paired from" : "Address"}>
          <span className="font-mono text-xs">{address}</span>
        </Fact>
      )}
      {device === undefined ? null : (
        <>
          <Fact label="Last connected">
            {connected === null ? (
              "No connection recorded"
            ) : (
              <Time time={connected} />
            )}
          </Fact>
          <Fact label="Paired">
            <Time time={device.paired_at} />
          </Fact>
        </>
      )}
    </dl>
  );
}

/** The Revoke button of a node and its confirmation. */
function RevokeNode({
  label,
  disabled,
  onRevoke,
}: {
  readonly label: string;
  readonly disabled: boolean;
  readonly onRevoke: () => void;
}) {
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          variant="outline"
          size="sm"
          disabled={disabled}
          className="
            text-destructive
            active:text-destructive
          "
        >
          Revoke
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle className="wrap-anywhere">Revoke {label}?</DialogTitle>
          <DialogDescription>
            It loses access right away, for every bot. To use it again, pair it
            with a new link.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">Cancel</Button>
          </DialogClose>
          <DialogClose asChild>
            <Button
              variant="destructive"
              disabled={disabled}
              onClick={onRevoke}
            >
              Revoke
            </Button>
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

type Mode = "view" | "edit" | "withdraw";

/** A form under the name; on a phone it takes the row's whole width. */
const FORM = `
  col-span-3 col-start-1 flex min-w-0 flex-col items-start gap-2 outline-none
  sm:col-span-2 sm:col-start-2
`;

/**
 * One node: its name, state, and scopes, with the form that changes them,
 * and its details, which hold Withdraw and Revoke.
 * Nothing changes before the engine reports it, and a grant changed there,
 * from any device, closes an open form. When the controls holding focus are
 * replaced, focus moves to the new ones, or back to the button that opened
 * them, instead of being lost.
 */
function NodeRow({
  node,
  label,
  device,
  disabled,
  onGrant,
  onRename,
  onRevoke,
}: {
  readonly node: NodeInfo;
  /** Its name, numbered when another node has the same one. */
  readonly label: string;
  readonly device: Device | undefined;
  readonly disabled: boolean;
  readonly onGrant: Engine["grant"];
  readonly onRename: Engine["renameNode"];
  readonly onRevoke: () => void;
}) {
  const nameId = useId();
  const detailsId = useId();
  const pending = node.scopes === 0;
  const [scopes, setScopes] = useState(node.scopes);
  const [draft, setDraft] = useState(pending ? DEFAULT_SCOPES : node.scopes);
  const [mode, setMode] = useState<Mode>("view");
  const [open, setOpen] = useState(false);
  const [unsaved, setUnsaved] = useState(false);
  // Details closed while the name is not saved yet stay until it is, so a
  // failure is seen.
  const shown = open || unsaved;
  const row = useRef<HTMLDivElement>(null);
  /** The open form, of which there is one at most. */
  const panel = useRef<HTMLDivElement>(null);

  if (scopes !== node.scopes) {
    setScopes(node.scopes);
    setDraft(pending ? DEFAULT_SCOPES : node.scopes);
    setMode("view");
  }

  const form = pending ? "pending" : mode;
  const shownForm = useRef(form);
  useLayoutEffect(() => {
    const previous = shownForm.current;
    if (previous === form) return;
    shownForm.current = form;
    const focused = document.activeElement;
    if (focused !== null && focused !== document.body) return;
    const next =
      form === "view"
        ? row.current?.querySelector<HTMLElement>(
            `[data-opens="${previous}"]:not(:disabled)`,
          )
        : panel.current;
    (next ?? row.current)?.focus();
  }, [form]);

  const cancel = (
    <Button
      variant="ghost"
      size="sm"
      onClick={() => {
        setMode("view");
      }}
    >
      Cancel
    </Button>
  );
  let body: ReactNode;
  switch (form) {
    case "pending":
      body = (
        <div ref={panel} tabIndex={-1} className={cn(FORM)}>
          <p className="text-sm text-muted-foreground">
            It does nothing until you approve it. Clear any scope it should not
            have.
            {node.effective === undefined
              ? null
              : " Choose Browser only for a browser node."}
          </p>
          <ScopeChoices
            node={node}
            value={draft}
            onChange={setDraft}
            disabled={disabled}
          />
          <Button
            size="sm"
            disabled={disabled || draft === 0}
            onClick={() => {
              onGrant(node.id, draft);
            }}
          >
            <Check aria-hidden="true" className="size-4" />
            Approve node
          </Button>
        </div>
      );
      break;
    case "edit":
      body = (
        <div ref={panel} tabIndex={-1} className={cn(FORM)}>
          <ScopeChoices
            node={node}
            value={draft}
            onChange={setDraft}
            disabled={disabled}
          />
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              disabled={disabled || draft === 0 || draft === node.scopes}
              onClick={() => {
                onGrant(node.id, draft);
                setMode("view");
              }}
            >
              Save scopes
            </Button>
            {cancel}
          </div>
        </div>
      );
      break;
    case "withdraw":
    case "view":
      body = <AllowedScopes scopes={node.scopes} />;
      break;
  }
  const StateIcon = pending ? Clock : Check;

  return (
    <div
      ref={row}
      role="group"
      aria-labelledby={nameId}
      tabIndex={-1}
      className="grid step-columns gap-3 p-3 outline-none"
    >
      <Tile />
      <div
        className="
          col-span-2 col-start-2 flex min-w-0 flex-col justify-center
          sm:col-span-1
        "
      >
        <p
          id={nameId}
          className="truncate text-base font-semibold text-foreground"
        >
          {label}
        </p>
        <p
          className="
            flex flex-wrap items-center gap-x-3 text-sm text-muted-foreground
          "
        >
          <span
            className={cn(
              "inline-flex items-center gap-1 font-medium",
              pending ? "text-warning" : "text-success",
            )}
          >
            <StateIcon aria-hidden="true" className="size-4" />
            {pending ? "Pending approval" : "Approved"}
          </span>
          {node.online ? null : (
            <span className="inline-flex items-center gap-1">
              <WifiOff aria-hidden="true" className="size-4" />
              Offline
            </span>
          )}
        </p>
      </div>
      {body}
      <div
        className="
          col-span-3 col-start-1 flex min-h-10 items-center justify-end gap-1
          sm:col-span-1 sm:col-start-3 sm:row-start-1 sm:self-start
        "
      >
        {pending || mode === "edit" ? null : (
          <Button
            variant="secondary"
            size="sm"
            disabled={disabled}
            data-opens="edit"
            onClick={() => {
              setDraft(node.scopes);
              setMode("edit");
            }}
          >
            <Pencil aria-hidden="true" className="size-4" />
            Edit scopes
          </Button>
        )}
        <Button
          variant="ghost"
          size="sm"
          aria-expanded={shown}
          aria-controls={shown ? detailsId : undefined}
          onClick={() => {
            // The details take an open withdraw confirmation with them.
            if (open && mode === "withdraw") setMode("view");
            setOpen(!open);
          }}
        >
          Details
          <ChevronDown
            aria-hidden="true"
            className={cn(
              `
                size-4 transition-transform duration-150 ease-standard
                motion-reduce:transition-none
              `,
              shown && "rotate-180",
            )}
          />
        </Button>
      </div>
      {shown ? (
        <div
          id={detailsId}
          // Details closed over an unsaved name stay open once used again,
          // so saving it does not take the focus or a confirmation away.
          onFocus={() => {
            setOpen(true);
          }}
          className="
            col-span-3 col-start-1 flex min-w-0 flex-col gap-3 rounded-lg
            bg-surface-sunken p-3
          "
        >
          <Details
            node={node}
            device={device}
            disabled={disabled}
            onRename={onRename}
            onUnsaved={setUnsaved}
          />
          {form === "withdraw" ? (
            <div
              ref={panel}
              tabIndex={-1}
              className="flex flex-col items-start gap-2 outline-none"
            >
              <p className="text-sm wrap-anywhere text-foreground">
                Withdraw every scope? {label} stays paired and waits for
                approval again.
              </p>
              <div className="flex flex-wrap gap-2">
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={disabled}
                  onClick={() => {
                    onGrant(node.id, 0);
                    setMode("view");
                  }}
                >
                  Withdraw scopes
                </Button>
                {cancel}
              </div>
            </div>
          ) : (
            <div className="flex flex-wrap gap-2">
              {pending ? null : (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={disabled}
                  data-opens="withdraw"
                  onClick={() => {
                    setOpen(true);
                    setMode("withdraw");
                  }}
                >
                  <Undo2 aria-hidden="true" className="size-4" />
                  Withdraw
                </Button>
              )}
              <RevokeNode
                label={label}
                disabled={disabled}
                onRevoke={onRevoke}
              />
            </div>
          )}
        </div>
      ) : null}
    </div>
  );
}

/**
 * The paired nodes, those waiting for approval first: adding one, approving
 * it, changing or withdrawing what it may do, its details, and revoking it.
 * Every bot shares them. The list stays readable while the engine is
 * offline; changes wait until it is back.
 */
export function NodesPage({ engine }: { readonly engine: NodesEngine }) {
  const { nodes, devices, error } = engine;
  const online = engine.status === "online";
  const list = useRef<HTMLDivElement>(null);
  /** The node last confirmed for revoking, until its row leaves. */
  const revoking = useRef<number | null>(null);
  // This browser is itself a device, so an empty list has not loaded yet; a
  // node there but not here is still to come.
  const loaded =
    nodes.length > 0 ||
    (devices.length > 0 && devices.every(({ kind }) => kind !== "node"));

  // The revoked row takes its focused button with it: keep focus here.
  useLayoutEffect(() => {
    const target = revoking.current;
    if (target === null || nodes.some(({ id }) => id === target)) return;
    revoking.current = null;
    const focused = document.activeElement;
    if (focused === null || focused === document.body) list.current?.focus();
  }, [nodes]);

  let empty = "No nodes yet. Choose Add node to pair a computer.";
  if (!loaded) {
    empty = online
      ? "The node list is loading."
      : "Nodes show here once the engine is connected.";
  }
  const labels = displayLabels(nodes, nodeLabel);
  const ordered = [
    ...nodes.filter((node) => node.scopes === 0),
    ...nodes.filter((node) => node.scopes !== 0),
  ];

  return (
    <SettingsPage
      title="Nodes"
      description="All bots share the computers and permissions you approve here."
      action={<AddNode engine={engine} />}
    >
      <SettingsSection
        id={NODES_ID}
        busy={!loaded && online}
        description={
          online ? undefined : (
            <span role="status">Connect to the engine to change nodes.</span>
          )
        }
      >
        <Problem>{error === MESSAGES.unreachable ? null : error}</Problem>
        <SettingsGroup layout="list">
          <div ref={list} tabIndex={-1} className="outline-none">
            {nodes.length === 0 ? (
              <div
                className="
                  flex items-center gap-3 rounded-xl bg-surface-raised p-3
                "
              >
                <Tile />
                <p
                  role="status"
                  className="min-w-0 text-sm text-muted-foreground"
                >
                  {empty}
                </p>
              </div>
            ) : (
              <ul aria-label="Nodes" className="flex flex-col gap-2">
                {ordered.map((node) => (
                  <li key={node.id} className="rounded-xl bg-surface-raised">
                    <NodeRow
                      node={node}
                      label={labels.get(node.id) ?? nodeLabel(node)}
                      device={devices.find(({ id }) => id === node.id)}
                      disabled={!online}
                      onGrant={engine.grant}
                      onRename={engine.renameNode}
                      onRevoke={() => {
                        revoking.current = node.id;
                        engine.revoke(node.id);
                      }}
                    />
                  </li>
                ))}
              </ul>
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>
    </SettingsPage>
  );
}
