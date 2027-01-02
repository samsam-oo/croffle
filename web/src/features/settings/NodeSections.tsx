import { ChevronRight, Monitor, Server } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { t } from "../../i18n";
import {
  Button,
  DialogExit,
  SettingsGroup,
  SettingsSection,
  cn,
} from "../../ui";
import type { Bot, NodeInfo } from "../connection";
import { MESSAGES } from "../connection/client";
import { botLabels } from "../labels";
import { AddNode } from "../screen/AddNode";
import { navigate } from "../shell/navigation";
import { RowIcon } from "./AddRow";
import type { SettingsSheet } from "./detailRoute";
import type { NodeEntry, NodesEngine } from "./nodeEntries";
import { NodeDot, NodePage } from "./NodePage";
import { NodeUpdateStrip } from "./NodeUpdate";
import type { useNodeUpdates } from "./nodeUpdates";
import { Problem } from "./Problem";

/** A node counts as just paired for this long, in milliseconds. */
const JUST_MS = 60 * 60_000;

/** Where the focus goes once the page of a node, or the node itself, leaves. */
export interface NodeFocus {
  /** The list of nodes, for when the row that had the focus is gone. */
  readonly list: RefObject<HTMLDivElement | null>;
  /** The button that opens the page which is open; the list without it. */
  readonly opener: RefObject<HTMLElement | null>;
  /** Notes the node whose row or page has the focus. */
  readonly enter: (nodeId: number) => void;
  /** For the `ref` of that button, which it keeps while the page leaves. */
  readonly remember: (
    nodeId: number,
  ) => (button: HTMLButtonElement | null) => void;
}

export function useNodeFocus(nodes: readonly NodeInfo[]): NodeFocus {
  const list = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement>(null);
  const focusedId = useRef<number | null>(null);
  useLayoutEffect(() => {
    const target = focusedId.current;
    if (target === null || nodes.some(({ id }) => id === target)) return;
    focusedId.current = null;
    // Also for its page, which is still there and takes its leave.
    opener.current = list.current;
    const focused = document.activeElement;
    if (focused === null || focused === document.body) list.current?.focus();
  }, [nodes]);
  return {
    list,
    opener,
    enter: (nodeId) => {
      focusedId.current = nodeId;
    },
    remember: (nodeId) => (button) => {
      if (button === null) return;
      focusedId.current = nodeId;
      opener.current = button;
    },
  };
}

/** Which bots use a node, in a few words; empty from an older engine. */
function usedBy({ bot_ids: bots }: NodeInfo): string {
  if (bots === undefined) return "";
  if (bots === null) return t("nodes.usedBy.all");
  return bots.length === 0
    ? t("nodes.usedBy.none")
    : t("nodes.usedBy.count", { count: bots.length });
}

/** One node: whether it is connected and who uses it, and the way to it. */
function NodeRow({
  entry: { node, label, device, absent },
  place,
  now,
  disabled,
  buttonRef,
  onOpen,
}: {
  readonly entry: NodeEntry;
  readonly place: Place;
  /** When the list was opened, in Unix milliseconds. */
  readonly now: number;
  readonly disabled: boolean;
  readonly buttonRef: ((button: HTMLButtonElement | null) => void) | undefined;
  readonly onOpen: () => void;
}) {
  const Icon = place === "nodes" ? Monitor : Server;
  const pending = node.scopes === 0;
  const just = device !== undefined && now - device.paired_at < JUST_MS;
  // The engine last reported the state before the connection was lost.
  const facts = [
    disabled
      ? ""
      : t(node.online ? "nodes.state.online" : "nodes.state.offline"),
    pending
      ? t(just ? "nodes.requested.now" : "nodes.requested")
      : usedBy(node),
  ].filter((fact) => fact !== "");
  const text = (
    <>
      <RowIcon>
        <Icon
          className="
            size-4
            sm:size-5
          "
        />
      </RowIcon>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="text-sm font-semibold wrap-anywhere text-foreground">
          <bdi>{label}</bdi>
        </span>{" "}
        <span className="text-sm font-normal text-muted-foreground">
          <span className="mr-2 inline-flex align-middle">
            <NodeDot online={!disabled && node.online} />
          </span>
          {facts.join(" · ")}
        </span>{" "}
        {absent === "" ? null : (
          <span className="text-sm font-normal text-warning">
            {t("nodes.absent", { names: absent })}
          </span>
        )}
      </span>
    </>
  );
  if (pending) {
    return (
      <div className="flex settings-row min-w-0 items-center gap-3 px-5 py-4">
        {text}
        <Button
          ref={buttonRef}
          size="sm"
          aria-label={t("nodes.access.reviewOf", { name: label })}
          onClick={onOpen}
        >
          {t("nodes.access.review")}
        </Button>
      </div>
    );
  }
  return (
    <Button
      ref={buttonRef}
      variant="ghost"
      onClick={onOpen}
      className="
        settings-row w-full justify-start gap-3 rounded-2xl px-5 py-4 text-left
        whitespace-normal
      "
    >
      {text}
      <ChevronRight
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
    </Button>
  );
}

/** The page of Settings the nodes are on. */
type Place = "nodes" | "devices";

/**
 * The nodes of a page of Settings: the Nodes page has a list of those that
 * bots may use and one of those that wait, and Devices has one of them all.
 * New ones are added at the end of the list. The page of the node that the
 * address names opens over them, wherever it is listed.
 */
export function NodeSections({
  place,
  id,
  entries,
  engine,
  bots,
  route,
  focus,
  updates: { updates, start },
}: {
  readonly place: Place;
  /** DOM id that Settings search can jump to. */
  readonly id?: string | undefined;
  readonly entries: readonly NodeEntry[];
  readonly engine: NodesEngine;
  readonly bots: readonly Bot[];
  readonly route: SettingsSheet;
  readonly focus: NodeFocus;
  readonly updates: ReturnType<typeof useNodeUpdates>;
}) {
  const { nodes, devices, status } = engine;
  const { list, opener, enter, remember } = focus;
  const [now] = useState(() => Date.now());
  const online = status === "online";
  // The lost connection has its own notice.
  const error = engine.error === MESSAGES.unreachable ? null : engine.error;
  // This browser is itself a device, so an empty list has not loaded yet; a
  // node there but not here is still to come.
  const loaded =
    nodes.length > 0 ||
    (devices.length > 0 && devices.every(({ kind }) => kind !== "node"));
  const opened = entries.find(
    ({ node, access }) =>
      String(node.id) === route.id &&
      // The node of this computer has a form of its own for its access.
      (route.view !== "scopes" || access === "here"),
  );

  // The node of this computer has its own place above the list.
  const listed = entries.filter(
    ({ access }) => place === "devices" || access !== "computer",
  );
  const waiting =
    place === "devices" ? [] : listed.filter(({ node }) => node.scopes === 0);
  const others = listed.filter((entry) => !waiting.includes(entry));
  const title = t(place === "devices" ? "nodes.title" : "nodes.connected");

  const rows = (name: string, shown: readonly NodeEntry[]): ReactNode => (
    <ul aria-label={name} className="flex flex-col">
      {shown.map((entry) => {
        const { node, label, owner } = entry;
        return (
          <li key={node.id} className="min-w-0">
            <div
              role="group"
              aria-label={label}
              onFocus={() => {
                enter(node.id);
              }}
            >
              <NodeRow
                entry={entry}
                place={place}
                now={now}
                disabled={!online}
                buttonRef={opened === entry ? remember(node.id) : undefined}
                onOpen={() => {
                  route.show(String(node.id));
                }}
              />
              {place === "devices" ? null : (
                <NodeUpdateStrip
                  update={updates.get(node.id)}
                  label={label}
                  app={owner !== null}
                  disabled={!online}
                  onStart={(force) => {
                    start(node.id, force);
                  }}
                />
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );

  return (
    <>
      <SettingsSection
        id={id}
        title={title}
        busy={!loaded && online && error === null}
        description={
          online ? (
            t("nodes.about")
          ) : (
            <span role="status">{t("nodes.offline")}</span>
          )
        }
      >
        <Problem>{opened === undefined ? error : null}</Problem>
        <SettingsGroup>
          <div ref={list} tabIndex={-1} className="outline-none">
            {others.length > 0 ? rows(title, others) : null}
            {nodes.length === 0 && online && error === null ? (
              <p
                role="status"
                className={cn(
                  "px-5 pt-4 pb-2 text-sm text-muted-foreground",
                  // Nothing to miss where nodes are only some of the devices.
                  place === "devices" && loaded && "sr-only",
                )}
              >
                {t(loaded ? "nodes.empty" : "nodes.loading")}
              </p>
            ) : null}
          </div>
          <AddNode engine={engine} />
        </SettingsGroup>
      </SettingsSection>
      {waiting.length === 0 ? null : (
        <SettingsSection title={t("nodes.pending")}>
          <SettingsGroup>{rows(t("nodes.pending"), waiting)}</SettingsGroup>
        </SettingsSection>
      )}
      <DialogExit>
        {opened === undefined ? null : (
          <NodePage
            key={opened.node.id}
            entry={opened}
            bots={bots}
            botNames={botLabels(bots)}
            update={updates.get(opened.node.id)}
            engine={{ ...engine, error }}
            returnFocus={opener}
            onClose={route.close}
            onUpdate={(force) => {
              start(opened.node.id, force);
            }}
            onAccess={() => {
              const access = `${String(opened.node.id)}/scopes`;
              if (place === "nodes") {
                route.show(String(opened.node.id), "scopes");
              } else {
                navigate("settings", `nodes/${access}`);
              }
            }}
            onRevoke={() => {
              engine.revoke(opened.node.id);
            }}
          />
        )}
      </DialogExit>
    </>
  );
}
