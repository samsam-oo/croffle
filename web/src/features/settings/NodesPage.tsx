import {
  Bot as BotIcon,
  ChevronDown,
  Monitor,
  Unlink,
  WifiOff,
} from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type ReactNode,
  type RefObject,
  type SetStateAction,
} from "react";

import { inDesktopApp } from "../../desktop";
import { t } from "../../i18n";
import {
  Button,
  ConfirmDialog,
  DetailDialog,
  DialogCancel,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
  cn,
} from "../../ui";
import type { Bot, Device, Engine, NodeInfo } from "../connection";
import { MESSAGES } from "../connection/client";
import { problemOf, problemText } from "../connection/problems";
import type { ProblemKey } from "../connection/types";
import { botLabels, displayLabels } from "../labels";
import { AddNode } from "../screen/AddNode";
import {
  NO_NAME_EDIT,
  NodeNameField,
  isShown,
  type NameEdit,
} from "../screen/NodeNameField";
import { nodeLabel } from "../screen/nodeLabel";
import { MCP, grantable } from "../screen/scopes";
import { Address, Exact, deviceName } from "../shell/DevicesList";
import { AccessGroup, NodeApproval, ThisComputer } from "../shell/ThisComputer";
import { useSettingsSheet } from "./detailRoute";
import { EntryLink } from "./EntryLink";
import type { Access } from "./mcp";
import { botCount } from "./McpPage";
import { BotChoices, ScopeChoices, ScopeTags, scopeNames } from "./NodeFields";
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

/** How many nodes wait for approval. */
export function pendingNodes(nodes: readonly NodeInfo[]): number {
  return nodes.filter((node) => node.scopes === 0).length;
}

/** The device whose app runs a linked node, on the same computer. */
interface Owner {
  /** The app can identify its node before Devices has loaded. */
  readonly device: { readonly id: number; readonly name: string } | null;
  /** Whether it is the one in use. */
  readonly current: boolean;
}

/** Scrolls to a failure at the end of a form, away from the pressed button. */
function reveal(failure: HTMLElement | null) {
  if (typeof failure?.scrollIntoView === "function") {
    failure.scrollIntoView({ block: "nearest" });
  }
}

/** Whether both name the same bots, each in ascending order. */
function sameAccess(a: Access, b: Access): boolean {
  if (a === null || b === null) return a === b;
  return a.length === b.length && a.every((id, at) => id === b[at]);
}

function NodeTitle({
  action,
  label,
}: {
  readonly action: string;
  readonly label: string;
}) {
  return (
    <span className="flex min-w-0 items-center gap-3">
      <span
        aria-hidden="true"
        className="
          flex h-10 w-10 shrink-0 items-center justify-center rounded-lg
          bg-input text-foreground
          max-sm:h-8 max-sm:w-8
        "
      >
        <Monitor className="size-5" />
      </span>
      <span className="sr-only">{`${action} · ${label}`}</span>
      <span aria-hidden="true" className="flex min-w-0 flex-col gap-0.5">
        <span className="text-xs font-medium text-muted-foreground">
          {action}
        </span>
        <span className="wrap-anywhere">{label}</span>
      </span>
    </span>
  );
}

function Fact({
  label,
  wide = false,
  children,
}: {
  readonly label: string;
  /** On a phone its value goes below the label, across the row. */
  readonly wide?: boolean;
  readonly children: ReactNode;
}) {
  return (
    <div
      className={cn(
        "flex min-w-0 items-baseline gap-3",
        wide && "max-sm:flex-col max-sm:items-stretch max-sm:gap-1",
      )}
    >
      <dt className="w-1/3 shrink-0 text-muted-foreground">{label}</dt>
      <dd className="min-w-0 flex-1 wrap-anywhere text-foreground">
        {children}
      </dd>
    </div>
  );
}

/**
 * What the engine knows about a node. `device` is its entry among the paired
 * devices, which may load after the node itself. Only its own computer starts
 * a linked node, so here it says where.
 */
function Facts({
  node,
  device,
  owner,
  disabled,
  nameEdit,
  onNameEdit,
  onRename,
}: {
  readonly node: NodeInfo;
  readonly device: Device | undefined;
  readonly owner: Owner | null;
  readonly disabled: boolean;
  readonly nameEdit: NameEdit;
  readonly onNameEdit: Dispatch<SetStateAction<NameEdit>>;
  readonly onRename: Engine["renameNode"];
}) {
  const connected = device?.last_connected_at ?? null;
  const address = device?.last_ip ?? null;
  // The node was last reported before the engine connection was lost.
  let connection = t("nodes.state.unknown");
  if (!disabled) {
    connection = t(node.online ? "nodes.state.online" : "nodes.state.offline");
  }
  return (
    <>
      <dl className="flex min-w-0 flex-col gap-2 text-sm">
        <Fact label={t("nodes.state")}>
          <span role="status" className="inline-flex items-center gap-2">
            <span
              aria-hidden="true"
              className={cn(
                "h-2 w-2 shrink-0 rounded-full forced-color-adjust-none",
                !disabled && node.online ? "bg-success" : "bg-muted-foreground",
              )}
            />
            {connection}
          </span>
          {owner === null || owner.current || disabled || node.online ? null : (
            <span className="block text-muted-foreground">
              {t("nodes.startThere")}
            </span>
          )}
        </Fact>
        {onRename === undefined ? null : (
          <Fact label={t("nodes.name")} wide>
            <NodeNameField
              node={node}
              disabled={disabled}
              edit={nameEdit}
              onEdit={onNameEdit}
              onRename={onRename}
            />
          </Fact>
        )}
        {node.hostname === undefined ? null : (
          <Fact label={t("nodes.hostname")}>{node.hostname}</Fact>
        )}
        {owner === null || owner.device === null ? null : (
          <Fact label={t("nodes.device")} wide>
            <EntryLink
              section="devices"
              id={owner.device.id}
              name={owner.device.name}
            />
          </Fact>
        )}
      </dl>
      <dl className="flex flex-col gap-2 rounded-lg bg-input p-3 text-sm">
        <Fact label={t("nodes.permissions")}>
          {node.scopes === 0 ? (
            <span className="font-medium text-warning">
              {t("nodes.pending")}
            </span>
          ) : (
            scopeNames(node.scopes).join(", ")
          )}
        </Fact>
        {node.scopes === 0 || node.bot_ids === undefined ? null : (
          <Fact label={t("nodes.bots")}>
            {botCount(node.bot_ids?.length ?? null)}
          </Fact>
        )}
      </dl>
      {device === undefined ? null : (
        <dl className="flex min-w-0 flex-col gap-2 text-sm">
          {address === null ? null : (
            <Fact
              label={t(
                connected === null ? "nodes.pairedFrom" : "nodes.address",
              )}
            >
              <Address ip={address} clip={false} />
            </Fact>
          )}
          <Fact label={t("nodes.lastConnected")}>
            {connected === null ? (
              t("nodes.lastConnected.never")
            ) : (
              <Exact time={connected} />
            )}
          </Fact>
          <Fact label={t("nodes.paired")}>
            <Exact time={device.paired_at} />
          </Fact>
        </dl>
      )}
    </>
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
  const [open, setOpen] = useState(false);
  return (
    <ConfirmDialog
      open={open}
      onOpenChange={setOpen}
      trigger={
        <Button
          variant="outline"
          disabled={disabled}
          className="
            text-destructive
            active:text-destructive
          "
        >
          <Unlink aria-hidden="true" className="size-4" />
          {t("nodes.revoke")}
        </Button>
      }
      title={t("nodes.revoke.question", { label })}
      confirm={t("nodes.revoke")}
      destructive
      disabled={disabled}
      onConfirm={() => {
        setOpen(false);
        onRevoke();
      }}
    />
  );
}

/** The withdraw confirmation while it is open. */
interface Withdrawal {
  /** Why the scopes could not be withdrawn. */
  readonly failure: ProblemKey | null;
}

/**
 * Withdraw and Revoke, the buttons of the details, which both ask first.
 * Focus returns to the button that asked, or to the details without it.
 */
function Removal({
  label,
  pending,
  disabled,
  withdrawal,
  details,
  onAsk,
  onWithdraw,
  onRevoke,
}: {
  readonly label: string;
  readonly pending: boolean;
  readonly disabled: boolean;
  readonly withdrawal: Withdrawal | null;
  readonly details: RefObject<HTMLElement | null>;
  /** Opens the withdraw confirmation, or takes it back. */
  readonly onAsk: (asking: boolean) => void;
  readonly onWithdraw: () => void;
  readonly onRevoke: () => void;
}) {
  const withdrawButton = useRef<HTMLButtonElement>(null);
  const failure = withdrawal?.failure ?? null;
  return (
    <>
      {pending ? null : (
        <Button
          ref={withdrawButton}
          variant="outline"
          aria-haspopup="dialog"
          disabled={disabled}
          onClick={() => {
            onAsk(true);
          }}
        >
          {t("nodes.withdraw")}
        </Button>
      )}
      <ConfirmDialog
        open={withdrawal !== null}
        onOpenChange={onAsk}
        title={t("nodes.withdraw.question")}
        problem={failure && problemText(failure)}
        confirm={t("nodes.withdraw.confirm")}
        destructive
        disabled={disabled}
        onConfirm={onWithdraw}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          (withdrawButton.current ?? details.current)?.focus({
            preventScroll: true,
          });
        }}
      />
      <RevokeNode label={label} disabled={disabled} onRevoke={onRevoke} />
    </>
  );
}

/** What may be open of a node, as the address names it. */
type Part = "details" | "scopes";

interface Entry {
  readonly node: NodeInfo;
  /** Its name, numbered when another node has the same one. */
  readonly label: string;
  readonly device: Device | undefined;
  /** The device it is linked with; null for a node paired by hand. */
  readonly owner: Owner | null;
  readonly open: Part | null;
  readonly disabled: boolean;
  /** Granted but not offered by this online node. */
  readonly absent: string;
}

/** A node managed from another computer. */
function NodeRow({
  entry: { node, label, open, disabled, absent },
  remote,
  onOpen,
  remember,
}: {
  readonly entry: Entry;
  /** Don't offer a grant until we know this isn't the desktop app's node. */
  readonly remote: boolean;
  readonly onOpen: (part: Part) => void;
  readonly remember: (button: HTMLButtonElement | null) => void;
}) {
  const pending = node.scopes === 0;
  const [expanded, setExpanded] = useState(open !== null);
  if (open !== null && !expanded) setExpanded(true);
  return (
    <div role="group" aria-label={label} className="flex min-w-0 flex-col">
      <Button
        variant="ghost"
        aria-expanded={expanded}
        onClick={() => {
          setExpanded(!expanded);
        }}
        className="
          w-full justify-start gap-3 rounded-2xl px-5 py-4 text-left
          whitespace-normal
        "
      >
        <Monitor
          aria-hidden="true"
          className="mt-0.5 size-4 shrink-0 text-muted-foreground"
        />
        <div className="flex min-w-0 flex-col gap-1">
          <p className="text-sm font-semibold wrap-anywhere text-foreground">
            <bdi>{label}</bdi>
          </p>{" "}
          <span
            className="
              flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-xs
              text-muted-foreground
            "
          >
            <NodeApproval pending={pending} />{" "}
            {pending || disabled ? null : (
              <span>
                {t(node.online ? "nodes.state.online" : "nodes.state.offline")}
                {" · "}
                {scopeNames(node.scopes).join(", ")}
                {node.bot_ids === undefined
                  ? ""
                  : ` · ${botCount(node.bot_ids?.length ?? null)}`}
              </span>
            )}{" "}
            {disabled || node.online || !pending ? null : (
              <span className="inline-flex items-center gap-1">
                <WifiOff aria-hidden="true" className="size-4" />
                {t("nodes.state.offline")}
              </span>
            )}{" "}
            {absent === "" ? null : (
              <span className="text-warning">
                {t("nodes.absent", { names: absent })}
              </span>
            )}
          </span>
        </div>
        <ChevronDown
          aria-hidden="true"
          className={cn(
            `
              ml-auto size-4 shrink-0 text-muted-foreground transition-transform
              duration-150 ease-standard
            `,
            expanded && "rotate-180",
          )}
        />
      </Button>
      {expanded ? (
        <div className="flex min-w-0 flex-col gap-3 px-5 pb-4">
          {pending ? null : (
            <div className="flex min-w-0 flex-col gap-2">
              <AccessGroup
                label={t("nodes.permissions")}
                name={t("nodes.permissions.allowed")}
              >
                <ScopeTags scopes={node.scopes} />
              </AccessGroup>
              {node.bot_ids === undefined ? null : (
                <AccessGroup
                  label={t("nodes.bots.access")}
                  name={t("nodes.bots.allowed")}
                >
                  <span
                    className="
                      flex items-center gap-1 text-xs text-muted-foreground
                    "
                  >
                    <BotIcon aria-hidden="true" className="size-4 shrink-0" />
                    {botCount(node.bot_ids?.length ?? null)}
                  </span>
                </AccessGroup>
              )}
            </div>
          )}
          <div
            className="
              grid min-w-0 auto-cols-fr grid-flow-col gap-2
              max-sm:w-full
              sm:ml-auto sm:flex sm:flex-wrap
            "
          >
            <Button
              ref={open === "details" ? remember : undefined}
              variant="ghost"
              size="sm"
              className="max-sm:bg-input max-sm:text-foreground"
              aria-haspopup="dialog"
              onClick={() => {
                onOpen("details");
              }}
            >
              {t("nodes.details")}
            </Button>
            {remote ? (
              <Button
                ref={open === "scopes" ? remember : undefined}
                variant={pending ? "default" : "secondary"}
                size="sm"
                aria-haspopup="dialog"
                onClick={() => {
                  onOpen("scopes");
                }}
              >
                {t(pending ? "nodes.access.review" : "nodes.access.edit")}
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}

/**
 * Keep details keyed by node even if its desktop app identifies it late.
 * Back keeps what was chosen or typed, as does a window that changes
 * between the dialog and the sheet; closing the form drops the choices, and
 * asks first unless it was with Cancel.
 * Nothing changes before the engine reports it, and a grant changed there,
 * from any device, closes the form; one that could not be saved stays open
 * with its choices.
 */
function NodeDialogs({
  entry: { node, label, device, owner, open, disabled, absent },
  bots,
  labels,
  error,
  returnFocus,
  onClose,
  onGrant,
  onRename,
  onRevoke,
}: {
  readonly entry: Entry;
  readonly bots: readonly Bot[];
  /** The bots' names, numbered when another bot has the same one. */
  readonly labels: ReadonlyMap<number, string>;
  /** A failure without a place of its own, such as of revoking. */
  readonly error: string | null;
  readonly returnFocus: RefObject<HTMLButtonElement | null>;
  readonly onClose: () => void;
  readonly onGrant: Engine["grant"];
  readonly onRename: Engine["renameNode"];
  readonly onRevoke: () => void;
}) {
  /** What is open, while it is: where a failed grant can show. */
  const detailsBody = useRef<HTMLDivElement>(null);
  const accessBody = useRef<HTMLDivElement>(null);
  const pending = node.scopes === 0;
  /** Null for every bot, also from an engine that does not tell. */
  const access = node.bot_ids ?? null;
  /** What it grants, the same for equal grants however often it is read. */
  const grant = JSON.stringify([node.scopes, node.bot_ids]);
  const [shownGrant, setShownGrant] = useState(grant);
  const known = grantable(node);
  /** The chosen scopes, kept with the bots when Back closes the form. */
  const [chosen, setChosen] = useState<number | null>(null);
  /** An approval starts with every scope, a change with the granted ones. */
  const draft = chosen ?? (pending ? known : node.scopes);
  const [draftAccess, setDraftAccess] = useState(access);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ProblemKey | null>(null);
  const [withdrawal, setWithdrawal] = useState<Withdrawal | null>(null);
  const [nameEdit, setNameEdit] = useState(NO_NAME_EDIT);

  const reset = () => {
    setChosen(null);
    setDraftAccess(access);
    setFailure(null);
  };
  if (shownGrant !== grant) {
    setShownGrant(grant);
    reset();
    setWithdrawal(null);
  }
  // The confirmation is never in the address: it leaves with the details.
  if (withdrawal !== null && open !== "details") setWithdrawal(null);

  // The form closes once the grant it was opened for changes.
  const granted = useRef(grant);
  useLayoutEffect(() => {
    if (granted.current === grant) return;
    granted.current = grant;
    if (open === "scopes") onClose();
  }, [grant, open, onClose]);

  // One at a time, so an older choice never lands after a newer one. The
  // pressed button stays enabled meanwhile to keep the focus. A failure whose
  // place has closed is left to the page, which shows it above the list.
  const save = (
    scopes: number,
    botIds: Access | undefined,
    place: RefObject<HTMLElement | null>,
    onFailure: (problem: ProblemKey | null) => void,
  ) => {
    if (saving) return;
    setSaving(true);
    onFailure(null);
    void onGrant(node.id, scopes, botIds, (message) => {
      if (!isShown(place.current)) return false;
      onFailure(problemOf(message) ?? "connection.unavailable");
      return true;
    }).then(() => {
      setSaving(false);
    });
  };
  const locked = disabled || saving;
  const accessChanged = !sameAccess(draftAccess, access);
  const changed = draft !== (pending ? known : node.scopes) || accessChanged;

  if (open === null) return <DialogExit>{null}</DialogExit>;

  const absence =
    absent === "" ? null : (
      <p className="rounded-lg bg-warning/10 px-3 py-2 text-sm wrap-anywhere">
        {owner === null
          ? t("nodes.absent.mcp")
          : t(owner.current ? "nodes.absent.here" : "nodes.absent.there", {
              names: absent,
            })}
      </p>
    );

  const closeDetails = () => {
    // Leaving the name field saves it, also when a press outside or a swipe
    // closes the details around it.
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
    onClose();
  };
  const closeAccess = () => {
    reset();
    onClose();
  };

  if (open === "details") {
    return (
      <DialogExit>
        <DetailDialog
          key="details"
          title={<NodeTitle action={t("nodes.details")} label={label} />}
          description={t("nodes.details.description")}
          returnFocus={returnFocus}
          onClose={closeDetails}
          footer={
            <Removal
              label={label}
              pending={pending}
              disabled={disabled}
              withdrawal={withdrawal}
              details={detailsBody}
              onAsk={(asking) => {
                setWithdrawal(asking ? { failure: null } : null);
              }}
              onWithdraw={() => {
                save(0, undefined, detailsBody, (problem) => {
                  setWithdrawal({ failure: problem });
                });
              }}
              onRevoke={onRevoke}
            />
          }
        >
          <div
            ref={detailsBody}
            tabIndex={-1}
            className="flex min-w-0 flex-col gap-4 outline-none"
          >
            <Facts
              node={node}
              device={device}
              owner={owner}
              disabled={disabled}
              nameEdit={nameEdit}
              onNameEdit={setNameEdit}
              onRename={onRename}
            />
            {absence}
            <Problem>{error}</Problem>
          </div>
        </DetailDialog>
      </DialogExit>
    );
  }

  return (
    <DialogExit>
      <DetailDialog
        key="scopes"
        size="wide"
        title={
          <NodeTitle
            action={t(
              pending ? "nodes.access.review.title" : "nodes.access.edit",
            )}
            label={label}
          />
        }
        description={t("nodes.access.description")}
        returnFocus={returnFocus}
        // What is being saved is not lost by closing.
        dirty={changed && !saving}
        onClose={closeAccess}
        footer={
          <>
            <DialogCancel />
            <Button
              aria-busy={saving}
              disabled={disabled || draft === 0 || (!pending && !changed)}
              onClick={() => {
                // The bots only when changed here: the engine keeps them if
                // not.
                save(
                  draft,
                  accessChanged ? draftAccess : undefined,
                  accessBody,
                  setFailure,
                );
              }}
            >
              {t(pending ? "nodes.access.approve" : "nodes.access.save")}
            </Button>
          </>
        }
      >
        <div ref={accessBody} className="flex min-w-0 flex-col gap-4">
          {disabled ? (
            <p className="text-sm text-muted-foreground">
              {t("nodes.access.offline")}
            </p>
          ) : null}
          {pending ? null : absence}
          <ScopeChoices
            roomy
            offered={known}
            value={draft}
            onChange={(value) => {
              setChosen(value);
              setFailure(null);
            }}
            disabled={locked}
          />
          {draft === 0 && !disabled ? (
            <p className="text-sm text-muted-foreground">
              {t("nodes.permissions.missing")}
            </p>
          ) : null}
          {node.bot_ids === undefined ? null : (
            <BotChoices
              value={draftAccess}
              bots={bots}
              labels={labels}
              disabled={locked}
              onChange={(value) => {
                setDraftAccess(value);
                setFailure(null);
              }}
            />
          )}
          {failure === null ? null : (
            <div ref={reveal}>
              <Problem>{problemText(failure)}</Problem>
            </div>
          )}
        </div>
      </DetailDialog>
    </DialogExit>
  );
}

/**
 * The paired nodes, grouped by whether they are approved: adding one, approving
 * it, changing or withdrawing what it may do and for which bots, its details,
 * and revoking it. The list only sums a node up; the rest opens over it, one
 * node at a time, as the address names it (see `useSettingsSheet`). The list
 * stays readable while the engine is offline; changes wait until it is back.
 */
export function NodesPage({
  engine,
  bots,
  currentId,
}: {
  readonly engine: NodesEngine;
  readonly bots: readonly Bot[];
  /** The ID of the device in use, or null before the engine confirmed it. */
  readonly currentId: number | null;
}) {
  const { nodes, devices } = engine;
  const desktop = inDesktopApp();
  const linkedId =
    desktop && currentId !== null
      ? devices.find(({ linked_device_id }) => linked_device_id === currentId)
          ?.id
      : undefined;
  const route = useSettingsSheet(NODES_ID);
  const { id: routeId, view, show, close } = route;
  const online = engine.status === "online";
  // The lost connection has its own notice.
  const error = engine.error === MESSAGES.unreachable ? null : engine.error;
  const list = useRef<HTMLDivElement>(null);
  /** The node whose row or dialog had the focus last. */
  const focusedId = useRef<number | null>(null);
  // Only one dialog can be open. Keep its trigger through unmount, when
  // the dialog gives focus back, even after a move into This computer.
  const returnFocus = useRef<HTMLButtonElement>(null);
  // This browser is itself a device, so an empty list has not loaded yet; a
  // node there but not here is still to come.
  const loaded =
    nodes.length > 0 ||
    (devices.length > 0 && devices.every(({ kind }) => kind !== "node"));

  // A revoked node takes its focused button or dialog with it: keep focus
  // here.
  useLayoutEffect(() => {
    const target = focusedId.current;
    if (target === null || nodes.some(({ id }) => id === target)) return;
    focusedId.current = null;
    returnFocus.current = null;
    const focused = document.activeElement;
    if (focused === null || focused === document.body) list.current?.focus();
  }, [nodes]);

  // Neither list has the node, and the device list, never empty, has loaded.
  const missing =
    routeId !== null &&
    online &&
    devices.length > 0 &&
    !nodes.some(({ id }) => String(id) === routeId) &&
    !devices.some(({ id, kind }) => kind === "node" && String(id) === routeId);
  useEffect(() => {
    if (missing) close();
  }, [missing, close]);

  const labels = displayLabels(nodes, nodeLabel);
  const namesOfBots = botLabels(bots);
  const namesOfDevices = displayLabels(devices, deviceName);

  const entries = (localId: number | null | undefined, checking: boolean) => {
    let name: string | undefined;
    let details: ReactNode;
    const waiting: ReactNode[] = [];
    const approved: ReactNode[] = [];
    const dialogs: ReactNode[] = [];
    for (const node of nodes) {
      const local = node.id === localId;
      const label = labels.get(node.id) ?? nodeLabel(node);
      const device = devices.find(({ id }) => id === node.id);
      const ownerId = device?.linked_device_id;
      const ownerName =
        ownerId === undefined ? undefined : namesOfDevices.get(ownerId);
      const ownerDevice =
        ownerId === undefined || ownerName === undefined
          ? null
          : { id: ownerId, name: ownerName };
      const owner =
        local || ownerDevice !== null
          ? { device: ownerDevice, current: local }
          : null;
      // The device list and the app's snapshot arrive independently. Until
      // either identifies the node, a scopes link must not open a grant dialog.
      const remote =
        !local &&
        node.id !== linkedId &&
        (localId !== undefined ||
          (currentId !== null &&
            device !== undefined &&
            (ownerId !== undefined || !checking) &&
            ownerId !== currentId));
      let open: Part | null = null;
      if (String(node.id) === routeId) {
        if (view !== "scopes") open = "details";
        else if (remote) open = "scopes";
      }
      // A linked computer can limit any scope. For a node paired by hand,
      // only MCP has a specific fix the list can point to.
      let absent = 0;
      if (online && node.online) {
        absent =
          owner === null
            ? node.scopes & ~(node.effective ?? 0) & MCP
            : node.scopes & ~(node.effective ?? node.scopes);
      }
      const entry: Entry = {
        node,
        label,
        device,
        owner,
        open,
        disabled: !online,
        absent: absent === 0 ? "" : scopeNames(absent).join(", "),
      };
      const remember = (button: HTMLButtonElement | null) => {
        if (button === null) return;
        focusedId.current = node.id;
        returnFocus.current = button;
      };
      if (local) {
        if (node.name !== undefined || node.hostname !== undefined)
          name = label;
        details = (
          <Button
            ref={open === "details" ? remember : undefined}
            variant="ghost"
            size="sm"
            className="px-2 text-muted-foreground"
            aria-haspopup="dialog"
            onClick={() => {
              show(String(node.id));
            }}
          >
            {t("nodes.details.open")}
          </Button>
        );
      } else {
        const group = node.scopes === 0 ? waiting : approved;
        group.push(
          <li
            key={node.id}
            className="min-w-0"
            onFocus={() => {
              focusedId.current = node.id;
            }}
          >
            <NodeRow
              entry={entry}
              remote={remote}
              remember={remember}
              onOpen={(part) => {
                show(String(node.id), part === "scopes" ? "scopes" : null);
              }}
            />
          </li>,
        );
      }
      dialogs.push(
        <NodeDialogs
          key={node.id}
          entry={entry}
          bots={bots}
          labels={namesOfBots}
          error={error}
          returnFocus={returnFocus}
          onClose={close}
          onGrant={engine.grant}
          onRename={engine.renameNode}
          onRevoke={() => {
            engine.revoke(node.id);
          }}
        />,
      );
    }

    const groups = [
      { title: "nodes.pending" as const, rows: waiting },
      { title: "nodes.connected" as const, rows: approved },
    ].filter(({ rows }) => rows.length > 0);
    const offline = online ? undefined : (
      <span role="status">{t("nodes.offline")}</span>
    );
    const rest = (
      <>
        {groups.length > 0 ? (
          groups.map(({ title, rows }, index) => (
            <SettingsSection
              key={title}
              id={!desktop && index === 0 ? NODES_ID : undefined}
              title={t(title)}
              description={index === 0 ? offline : undefined}
            >
              {index === 0 ? <Problem>{error}</Problem> : null}
              <SettingsGroup>
                <div
                  ref={index === 0 ? list : undefined}
                  tabIndex={-1}
                  className="outline-none"
                >
                  <ul aria-label={t(title)} className="flex flex-col">
                    {rows}
                  </ul>
                </div>
              </SettingsGroup>
            </SettingsSection>
          ))
        ) : (
          <SettingsSection
            id={desktop ? undefined : NODES_ID}
            busy={!loaded && online && error === null}
            description={offline}
          >
            <Problem>{error}</Problem>
            <SettingsGroup>
              <div ref={list} tabIndex={-1} className="outline-none">
                {nodes.length === 0 && online && error === null ? (
                  <div
                    role="status"
                    className="
                      flex flex-col items-center gap-2 px-6 py-8 text-center
                      text-sm text-muted-foreground
                    "
                  >
                    <Monitor aria-hidden="true" className="size-6" />
                    {loaded ? (
                      <p className="text-base font-semibold text-foreground">
                        {t(desktop ? "nodes.empty.paired" : "nodes.empty")}
                      </p>
                    ) : (
                      <p>{t("nodes.loading")}</p>
                    )}
                  </div>
                ) : null}
              </div>
            </SettingsGroup>
          </SettingsSection>
        )}
        {dialogs}
      </>
    );
    return { name, details, rest };
  };

  return (
    <SettingsPage title={t("nodes.title")} action={<AddNode engine={engine} />}>
      {desktop ? (
        <ThisComputer
          id={NODES_ID}
          nodes={nodes}
          linkedId={linkedId}
          route={route}
        >
          {entries}
        </ThisComputer>
      ) : (
        entries(null, false).rest
      )}
    </SettingsPage>
  );
}
