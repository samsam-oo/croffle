import {
  ChevronDown,
  Clock,
  Laptop,
  MonitorSmartphone,
  Server,
  Smartphone,
  Tablet,
} from "lucide-react";
import {
  Fragment,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { dateFormat, t } from "../../i18n";
import type { Device, Engine } from "../connection";
import { displayLabels } from "../labels";
import { NO_NAME_EDIT, NodeNameField } from "../screen/NodeNameField";
import { nodeLabel } from "../screen/nodeLabel";
import { useSettingsDetail } from "../settings/detailRoute";
import { EntryLink } from "../settings/EntryLink";
import {
  Badge,
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  SettingsGroup,
  SettingsSection,
  cn,
} from "../../ui";

/** The full date and time, for a device's details; it ends in `clock`. */
const exact = dateFormat({ dateStyle: "medium", timeStyle: "short" });
const clock = dateFormat({ timeStyle: "short" });
/** Month, day and time, for the one-line summary of a device. */
const brief = dateFormat({
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
});
/** The summary's format for a time outside the current year. */
const briefWithYear = dateFormat({
  year: "numeric",
  month: "short",
  day: "numeric",
  hour: "numeric",
  minute: "2-digit",
});

/** Device shapes of the platforms the engine names in a client description. */
const PLATFORM_SHAPES: Readonly<
  Record<string, "phone" | "tablet" | "computer">
> = {
  iPhone: "phone",
  Android: "phone",
  iPad: "tablet",
  Windows: "computer",
  macOS: "computer",
  Linux: "computer",
  ChromeOS: "computer",
};

/** What a device goes by: a node's name, or a device's client, if any. */
export function deviceName(device: Device): string {
  return device.kind === "node"
    ? nodeLabel(device)
    : (device.client ?? t("shell.device.unnamed"));
}

/**
 * Where a device appears: a collapsed row, an opened row, or the revoke
 * confirmation. On phones a collapsed row cuts a long address short, and
 * the list leaves the last connection time to the opened details.
 */
type View = "closed" | "open" | "confirm";

/**
 * A server for a node; otherwise the shape of the device's platform: the
 * text after the last " on " of its client ("Chrome on macOS"), or all of it
 * when it names only the platform. Unknown or missing platforms get the
 * generic device icon.
 */
function DeviceGlyph({ device }: { readonly device: Device }) {
  if (device.kind === "node") {
    return (
      <Server
        className="
          size-4
          sm:size-5
        "
      />
    );
  }
  const client = device.client ?? "";
  const at = client.lastIndexOf(" on ");
  switch (PLATFORM_SHAPES[at === -1 ? client : client.slice(at + 4)]) {
    case "phone":
      return (
        <Smartphone
          className="
            size-4
            sm:size-5
          "
        />
      );
    case "tablet":
      return (
        <Tablet
          className="
            size-4
            sm:size-5
          "
        />
      );
    case "computer":
      return (
        <Laptop
          className="
            size-4
            sm:size-5
          "
        />
      );
    default:
      return (
        <MonitorSmartphone
          className="
            size-4
            sm:size-5
          "
        />
      );
  }
}

function When({
  time,
  format,
}: {
  readonly time: number;
  readonly format: (time: number) => string;
}) {
  return (
    <time
      dateTime={new Date(time).toISOString()}
      className="break-keep tabular-nums"
    >
      {format(time)}
    </time>
  );
}

/**
 * The full date and time of a detail. A line too narrow for both breaks
 * only between the date and the time, never inside either, so a time does
 * not lose its AM or PM to the next line.
 */
export function Exact({ time }: { readonly time: number }) {
  const hour = clock(time);
  const before = exact(time).slice(0, -hour.length);
  const date = before.replace(/[\s,]+$/u, "");
  return (
    <time dateTime={new Date(time).toISOString()} className="tabular-nums">
      <span className="whitespace-nowrap">{date}</span>
      {before.slice(date.length)}
      <span className="whitespace-nowrap">{hour}</span>
    </time>
  );
}

/**
 * An IP address, in mono so its digits read apart. A long IPv6 address
 * wraps after a colon rather than stranding its last characters; clipped,
 * it stays on one line on phones and ends in an ellipsis instead. Chromium
 * breaks at a `<wbr>` even without wrapping, so those are then hidden.
 */
export function Address({
  ip,
  clip,
}: {
  readonly ip: string;
  readonly clip: boolean;
}) {
  return (
    <span
      className={cn(
        "min-w-0 font-mono text-xs",
        clip
          ? `
            max-sm:truncate
            sm:wrap-anywhere
          `
          : "wrap-anywhere",
      )}
    >
      {Array.from(ip.matchAll(/[^:]*:/g), (group) => (
        <Fragment key={group.index}>
          {group[0]}
          <wbr className={cn(clip && "max-sm:hidden")} />
        </Fragment>
      ))}
      {ip.slice(ip.lastIndexOf(":") + 1)}
    </span>
  );
}

/**
 * Where and when the engine last saw the device, on one quiet line: its
 * address and last connection; the address it paired from while it has not
 * connected since; or, paired before the engine recorded either, that none
 * is known. It never claims the device is online now. On phones a list row
 * keeps the time beside an address only for screen readers: an opened row
 * states it in full, and a collapsed one shows the address alone, cut
 * short when it is long.
 */
function Seen({
  device,
  view,
}: {
  readonly device: Device;
  readonly view: View;
}) {
  const { last_ip: ip, last_connected_at: connected } = device;
  const clip = view === "closed";
  let content: ReactNode = t("shell.device.neverConnected");
  if (connected !== null) {
    const year = new Date(connected).getFullYear() === new Date().getFullYear();
    content = (
      <>
        {ip === null ? null : (
          <>
            <Address ip={ip} clip={clip} />{" "}
          </>
        )}
        <span
          className={cn(
            "inline-flex shrink-0 items-center gap-1",
            ip !== null &&
              view !== "confirm" &&
              `
                sr-only
                sm:not-sr-only
              `,
          )}
        >
          <Clock
            role="img"
            aria-label={t("shell.device.lastConnected")}
            className="size-4"
          />{" "}
          <When time={connected} format={year ? brief : briefWithYear} />
        </span>
      </>
    );
  } else if (ip !== null) {
    content = (
      <>
        <span className="shrink-0 whitespace-nowrap">
          {t("shell.device.pairedFrom")}
        </span>{" "}
        <Address ip={ip} clip={clip} />
      </>
    );
  }
  return (
    <span
      className={cn(
        `
          flex min-w-0 items-center gap-x-3 text-sm font-normal
          text-muted-foreground
          sm:flex-wrap
        `,
        clip ? "max-sm:grow max-sm:basis-0" : "max-sm:grow max-sm:flex-wrap",
      )}
    >
      {content}
    </span>
  );
}

function DeviceIcon({
  device,
  current,
}: {
  readonly device: Device;
  readonly current: boolean;
}) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        `
          flex h-8 w-8 shrink-0 items-center justify-center rounded-md
          sm:h-10 sm:w-10 sm:rounded-lg
        `,
        current ? "text-foreground" : "text-muted-foreground",
      )}
    >
      <DeviceGlyph device={device} />
    </span>
  );
}

/**
 * Icon, name, the "This device" mark for this browser, and the line of
 * where and when it was last seen: a device as the list and the revoke
 * confirmation show it. From `sm` up the mark is a pill beside the name;
 * on phones the name has the first line to itself and the mark is a small
 * label that leads the second line, before the address.
 */
function Heading({
  device,
  label,
  current,
  view,
}: {
  readonly device: Device;
  readonly label: string;
  readonly current: boolean;
  readonly view: View;
}) {
  return (
    <>
      <DeviceIcon device={device} current={current} />
      <span
        className="
          flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-0.5
          sm:flex-col sm:flex-nowrap sm:items-stretch
        "
      >
        <span
          className="
            contents
            sm:flex sm:flex-wrap sm:items-center sm:gap-x-2 sm:gap-y-1
          "
        >
          <span
            className="
              text-sm font-semibold wrap-break-word
              max-sm:basis-full
            "
          >
            {label}
          </span>{" "}
          {current ? (
            <>
              <Badge
                variant="success"
                className="max-sm:bg-transparent max-sm:p-0"
              >
                {t("shell.device.current")}
              </Badge>{" "}
            </>
          ) : null}
        </span>{" "}
        <Seen device={device} view={view} />
      </span>
    </>
  );
}

function Fact({
  label,
  children,
}: {
  readonly label: string;
  readonly children: ReactNode;
}) {
  return (
    <div
      className="
        flex items-baseline justify-between gap-3
        sm:justify-start
      "
    >
      <dt
        className="
          shrink-0 whitespace-nowrap text-muted-foreground
          sm:w-24
        "
      >
        {label}
      </dt>
      <dd
        className="
          min-w-0 text-right text-foreground
          sm:flex-1 sm:text-left
        "
      >
        {children}
      </dd>
    </div>
  );
}

/** What a device and the node its app runs know of each other. */
interface Link {
  /** The node linked with this device, by its name in the list. */
  readonly node: { readonly id: number; readonly name: string } | null;
  /** The name of the device this node is linked with, likewise. */
  readonly owner: string | null;
}

/**
 * One device: a header that opens its details, a node's name to change, the
 * full times, what it is linked with, and Revoke. `label` tells it apart from
 * the other entries.
 * On phones every detail is a label and value at either edge, and Revoke
 * takes the full width below. A row closed while its name is not saved yet
 * stays open until it is, so a failure is seen.
 */
function DeviceRow({
  device,
  label,
  link: { node, owner },
  current,
  open,
  disabled,
  onToggle,
  onRename,
  onRevoke,
}: {
  readonly device: Device;
  readonly label: string;
  readonly link: Link;
  readonly current: boolean;
  readonly open: boolean;
  readonly disabled: boolean;
  readonly onToggle: () => void;
  readonly onRename: Engine["renameNode"] | undefined;
  readonly onRevoke: () => void;
}) {
  const details = useId();
  const [nameEdit, setNameEdit] = useState(NO_NAME_EDIT);
  const shown = open || nameEdit.text !== null;
  const row = useRef<HTMLLIElement>(null);
  // A link, Back, or Forward may open a row out of view. This runs after the
  // page's own scroll to the top, and never for a row the user is in.
  useEffect(() => {
    const element = row.current;
    if (
      open &&
      element !== null &&
      !element.contains(document.activeElement) &&
      typeof element.scrollIntoView === "function"
    ) {
      element.scrollIntoView({ block: "nearest" });
    }
  }, [open]);
  return (
    <li ref={row} className="rounded-2xl">
      <Button
        variant="ghost"
        aria-expanded={shown}
        aria-controls={shown ? details : undefined}
        data-settings-opened={open ? "" : undefined}
        className="
          w-full justify-start gap-3 rounded-2xl px-5 py-4 text-left font-normal
          whitespace-normal text-foreground
          hover:bg-secondary hover:text-foreground
          active:bg-accent
        "
        onClick={onToggle}
      >
        <Heading
          device={device}
          label={label}
          current={current}
          view={shown ? "open" : "closed"}
        />
        <ChevronDown
          aria-hidden="true"
          className={cn(
            `
              size-4 shrink-0 text-muted-foreground transition-transform
              duration-150 ease-standard
            `,
            shown && "rotate-180",
          )}
        />
      </Button>
      {shown ? (
        <div
          id={details}
          className="
            flex flex-col gap-2 px-3 pt-2 pb-3 text-sm
            motion-safe:animate-fade-in
            sm:gap-3 sm:pl-16
          "
        >
          <dl
            className="
              flex flex-col gap-2
              sm:gap-1
            "
          >
            {device.kind === "node" && onRename !== undefined ? (
              <Fact label={t("shell.device.name")}>
                <NodeNameField
                  node={device}
                  disabled={disabled}
                  edit={nameEdit}
                  onEdit={setNameEdit}
                  onRename={onRename}
                />
              </Fact>
            ) : null}
            {owner === null ? null : (
              <Fact label={t("shell.device.device")}>{owner}</Fact>
            )}
            {device.last_connected_at === null ? null : (
              <Fact label={t("shell.device.lastConnected")}>
                <Exact time={device.last_connected_at} />
              </Fact>
            )}
            <Fact label={t("shell.device.paired")}>
              <Exact time={device.paired_at} />
            </Fact>
          </dl>
          {node === null ? null : (
            <div
              className="
                flex min-w-0 items-center justify-between gap-3
                sm:justify-start
              "
            >
              <span className="shrink-0 text-muted-foreground">
                {t("shell.device.node")}
              </span>
              <EntryLink section="nodes" id={node.id} name={node.name} />
            </div>
          )}
          <Button
            variant="secondary"
            size="sm"
            className="
              max-sm:mt-2 max-sm:w-full max-sm:text-sm
              sm:self-end
            "
            disabled={disabled}
            aria-label={t("shell.device.revokeOf", { name: label })}
            data-device={device.id}
            onClick={onRevoke}
          >
            {t("shell.device.revoke")}
          </Button>
        </div>
      ) : null}
    </li>
  );
}

/** A device asked to be revoked, by the label its row had then. */
interface Target {
  readonly device: Device;
  readonly label: string;
}

/**
 * Asks before revoking `target`, shown with the address and times that tell
 * it apart from entries of the same name.
 */
function ConfirmRevoke({
  target,
  node,
  own,
  onCancel,
  onConfirm,
  onClosed,
}: {
  readonly target: Target | null;
  /** The name of the node that goes with `target` as it is linked now. */
  readonly node: string | null;
  readonly own: boolean;
  readonly onCancel: () => void;
  readonly onConfirm: (id: number) => void;
  /** Moves focus once the confirmation for `id` has closed. */
  readonly onClosed: (id: number) => void;
}) {
  return (
    <Dialog
      open={target !== null}
      onOpenChange={(open) => {
        if (!open) onCancel();
      }}
    >
      {target === null ? null : (
        <DialogContent
          {...(node === null ? { "aria-describedby": undefined } : {})}
          onCloseAutoFocus={(event) => {
            // Without a trigger Radix would focus nothing: return focus here.
            event.preventDefault();
            onClosed(target.device.id);
          }}
        >
          <DialogHeader>
            <DialogTitle>
              {t("shell.device.revoke.title", { name: target.label })}
            </DialogTitle>
            {node === null ? null : (
              <DialogDescription>
                {t("shell.device.revoke.node", { node })}
              </DialogDescription>
            )}
          </DialogHeader>
          <div className="flex flex-col gap-2 rounded-xl bg-surface-sunken p-3">
            <div className="flex gap-3">
              <Heading
                device={target.device}
                label={target.label}
                current={own}
                view="confirm"
              />
            </div>
            <dl
              className="
                text-sm
                sm:ml-10 sm:pl-3
              "
            >
              <Fact label={t("shell.device.paired")}>
                <Exact time={target.device.paired_at} />
              </Fact>
            </dl>
          </div>
          <DialogFooter>
            <DialogClose asChild>
              <Button variant="secondary">{t("shell.cancel")}</Button>
            </DialogClose>
            <Button
              variant="destructive"
              onClick={() => {
                onConfirm(target.device.id);
              }}
            >
              {t("shell.device.revoke")}
            </Button>
          </DialogFooter>
        </DialogContent>
      )}
    </Dialog>
  );
}

/**
 * Paired devices of this engine, for the Devices page of Settings: this
 * device first, then the others in the engine's order, each a summary that
 * opens its details and Revoke, one at a time, named in the address. Entries
 * of the same name are numbered in the engine's order. Revoking asks first
 * and is not applied locally: the row leaves once the engine reports it. The
 * confirmation is not part of the address and leaves with the details. Closing
 * it returns focus to the row's Revoke button, or to the list once the row
 * has left. A device whose app runs a node leads to that node on the Nodes
 * page, and revoking it names the node that goes with it.
 */
export function DevicesList({
  devices,
  currentId,
  onRename,
  onRevoke,
  disabled,
  id,
}: {
  readonly devices: readonly Device[];
  /** This browser's device ID, or null before the engine confirmed it. */
  readonly currentId: number | null;
  /** Names a node; without it names are only shown. */
  readonly onRename?: Engine["renameNode"] | undefined;
  readonly onRevoke: (id: number) => void;
  readonly disabled: boolean;
  /** Element ID of the list, for a Settings search target. */
  readonly id?: string | undefined;
}) {
  const { id: routeId, show } = useSettingsDetail("devices");
  const [pending, setPending] = useState<Target | null>(null);
  if (pending !== null && String(pending.device.id) !== routeId) {
    setPending(null);
  }
  const list = useRef<HTMLUListElement>(null);
  /** The device last confirmed for revoking, until its row leaves. */
  const revoking = useRef<number | null>(null);
  const returnFocus = (target: number) => {
    const button = list.current?.querySelector<HTMLButtonElement>(
      `button[data-device="${String(target)}"]`,
    );
    if (button === null || button === undefined || button.disabled) {
      list.current?.focus();
    } else {
      button.focus();
    }
  };
  // A Revoke button holding focus leaves with its row: keep focus in the
  // list instead of dropping it to the page body.
  useLayoutEffect(() => {
    const target = revoking.current;
    if (target === null || devices.some((device) => device.id === target)) {
      return;
    }
    revoking.current = null;
    const focused = document.activeElement;
    if (focused === null || focused === document.body) list.current?.focus();
  }, [devices]);

  // The list always has this browser, so an empty one has not loaded yet.
  const missing =
    routeId !== null &&
    !disabled &&
    devices.length > 0 &&
    !devices.some((device) => String(device.id) === routeId);
  useEffect(() => {
    if (missing) show(null, null, "replace");
  }, [missing, show]);

  const ordered = devices.filter((device) => device.id !== currentId);
  const current = devices.find((device) => device.id === currentId);
  if (current !== undefined) ordered.unshift(current);
  const labels = displayLabels(devices, deviceName);
  const nodesByOwner = new Map(
    devices.map((device) => [device.linked_device_id, device]),
  );
  const linkOf = ({ id: of, linked_device_id: ownerId }: Device): Link => {
    const node = nodesByOwner.get(of);
    return {
      node:
        node === undefined
          ? null
          : { id: node.id, name: labels.get(node.id) ?? deviceName(node) },
      owner: ownerId === undefined ? null : (labels.get(ownerId) ?? null),
    };
  };

  let rows: ReactNode;
  if (devices.length === 0) {
    rows = (
      <p
        role="status"
        className="
          flex settings-row items-center rounded-xl bg-surface-raised px-3
          text-sm text-muted-foreground
        "
      >
        {t("shell.device.loading")}
      </p>
    );
  } else {
    rows = (
      <ul
        ref={list}
        tabIndex={-1}
        aria-label={t("shell.device.list")}
        className="flex flex-col outline-none"
      >
        {ordered.map((device) => {
          const label = labels.get(device.id) ?? deviceName(device);
          const rowId = String(device.id);
          const open = rowId === routeId;
          return (
            <DeviceRow
              key={device.id}
              device={device}
              label={label}
              link={linkOf(device)}
              current={device.id === currentId}
              open={open}
              disabled={disabled}
              onToggle={() => {
                show(open ? null : rowId);
              }}
              onRename={onRename}
              onRevoke={() => {
                // A row kept open by an unsaved name may not be the one named.
                if (!open) show(rowId);
                setPending({ device, label });
              }}
            />
          );
        })}
      </ul>
    );
  }

  return (
    <SettingsSection
      title={t("nodes.devices.connected")}
      description={t("nodes.devices.explanation")}
    >
      <SettingsGroup id={id}>{rows}</SettingsGroup>
      <ConfirmRevoke
        target={pending}
        node={
          pending === null ? null : (linkOf(pending.device).node?.name ?? null)
        }
        own={pending?.device.id === currentId}
        onCancel={() => {
          setPending(null);
        }}
        onConfirm={(target) => {
          revoking.current = target;
          setPending(null);
          onRevoke(target);
        }}
        onClosed={returnFocus}
      />
    </SettingsSection>
  );
}
