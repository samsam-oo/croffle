import { useEffect } from "react";

import { inDesktopApp } from "../../desktop";
import { t } from "../../i18n";
import { Button, SettingsPage } from "../../ui";
import type { Bot, NodeInfo } from "../connection";
import { ThisComputer } from "../shell/ThisComputer";
import { useSettingsSheet } from "./detailRoute";
import { linkedNodeId, nodeEntries, type NodesEngine } from "./nodeEntries";
import { NodeSections, useNodeFocus } from "./NodeSections";
import { useNodeUpdates } from "./nodeUpdates";

/** The page's ID in Settings and the DOM ID its search result jumps to. */
export const NODES_ID = "nodes";

/** How many nodes wait for approval. */
export function pendingNodes(nodes: readonly NodeInfo[]): number {
  return nodes.filter((node) => node.scopes === 0).length;
}

/**
 * The paired nodes, grouped by whether they are approved. The list only sums
 * a node up; everything about one is on its page, which opens over the list as
 * the address names it (see `useSettingsSheet`). In the desktop app the node
 * of this computer comes first, with its own controls. The list stays readable
 * while the engine is offline; changes wait until it is back.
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
  const linkedId = desktop ? linkedNodeId(devices, currentId) : undefined;
  const route = useSettingsSheet(NODES_ID);
  const { id: routeId, show, close } = route;
  const online = engine.status === "online";
  const focus = useNodeFocus(nodes);
  const updates = useNodeUpdates(engine.key, nodes, online);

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

  const sections = (localId: number | null | undefined, checking: boolean) => {
    const entries = nodeEntries(engine, {
      localId,
      checking,
      linkedId,
      currentId,
    });
    const local = entries.find(({ access }) => access === "computer");
    return {
      name:
        local === undefined ||
        (local.node.name === undefined && local.node.hostname === undefined)
          ? undefined
          : local.label,
      details:
        local === undefined ? undefined : (
          <Button
            ref={
              routeId === String(local.node.id) && route.view !== "scopes"
                ? focus.remember(local.node.id)
                : undefined
            }
            variant="ghost"
            size="sm"
            className="px-2 text-muted-foreground"
            onClick={() => {
              show(String(local.node.id));
            }}
          >
            {t("nodes.details.open")}
          </Button>
        ),
      rest: (
        <NodeSections
          place="nodes"
          id={desktop ? undefined : NODES_ID}
          entries={entries}
          engine={engine}
          bots={bots}
          route={route}
          focus={focus}
          updates={updates}
        />
      ),
    };
  };

  return (
    <SettingsPage title={t("nodes.title")}>
      {desktop ? (
        <ThisComputer
          id={NODES_ID}
          nodes={nodes}
          linkedId={linkedId}
          route={route}
        >
          {sections}
        </ThisComputer>
      ) : (
        sections(null, false).rest
      )}
    </SettingsPage>
  );
}
