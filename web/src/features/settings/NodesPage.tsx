import {
  Bot as BotIcon,
  Check,
  Clock,
  Info,
  Monitor,
  Pencil,
  WifiOff,
} from "lucide-react";
import {
  Fragment,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type ReactNode,
  type RefObject,
  type SetStateAction,
} from "react";

import {
  Button,
  Checkbox,
  DetailSheet,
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
  usePhoneLayout,
} from "../../ui";
import type { Bot, Device, Engine, NodeInfo } from "../connection";
import { MESSAGES } from "../connection/client";
import { botLabels, displayLabels } from "../labels";
import { AddNode } from "../screen/AddNode";
import {
  NO_NAME_EDIT,
  NodeNameField,
  isShown,
  type NameEdit,
} from "../screen/NodeNameField";
import { nodeLabel } from "../screen/nodeLabel";
import { BROWSER, MCP, SCOPES, grantable } from "../screen/scopes";
import { Address, Exact, deviceName } from "../shell/DevicesList";
import { useSettingsSheet } from "./detailRoute";
import { EntryLink } from "./EntryLink";
import type { Access } from "./mcp";
import { botCount } from "./McpPage";
import { AccessFields } from "./McpServerForm";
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
  readonly id: number;
  /** What the Devices page calls it. */
  readonly name: string;
  /** Whether it is the one in use. */
  readonly current: boolean;
}

/** Whether both name the same bots, each in ascending order. */
function sameAccess(a: Access, b: Access): boolean {
  if (a === null || b === null) return a === b;
  return a.length === b.length && a.every((id, at) => id === b[at]);
}

/** What the scope bits are called, in their usual order. */
export function scopeNames(scopes: number): string[] {
  return SCOPES.filter(({ bit }) => (scopes & bit) !== 0).map(
    ({ label }) => label,
  );
}

/** The monitor that leads a node's row and the empty list. */
function Tile() {
  return (
    <span
      aria-hidden="true"
      className="
        flex h-10 w-10 shrink-0 items-center justify-center rounded-lg
        bg-secondary text-secondary-foreground
        max-sm:h-8 max-sm:w-8 max-sm:self-center
      "
    >
      <Monitor className="size-5" />
    </span>
  );
}

/** What an approved node may do. */
function AllowedScopes({ scopes }: { readonly scopes: number }) {
  return (
    <span role="group" aria-label="Allowed scopes">
      {scopeNames(scopes).map((name, at) => (
        <Fragment key={name}>
          {at === 0 ? null : ", "}
          <span>{name}</span>
        </Fragment>
      ))}
    </span>
  );
}

/** Which bots may use an approved node. */
function AllowedBots({ access }: { readonly access: Access }) {
  return (
    <span
      role="group"
      aria-label="Allowed bots"
      className="inline-flex min-w-0 items-center gap-1"
    >
      <BotIcon aria-hidden="true" className="size-4 shrink-0" />
      {botCount(access === null ? null : access.length)}
    </span>
  );
}

/** The bots that may use a node, chosen with its scopes and saved with them. */
export function BotChoices({
  value,
  bots,
  labels,
  disabled,
  onChange,
}: {
  readonly value: Access;
  readonly bots: readonly Pick<Bot, "id" | "name">[];
  readonly labels: ReadonlyMap<number, string>;
  readonly disabled: boolean;
  readonly onChange: (value: Access) => void;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-2 border-t border-border pt-4">
      <span className="text-sm font-medium text-foreground">Bot access</span>
      <AccessFields
        selectLabel="Bot access"
        listLabel="Bots"
        access={value}
        bots={bots}
        labels={labels}
        disabled={disabled}
        preserveUnknown
        onChange={onChange}
      />
    </div>
  );
}

/** The scopes in `offered`, each a checkbox. */
export function ScopeChoices({
  offered,
  value,
  onChange,
  disabled,
  roomy = false,
}: {
  readonly offered: number;
  readonly value: number;
  readonly onChange: (value: number) => void;
  readonly disabled: boolean;
  /** Whether it is in a roomy `NodeDialog`, where every scope fits one row. */
  readonly roomy?: boolean;
}) {
  const labelId = useId();
  return (
    <div
      role="group"
      aria-labelledby={labelId}
      className="flex min-w-0 flex-col gap-1"
    >
      <span id={labelId} className="text-sm font-medium text-foreground">
        Permissions
      </span>
      <div
        className={cn(
          "grid grid-cols-2 gap-x-4",
          roomy ? "sm:grid-cols-5" : "sm:grid-cols-3",
        )}
      >
        {SCOPES.filter(({ bit }) => (offered & bit) !== 0).map(
          ({ bit, label }) => (
            <Checkbox
              key={bit}
              label={label}
              checked={(value & bit) !== 0}
              disabled={disabled}
              onCheckedChange={(checked) => {
                onChange(checked ? value | bit : value & ~bit);
              }}
            />
          ),
        )}
      </div>
    </div>
  );
}

export function Fact({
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
  let connection = "Unknown while the engine is offline";
  if (!disabled) connection = node.online ? "Online" : "Offline";
  return (
    <dl className="flex min-w-0 flex-col gap-3 text-sm">
      {onRename === undefined ? null : (
        <Fact label="Name" wide>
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
        <Fact label="Host name">{node.hostname}</Fact>
      )}
      {owner === null ? null : (
        <Fact label="Device" wide>
          <EntryLink section="devices" id={owner.id} name={owner.name} />
        </Fact>
      )}
      <Fact label="Connection">
        {connection}
        {owner === null || disabled || node.online ? null : (
          <span className="block text-muted-foreground">
            Start it from the croffle menu on {owner.current ? "this" : "that"}{" "}
            computer.
          </span>
        )}
      </Fact>
      {address === null ? null : (
        <Fact label={connected === null ? "Paired from" : "Address"}>
          <Address ip={address} clip={false} />
        </Fact>
      )}
      {device === undefined ? null : (
        <>
          <Fact label="Last connected">
            {connected === null ? (
              "No connection recorded"
            ) : (
              <Exact time={connected} />
            )}
          </Fact>
          <Fact label="Paired">
            <Exact time={device.paired_at} />
          </Fact>
        </>
      )}
    </dl>
  );
}

/** The Revoke button of a node and its confirmation. */
function RevokeNode({
  label,
  owner,
  disabled,
  onRevoke,
}: {
  readonly label: string;
  readonly owner: Owner | null;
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
            It loses access right away, for every bot.{" "}
            {owner === null
              ? "To use it again, pair it with a new link."
              : `The device ${owner.name} stays paired. To use the node again, set it up from the croffle menu on ${owner.current ? "this" : "that"} computer.`}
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

/** The withdraw confirmation while it is open. */
interface Withdrawal {
  /** Why the scopes could not be withdrawn. */
  readonly failure: string | null;
}

/**
 * Withdraw, which asks in its own place, and Revoke, which asks in a dialog.
 * Focus moves to the question, and back to the button that asked it.
 */
function Removal({
  label,
  owner,
  pending,
  keepsBots,
  disabled,
  saving,
  withdrawal,
  onAsk,
  onWithdraw,
  onRevoke,
}: {
  readonly label: string;
  readonly owner: Owner | null;
  readonly pending: boolean;
  /** Whether a choice of bots outlives the scopes. */
  readonly keepsBots: boolean;
  readonly disabled: boolean;
  readonly saving: boolean;
  readonly withdrawal: Withdrawal | null;
  /** Opens the withdraw confirmation, or takes it back. */
  readonly onAsk: (asking: boolean) => void;
  readonly onWithdraw: () => void;
  readonly onRevoke: () => void;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const withdrawButton = useRef<HTMLButtonElement>(null);
  const asking = withdrawal !== null;
  const wasAsking = useRef(asking);
  useLayoutEffect(() => {
    if (wasAsking.current === asking) return;
    wasAsking.current = asking;
    const focused = document.activeElement;
    if (focused !== null && focused !== document.body) return;
    const next = asking ? null : withdrawButton.current;
    (next ?? panel.current)?.focus({ preventScroll: true });
  }, [asking]);

  return (
    <div
      ref={panel}
      tabIndex={-1}
      className="
        flex min-w-0 flex-col gap-3 border-t border-border pt-4 outline-none
      "
    >
      {withdrawal === null ? (
        <div className="flex flex-wrap gap-2">
          {pending ? null : (
            <Button
              ref={withdrawButton}
              variant="outline"
              size="sm"
              disabled={disabled}
              onClick={() => {
                onAsk(true);
              }}
            >
              Withdraw
            </Button>
          )}
          <RevokeNode
            label={label}
            owner={owner}
            disabled={disabled}
            onRevoke={onRevoke}
          />
        </div>
      ) : (
        <>
          <p className="text-sm wrap-anywhere text-foreground">
            Withdraw every scope? {label} stays paired and waits for approval
            again.
            {keepsBots ? " Its choice of bots is kept." : null}
          </p>
          <Problem>{withdrawal.failure}</Problem>
          <DialogFooter>
            <Button
              variant="secondary"
              onClick={() => {
                onAsk(false);
              }}
            >
              Cancel
            </Button>
            <Button
              variant="destructive"
              aria-busy={saving}
              disabled={disabled}
              onClick={onWithdraw}
            >
              Withdraw scopes
            </Button>
          </DialogFooter>
        </>
      )}
    </div>
  );
}

/**
 * What is open of a node, over the list: a dialog, or a phone's sheet. Open
 * for as long as it is rendered, as `DetailSheet` is, with the same focus and
 * Escape. In both the title, Close, and `footer` stay while the rest scrolls.
 */
export function NodeDialog({
  phone,
  title,
  description,
  returnFocus,
  onClose,
  roomy = false,
  footer,
  children,
}: {
  readonly phone: boolean;
  readonly title: string;
  /** For assistive technology only. */
  readonly description: string;
  /** What had the focus before, such as the button that opens it. */
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onClose: () => void;
  /** A wider dialog with more padding; a phone's sheet stays the same. */
  readonly roomy?: boolean;
  /** What stays in reach below, such as the buttons of a long form. */
  readonly footer?: ReactNode;
  readonly children: ReactNode;
}) {
  if (phone) {
    return (
      <DetailSheet
        title={title}
        description={description}
        returnFocus={returnFocus}
        footer={footer}
        onClose={onClose}
      >
        {children}
      </DetailSheet>
    );
  }
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent
        className={cn(
          `
            max-h-full gap-0 overflow-hidden p-0
            focus:outline-none
          `,
          roomy ? "node-dialog-width" : "mcp-dialog-width",
        )}
        onOpenAutoFocus={(event) => {
          event.preventDefault();
          const content = event.currentTarget;
          if (content instanceof HTMLElement) {
            content.focus({ preventScroll: true });
          }
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          const focused = document.activeElement;
          if (focused === null || focused === document.body) {
            returnFocus.current?.focus();
          }
        }}
        onEscapeKeyDown={(event) => {
          // An edited name takes Escape for itself.
          const { target } = event;
          if (
            target instanceof Element &&
            target.closest("[data-settings-escape]") !== null
          ) {
            event.preventDefault();
          }
        }}
        // The Settings window's shortcuts must not reach the page below.
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
      >
        {/* The padding at the end is the place of the dialog's own Close. */}
        <div
          className={cn(
            "shrink-0 pr-16",
            roomy ? "pt-6 pb-3 pl-6" : "pt-5 pb-3 pl-4",
          )}
        >
          <DialogTitle className="wrap-anywhere">{title}</DialogTitle>
        </div>
        <DialogDescription className="sr-only">{description}</DialogDescription>
        {/* Its padding, also around what scrolls into view, keeps focus
            outlines whole. */}
        <div className="min-h-0 scroll-py-2 overflow-y-auto overscroll-contain">
          <div
            className={cn(
              "min-w-0 pt-1",
              roomy ? "px-6 pb-6" : "px-4 pb-4",
              footer !== undefined && "pb-1",
            )}
          >
            {children}
          </div>
        </div>
        {footer === undefined ? null : (
          <div
            className={cn(
              "min-w-0 shrink-0 pt-3",
              roomy ? "px-6 pb-6" : "px-4 pb-4",
            )}
          >
            {footer}
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}

/** What may be open of a node, as the address names it. */
type Part = "details" | "scopes";

/**
 * One node in the list: its name, state, scopes, and bots, with a button for
 * its details, which hold Withdraw and Revoke, and one for the form that
 * approves it or changes its access. The address says which of the two is
 * open. Back keeps what was chosen or typed, as does a window that changes
 * between the dialog and the sheet; closing the form drops the choices.
 * Nothing changes before the engine reports it, and a grant changed there,
 * from any device, closes the form; one that could not be saved stays open
 * with its choices. On a narrow phone the buttons show icons, beside the name.
 */
function NodeRow({
  node,
  label,
  bots,
  labels,
  device,
  owner,
  open,
  phone,
  error,
  disabled,
  onOpen,
  onClose,
  onGrant,
  onRename,
  onRevoke,
}: {
  readonly node: NodeInfo;
  /** Its name, numbered when another node has the same one. */
  readonly label: string;
  readonly bots: readonly Bot[];
  /** The bots' names, numbered when another bot has the same one. */
  readonly labels: ReadonlyMap<number, string>;
  readonly device: Device | undefined;
  /** The device it is linked with; null for a node paired by hand. */
  readonly owner: Owner | null;
  /** What is open of it; null while the address names another node, or none. */
  readonly open: Part | null;
  readonly phone: boolean;
  /** A failure without a place of its own, such as of revoking. */
  readonly error: string | null;
  readonly disabled: boolean;
  readonly onOpen: (part: Part) => void;
  readonly onClose: () => void;
  readonly onGrant: Engine["grant"];
  readonly onRename: Engine["renameNode"];
  readonly onRevoke: () => void;
}) {
  const nameId = useId();
  const detailsButton = useRef<HTMLButtonElement>(null);
  const accessButton = useRef<HTMLButtonElement>(null);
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
  const [failure, setFailure] = useState<string | null>(null);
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
    onFailure: (message: string | null) => void,
  ) => {
    if (saving) return;
    setSaving(true);
    onFailure(null);
    void onGrant(node.id, scopes, botIds, (message) => {
      if (!isShown(place.current)) return false;
      onFailure(message);
      return true;
    }).then(() => {
      setSaving(false);
    });
  };
  const locked = disabled || saving;
  const accessChanged = !sameAccess(draftAccess, access);

  /**
   * What an online node is granted here but does not offer. A linked node's
   * computer may not allow or have it; one paired by hand may lack any scope
   * for its own reasons, but MCP is one its user can turn on.
   */
  let absent = 0;
  if (!disabled && node.online) {
    absent =
      owner === null
        ? node.scopes & ~(node.effective ?? 0) & MCP
        : node.scopes & ~(node.effective ?? node.scopes);
  }
  const absentNames = scopeNames(absent).join(", ");
  const absence =
    absent === 0 ? null : (
      <p className="text-sm text-muted-foreground">
        {owner === null
          ? "This node is not offering MCP right now. If it stays so, update the node. If CROFFLE_NODE_SCOPES is set there, add mcp to it and restart the node."
          : `Not allowed or not available on ${owner.current ? "this" : "that"} computer, so still off: ${absentNames}.`}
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

  const details = (
    <div ref={detailsBody} className="flex min-w-0 flex-col gap-4">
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
      <Removal
        label={label}
        owner={owner}
        pending={pending}
        keepsBots={access !== null}
        disabled={disabled}
        saving={saving}
        withdrawal={withdrawal}
        onAsk={(asking) => {
          setWithdrawal(asking ? { failure: null } : null);
        }}
        onWithdraw={() => {
          save(0, undefined, detailsBody, (message) => {
            setWithdrawal({ failure: message });
          });
        }}
        onRevoke={onRevoke}
      />
    </div>
  );

  const form = (
    <div ref={accessBody} className="flex min-w-0 flex-col gap-4">
      {pending ? (
        <p className="text-sm text-muted-foreground">
          It does nothing until you approve it. Clear any scope it should not
          have.
          {owner === null
            ? null
            : ` Only what is also allowed on ${owner.current ? "this" : "that"} computer works.`}
        </p>
      ) : (
        absence
      )}
      <ScopeChoices
        offered={known}
        value={draft}
        onChange={(value) => {
          setChosen(value);
          setFailure(null);
        }}
        disabled={locked}
      />
      {pending && (known & (BROWSER | MCP)) !== 0 ? (
        <div className="flex flex-col gap-2 text-xs text-muted-foreground">
          {(known & BROWSER) === 0 ? null : (
            <p>
              Browser lets bots use this node&apos;s own browser, and works only
              with agent-browser and Chrome or Chromium set up there. The
              default browser needs no node.
            </p>
          )}
          {(known & MCP) === 0 ? null : (
            <p>
              MCP lets bots use the MCP servers you connect through this node.
              Together with Shell, that includes programs you enter as a command
              in MCP servers.
            </p>
          )}
        </div>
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
      <Problem>{failure}</Problem>
      <DialogFooter>
        <Button variant="secondary" onClick={closeAccess}>
          Cancel
        </Button>
        <Button
          aria-busy={saving}
          disabled={
            disabled ||
            draft === 0 ||
            (!pending && draft === node.scopes && !accessChanged)
          }
          onClick={() => {
            // The bots only when changed here: the engine keeps them if not.
            save(
              draft,
              accessChanged ? draftAccess : undefined,
              accessBody,
              setFailure,
            );
          }}
        >
          {pending ? "Approve node" : "Save access"}
        </Button>
      </DialogFooter>
    </div>
  );
  const StateIcon = pending ? Clock : Check;

  return (
    <div
      role="group"
      aria-labelledby={nameId}
      className="
        grid step-columns gap-x-3 gap-y-0.5 p-3
        max-sm:gap-x-2 max-sm:py-2
      "
    >
      <Tile />
      <div className="flex min-w-0 flex-col justify-center gap-0.5">
        <p
          id={nameId}
          className="truncate text-base font-semibold text-foreground"
        >
          {label}
        </p>
        <p
          className="
            flex flex-wrap items-center gap-x-3 text-sm text-muted-foreground
            max-sm:gap-x-2 max-sm:text-xs
          "
        >
          <span
            className={cn(
              "inline-flex items-center gap-1 font-medium",
              pending ? "text-warning" : "text-success",
            )}
          >
            <StateIcon
              aria-hidden="true"
              className="
                size-4
                max-sm:hidden
              "
            />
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
      {pending ? null : (
        <div
          className="
            col-span-2 col-start-2 row-start-2 flex min-w-0 flex-col gap-0.5
            text-sm text-muted-foreground
            max-sm:text-xs
            sm:col-span-1 sm:col-start-2
          "
        >
          <div className="flex flex-wrap items-center gap-x-3">
            <AllowedScopes scopes={node.scopes} />
            {node.bot_ids === undefined ? null : (
              <AllowedBots access={access} />
            )}
          </div>
          {absent === 0 ? null : <p>Not available: {absentNames}</p>}
        </div>
      )}
      <div
        className={cn(
          `
            col-start-3 row-start-1 flex items-center justify-end
            sm:gap-1
          `,
          // The span alone would reset the row it starts in.
          !pending && "sm:row-span-2 sm:row-start-1",
        )}
      >
        <Button
          ref={detailsButton}
          variant="ghost"
          size="sm"
          aria-haspopup="dialog"
          onClick={() => {
            onOpen("details");
          }}
        >
          <Info
            aria-hidden="true"
            className="
              size-5
              sm:hidden
            "
          />
          <span className="max-sm:sr-only">Details</span>
        </Button>
        <Button
          ref={accessButton}
          variant={pending ? "default" : "secondary"}
          size="sm"
          aria-haspopup="dialog"
          onClick={() => {
            onOpen("scopes");
          }}
        >
          {pending ? (
            "Review"
          ) : (
            <>
              <Pencil
                aria-hidden="true"
                className="
                  size-5
                  sm:hidden
                "
              />
              <span className="max-sm:sr-only">Edit access</span>
            </>
          )}
        </Button>
      </div>
      {open === "details" ? (
        <NodeDialog
          key="details"
          phone={phone}
          title={`Details · ${label}`}
          description="Its name and connection, and removing what it may do."
          returnFocus={detailsButton}
          onClose={closeDetails}
        >
          {details}
        </NodeDialog>
      ) : null}
      {open === "scopes" ? (
        <NodeDialog
          key="scopes"
          phone={phone}
          title={`${pending ? "Review" : "Edit"} access · ${label}`}
          description="What bots may do on this node, and which bots may use it."
          returnFocus={accessButton}
          onClose={closeAccess}
        >
          {form}
        </NodeDialog>
      ) : null}
    </div>
  );
}

/**
 * The paired nodes, those waiting for approval first: adding one, approving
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
  const phone = usePhoneLayout();
  const { id: routeId, view, show, close } = useSettingsSheet(NODES_ID);
  const online = engine.status === "online";
  // The lost connection has its own notice.
  const error = engine.error === MESSAGES.unreachable ? null : engine.error;
  const list = useRef<HTMLDivElement>(null);
  /** The node whose row, or what is open of it, had the focus last. */
  const focusedId = useRef<number | null>(null);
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

  let empty = "No nodes yet. Choose Add node to pair a computer.";
  if (!loaded) {
    empty = online
      ? "The node list is loading."
      : "Nodes show here once the engine is connected.";
  }
  const labels = displayLabels(nodes, nodeLabel);
  const namesOfBots = botLabels(bots);
  const namesOfDevices = displayLabels(devices, deviceName);
  const ownerOf = (device: Device | undefined): Owner | null => {
    const id = device?.linked_device_id;
    const name = id === undefined ? undefined : namesOfDevices.get(id);
    return id === undefined || name === undefined
      ? null
      : { id, name, current: id === currentId };
  };
  const ordered = [
    ...nodes.filter((node) => node.scopes === 0),
    ...nodes.filter((node) => node.scopes !== 0),
  ];

  return (
    <SettingsPage
      title="Nodes"
      description="Approve computers here, and choose what bots may do on them."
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
        <Problem>{error}</Problem>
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
                {ordered.map((node) => {
                  const device = devices.find(({ id }) => id === node.id);
                  let open: Part | null = null;
                  if (String(node.id) === routeId) {
                    open = view === "scopes" ? "scopes" : "details";
                  }
                  return (
                    <li
                      key={node.id}
                      className="rounded-xl bg-surface-raised"
                      // Also from its dialog, which React puts in here.
                      onFocus={() => {
                        focusedId.current = node.id;
                      }}
                    >
                      <NodeRow
                        node={node}
                        label={labels.get(node.id) ?? nodeLabel(node)}
                        bots={bots}
                        labels={namesOfBots}
                        device={device}
                        owner={ownerOf(device)}
                        open={open}
                        phone={phone}
                        error={error}
                        disabled={!online}
                        onOpen={(part) => {
                          show(
                            String(node.id),
                            part === "scopes" ? "scopes" : null,
                          );
                        }}
                        onClose={close}
                        onGrant={engine.grant}
                        onRename={engine.renameNode}
                        onRevoke={() => {
                          engine.revoke(node.id);
                        }}
                      />
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>
    </SettingsPage>
  );
}
