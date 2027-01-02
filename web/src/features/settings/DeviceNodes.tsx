import type { ReactNode } from "react";

import { inDesktopApp } from "../../desktop";
import type { Bot, NodeInfo } from "../connection";
import { useComputer } from "../shell/computer";
import { useSettingsSheet } from "./detailRoute";
import { linkedNodeId, nodeEntries, type NodesEngine } from "./nodeEntries";
import { NodeSections, useNodeFocus } from "./NodeSections";
import { useNodeUpdates } from "./nodeUpdates";

/** Asks the desktop app which node is the one of this computer. */
function LocalNode({
  nodes,
  linkedId,
  children,
}: {
  readonly nodes: readonly NodeInfo[];
  readonly linkedId: number | undefined;
  readonly children: (
    nodeId: number | null | undefined,
    checking: boolean,
  ) => ReactNode;
}) {
  const { state, computer, failure, nodeId } = useComputer(nodes, linkedId);
  return children(
    nodeId,
    state !== "unsupported" && computer === null && failure === null,
  );
}

/**
 * The nodes below the other devices. Their pages open over Devices, also by
 * an older link to a node in the list of devices.
 */
export function DeviceNodes({
  engine,
  bots,
  currentId,
}: {
  readonly engine: NodesEngine;
  readonly bots: readonly Bot[];
  readonly currentId: number | null;
}) {
  const { nodes, devices, key, status } = engine;
  const desktop = inDesktopApp();
  const linkedId = desktop ? linkedNodeId(devices, currentId) : undefined;
  const route = useSettingsSheet("devices");
  const focus = useNodeFocus(nodes);
  const updates = useNodeUpdates(key, nodes, status === "online");
  const sections = (localId: number | null | undefined, checking: boolean) => (
    <NodeSections
      place="devices"
      entries={nodeEntries(engine, { localId, checking, linkedId, currentId })}
      engine={engine}
      bots={bots}
      route={route}
      focus={focus}
      updates={updates}
    />
  );
  return desktop ? (
    <LocalNode nodes={nodes} linkedId={linkedId}>
      {sections}
    </LocalNode>
  ) : (
    sections(null, false)
  );
}
