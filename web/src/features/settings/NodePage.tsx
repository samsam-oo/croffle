import { Monitor } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type ReactNode,
  type Ref,
  type RefObject,
  type SetStateAction,
} from "react";

import { t } from "../../i18n";
import {
  Button,
  ConfirmButton,
  DetailFooter,
  DetailPage,
  DialogExit,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  Switch,
  cn,
} from "../../ui";
import type { Bot } from "../connection";
import { problemOf, problemText } from "../connection/problems";
import type { ProblemKey } from "../connection/types";
import {
  NO_NAME_EDIT,
  NodeNameField,
  isShown,
  type NameEdit,
} from "../screen/NodeNameField";
import { SCOPES, grantable } from "../screen/scopes";
import { Address, Exact } from "../shell/DevicesList";
import { EntryLink } from "./EntryLink";
import { FormProblem } from "./FormProblem";
import type { Access } from "./mcp";
import { botCount } from "./McpPage";
import { AccessFields } from "./McpServerForm";
import type { NodeEntry, NodesEngine } from "./nodeEntries";
import { scopeNames } from "./NodeFields";
import { NodeUpdateCard } from "./NodeUpdate";
import type { NodeUpdate } from "./nodeUpdates";
import { OpenRow } from "./OpenRow";
import { Problem } from "./Problem";

const SCOPE_HINTS = {
  1: "nodes.can.shell",
  2: "nodes.can.files",
  4: "nodes.can.screen",
  8: "nodes.can.browser",
  16: "nodes.can.mcp",
} as const;

/** Whether both name the same bots, each in ascending order. */
function sameAccess(a: Access, b: Access): boolean {
  if (a === null || b === null) return a === b;
  return a.length === b.length && a.every((id, at) => id === b[at]);
}

/** Whether it is connected, as a colour beside words that say so. */
export function NodeDot({ online }: { readonly online: boolean }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        "inline-block h-2 w-2 shrink-0 rounded-full forced-color-adjust-none",
        online ? "bg-success" : "bg-muted-foreground",
      )}
    />
  );
}

/**
 * What the node is called and whether it is connected. "Rename" puts a field
 * in place of the name, which Enter or leaving it saves and Escape closes.
 */
function NodeHeading({
  ref,
  entry: { node, label, owner },
  disabled,
  edit,
  onEdit,
  onRename,
  note,
}: {
  readonly ref: Ref<HTMLDivElement>;
  readonly entry: NodeEntry;
  readonly disabled: boolean;
  readonly edit: NameEdit;
  readonly onEdit: Dispatch<SetStateAction<NameEdit>>;
  readonly onRename: NodesEngine["renameNode"];
  /** What just happened, for assistive technology. */
  readonly note: string;
}) {
  const [renaming, setRenaming] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const field = useRef<HTMLDivElement>(null);
  const shown = renaming || edit.text !== null;
  // The button and the field take each other's place, and so the focus.
  const wasShown = useRef(false);
  useLayoutEffect(() => {
    if (shown === wasShown.current) return;
    wasShown.current = shown;
    if (shown) {
      const input = field.current?.querySelector("input");
      input?.focus({ preventScroll: true });
      input?.select();
    } else if (
      document.activeElement === null ||
      document.activeElement === document.body
    ) {
      button.current?.focus({ preventScroll: true });
    }
  }, [shown]);
  // The engine last reported it before the connection was lost.
  const state = disabled
    ? "nodes.state.unknown"
    : node.online
      ? "nodes.state.online"
      : "nodes.state.offline";
  return (
    <div
      ref={ref}
      tabIndex={-1}
      className="flex min-w-0 items-center gap-3 px-5 outline-none"
    >
      <span
        aria-hidden="true"
        className="
          flex h-8 w-8 shrink-0 items-center justify-center text-foreground
          sm:h-10 sm:w-10
        "
      >
        <Monitor className="size-6" />
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        {shown && onRename !== undefined ? (
          <div
            ref={field}
            data-settings-escape=""
            onBlur={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget)) {
                setRenaming(false);
              }
            }}
            onKeyDown={(event) => {
              if (
                (event.key === "Enter" || event.key === "Escape") &&
                !event.nativeEvent.isComposing
              ) {
                setRenaming(false);
              }
            }}
          >
            <NodeNameField
              node={node}
              disabled={disabled}
              edit={edit}
              onEdit={onEdit}
              onRename={onRename}
            />
          </div>
        ) : (
          // A wide window has it in the title right above.
          <p
            className="
              text-base font-semibold wrap-anywhere text-foreground
              md:hidden
            "
          >
            <bdi>{label}</bdi>
          </p>
        )}
        <p
          role="status"
          className="flex items-center gap-2 text-sm text-muted-foreground"
        >
          <NodeDot online={!disabled && node.online} />
          {t(state)}
        </p>
        {owner === null || owner.current || disabled || node.online ? null : (
          <p className="text-sm text-muted-foreground">
            {t("nodes.startThere")}
          </p>
        )}
      </div>
      {onRename === undefined || shown ? null : (
        <Button
          ref={button}
          variant="secondary"
          size="sm"
          disabled={disabled}
          onClick={() => {
            setRenaming(true);
          }}
        >
          {t("nodes.rename")}
        </Button>
      )}
      <p role="status" className="sr-only">
        {note}
      </p>
    </div>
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
    <div className="flex min-w-0 items-baseline gap-3">
      <dt className="w-1/3 shrink-0 text-muted-foreground">{label}</dt>
      <dd className="min-w-0 flex-1 wrap-anywhere text-foreground select-text">
        {children}
      </dd>
    </div>
  );
}

/** Which of its permissions the computer does not offer. */
function Absence({ children }: { readonly children: string | null }) {
  return children === null ? null : (
    <p className="rounded-lg bg-warning/10 px-3 py-2 text-sm wrap-anywhere">
      {children}
    </p>
  );
}

/** What is known of the computer. */
function NodeFacts({
  entry: { node, device, owner },
  version,
}: {
  readonly entry: NodeEntry;
  /** Empty while the node has not told it. */
  readonly version: string;
}) {
  const connected = device?.last_connected_at ?? null;
  const address = device?.last_ip ?? null;
  return (
    <SettingsSection title={t("nodes.info")}>
      <SettingsGroup>
        <dl className="flex min-w-0 flex-col gap-2 px-5 py-4 text-sm">
          {version === "" ? null : (
            <Fact label={t("nodes.version")}>{version}</Fact>
          )}
          {node.hostname === undefined ? null : (
            <Fact label={t("nodes.hostname")}>{node.hostname}</Fact>
          )}
          {owner === null || owner.device === null ? null : (
            <Fact label={t("nodes.device")}>
              <EntryLink
                section="devices"
                id={owner.device.id}
                name={owner.device.name}
              />
            </Fact>
          )}
          {device === undefined ? null : (
            <>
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
            </>
          )}
        </dl>
      </SettingsGroup>
    </SettingsSection>
  );
}

/** The bar that saves what was changed, or approves a node that waits. */
function SaveBar({
  ref,
  pending,
  changed,
  saving,
  disabled,
  onRevert,
  onSave,
}: {
  readonly ref: Ref<HTMLParagraphElement>;
  readonly pending: boolean;
  readonly changed: boolean;
  readonly saving: boolean;
  readonly disabled: boolean;
  readonly onRevert: () => void;
  readonly onSave: () => void;
}) {
  return (
    <DetailFooter>
      <p ref={ref} role="status" className="mr-auto text-sm">
        {t(changed ? "nodes.unsaved" : "nodes.approve.hint")}
      </p>
      {changed ? (
        <Button variant="ghost" size="sm" disabled={saving} onClick={onRevert}>
          {t("nodes.revert")}
        </Button>
      ) : null}
      {/* Stays enabled while it saves, to keep the focus. */}
      <Button size="sm" aria-busy={saving} disabled={disabled} onClick={onSave}>
        {t(pending ? "nodes.access.approve" : "nodes.save")}
      </Button>
    </DetailFooter>
  );
}

/** What was chosen here and not saved yet. */
interface Draft {
  /** The grant it was chosen over; another one drops it. */
  readonly over: string;
  readonly scopes: number;
  readonly access: Access;
}

/**
 * Everything about one node on a page: its name, its update, what bots may do
 * with it and which ones, its computer, and taking all of that away.
 *
 * Nothing changes before the engine reports it. A grant changed meanwhile,
 * from any device, drops what was chosen here, and one that could not be saved
 * keeps it. The node that runs in the app of this computer sets its access
 * there, where the app asks its user.
 */
export function NodePage({
  entry,
  bots,
  botNames,
  update,
  engine: { status, error, grant: onGrant, renameNode: onRename },
  returnFocus,
  onClose,
  onUpdate,
  onAccess,
  onRevoke,
}: {
  readonly entry: NodeEntry;
  readonly bots: readonly Bot[];
  /** The bots' names, numbered when another bot has the same one. */
  readonly botNames: ReadonlyMap<number, string>;
  readonly update: NodeUpdate | undefined;
  readonly engine: NodesEngine;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onClose: () => void;
  readonly onUpdate: (force: boolean) => void;
  /** Opens the access of the node of this computer, in its own form. */
  readonly onAccess: () => void;
  readonly onRevoke: () => void;
}) {
  const { node, label, owner, access: place, absent } = entry;
  const offline = status !== "online";
  const pending = node.scopes === 0;
  const known = grantable(node);
  const grant = JSON.stringify([node.scopes, node.bot_ids]);
  /** An approval starts with every scope, a change with the granted ones. */
  const base: Draft = {
    over: grant,
    scopes: pending ? known : node.scopes,
    // Null for every bot, also from an engine that does not tell.
    access: node.bot_ids ?? null,
  };
  const [draft, setDraft] = useState<Draft | null>(null);
  const shown = draft?.over === grant ? draft : base;
  const accessChanged = !sameAccess(shown.access, base.access);
  const changed = shown.scopes !== base.scopes || accessChanged;
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ProblemKey | null>(null);
  const [withdrawal, setWithdrawal] = useState<ProblemKey | null>(null);
  const [nameEdit, setNameEdit] = useState(NO_NAME_EDIT);
  const [choosing, setChoosing] = useState(false);
  const heading = useRef<HTMLDivElement>(null);
  const bar = useRef<HTMLParagraphElement>(null);
  const botsBar = useRef<HTMLParagraphElement>(null);
  const botsRow = useRef<HTMLButtonElement>(null);

  // What the engine reports ends what was asked for, and may take the button
  // that asked for it, with the focus.
  const [reported, setReported] = useState(grant);
  const [asked, setAsked] = useState(false);
  const [saved, setSaved] = useState(false);
  if (reported !== grant) {
    setReported(grant);
    setSaved(asked);
    setAsked(false);
    setFailure(null);
    setWithdrawal(null);
  }
  useLayoutEffect(() => {
    const focused = document.activeElement;
    if (focused === null || focused === document.body) {
      heading.current?.focus({ preventScroll: true });
    }
  }, [grant]);

  const choose = (next: Partial<Omit<Draft, "over">>) => {
    setDraft({ ...shown, ...next });
    setFailure(null);
    setSaved(false);
  };
  const revert = () => {
    setDraft(null);
    setFailure(null);
  };
  // One at a time, so an older choice never lands after a newer one. A
  // failure whose place has closed is left to the list.
  const send = (
    scopes: number,
    botIds: Access | undefined,
    places: readonly RefObject<HTMLElement | null>[],
    onFailure: (problem: ProblemKey | null) => void,
  ) => {
    if (saving) return;
    setSaving(true);
    setAsked(true);
    setSaved(false);
    onFailure(null);
    void onGrant(node.id, scopes, botIds, (message) => {
      setAsked(false);
      if (!places.some(({ current }) => isShown(current))) return false;
      onFailure(problemOf(message) ?? "connection.unavailable");
      return true;
    }).then(() => {
      setSaving(false);
    });
  };
  const locked = offline || saving;

  const saveBar = (ref: Ref<HTMLParagraphElement>) =>
    place === "here" && (pending || changed) ? (
      <SaveBar
        ref={ref}
        pending={pending}
        changed={changed}
        saving={saving}
        disabled={offline || shown.scopes === 0}
        onRevert={revert}
        onSave={() => {
          // The bots only when changed here: the engine keeps them if not.
          send(
            shown.scopes,
            accessChanged ? shown.access : undefined,
            [bar, botsBar],
            setFailure,
          );
        }}
      />
    ) : null;
  const problem = (
    <FormProblem>{failure === null ? null : problemText(failure)}</FormProblem>
  );
  const scopeProblem =
    shown.scopes === 0 && !offline ? t("nodes.permissions.missing") : undefined;
  const absence =
    absent === "" || pending
      ? null
      : owner === null
        ? t("nodes.absent.mcp")
        : t(owner.current ? "nodes.absent.here" : "nodes.absent.there", {
            names: absent,
          });
  const removal = "-ml-3 text-sm";

  return (
    <DetailPage
      title={label}
      returnFocus={returnFocus}
      // What is being saved is not lost by leaving.
      dirty={
        (changed && !saving) || (nameEdit.text !== null && !nameEdit.saving)
      }
      onClose={onClose}
    >
      <NodeHeading
        ref={heading}
        entry={entry}
        disabled={offline}
        edit={nameEdit}
        onEdit={setNameEdit}
        onRename={onRename}
        note={saved && !changed ? t("nodes.saved") : ""}
      />
      <NodeUpdateCard
        update={update}
        label={label}
        app={owner !== null}
        disabled={offline}
        onStart={onUpdate}
      />
      <SettingsSection
        title={t("nodes.can")}
        description={offline ? t("nodes.access.offline") : scopeProblem}
      >
        <Absence>{absence}</Absence>
        <SettingsGroup>
          {place === "computer" ? (
            <OpenRow
              label={t("nodes.access.edit")}
              description={
                pending
                  ? t("nodes.pending.one")
                  : [
                      scopeNames(node.scopes).join(", "),
                      ...(node.bot_ids === undefined
                        ? []
                        : [botCount(node.bot_ids?.length ?? null)]),
                    ].join(" · ")
              }
              onOpen={onAccess}
            />
          ) : (
            SCOPES.filter(({ bit }) => (known & bit) !== 0).map(
              ({ bit, label: scope }) => (
                <SettingsRow
                  key={bit}
                  label={scope}
                  description={t(SCOPE_HINTS[bit])}
                  control={
                    <Switch
                      label={scope}
                      checked={(shown.scopes & bit) !== 0}
                      disabled={locked || place === null}
                      onCheckedChange={(on) => {
                        choose({
                          scopes: on ? shown.scopes | bit : shown.scopes & ~bit,
                        });
                      }}
                    />
                  }
                />
              ),
            )
          )}
        </SettingsGroup>
      </SettingsSection>
      {place === "computer" || node.bot_ids === undefined ? null : (
        <SettingsSection title={t("nodes.who")}>
          <SettingsGroup>
            <OpenRow
              ref={botsRow}
              label={
                shown.access === null
                  ? t("nodes.bots.all")
                  : botCount(shown.access.length)
              }
              description={
                shown.access === null
                  ? t("nodes.who.all")
                  : shown.access
                      .map((id) => botNames.get(id))
                      .filter((name) => name !== undefined)
                      .join(", ") || undefined
              }
              disabled={place === null}
              onOpen={() => {
                setChoosing(true);
              }}
            />
          </SettingsGroup>
        </SettingsSection>
      )}
      {choosing ? null : problem}
      <NodeFacts entry={entry} version={update?.status.version ?? ""} />
      <SettingsSection>
        <SettingsGroup>
          {pending ? null : (
            <SettingsRow
              label={
                <ConfirmButton
                  variant="ghost"
                  size="sm"
                  className={cn(removal, "text-foreground")}
                  aria-label={t("nodes.withdraw")}
                  disabled={locked}
                  subject={grant}
                  onConfirm={() => {
                    send(0, undefined, [heading], setWithdrawal);
                  }}
                >
                  {t("nodes.withdraw")}
                </ConfirmButton>
              }
              control={null}
            />
          )}
          <SettingsRow
            label={
              <ConfirmButton
                variant="ghost"
                size="sm"
                className={cn(removal, "text-destructive")}
                aria-label={t("nodes.revoke")}
                disabled={offline}
                onConfirm={onRevoke}
              >
                {t("nodes.revoke")}
              </ConfirmButton>
            }
            control={null}
          />
        </SettingsGroup>
        <Problem>
          {withdrawal === null ? error : problemText(withdrawal)}
        </Problem>
      </SettingsSection>
      {saveBar(bar)}
      <DialogExit>
        {choosing ? (
          <DetailPage
            local
            title={t("nodes.who")}
            returnFocus={botsRow}
            onClose={() => {
              setChoosing(false);
            }}
          >
            <AccessFields
              selectLabel={t("nodes.who")}
              listLabel={t("nodes.bots")}
              access={shown.access}
              bots={bots}
              labels={botNames}
              disabled={locked}
              preserveUnknown
              onChange={(access) => {
                choose({ access });
              }}
            />
            {problem}
            {saveBar(botsBar)}
          </DetailPage>
        ) : null}
      </DialogExit>
    </DetailPage>
  );
}
