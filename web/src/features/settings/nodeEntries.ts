import type { Device, Engine, NodeInfo } from "../connection";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { MCP } from "../screen/scopes";
import { deviceName } from "../shell/DevicesList";
import { scopeNames } from "./NodeFields";

/** What the settings of nodes read from and do with the engine. */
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

/** The device whose app runs a linked node, on the same computer. */
interface Owner {
  /** The app can identify its node before Devices has loaded. */
  readonly device: { readonly id: number; readonly name: string } | null;
  /** Whether it is the one in use. */
  readonly current: boolean;
}

/** A node as Settings shows it, in a list and on its page. */
export interface NodeEntry {
  readonly node: NodeInfo;
  /** Its name, numbered when another node has the same one. */
  readonly label: string;
  /** Its entry among the paired devices, which may load after the node. */
  readonly device: Device | undefined;
  /** The device it is linked with; null for a node paired by hand. */
  readonly owner: Owner | null;
  /**
   * Where its access is set: here, or for the node of this computer in the
   * app, which asks its user. Null until it is known which of them.
   */
  readonly access: "here" | "computer" | null;
  /** Granted but not offered by this online node. */
  readonly absent: string;
}

/** The node that the app of this computer runs, as far as the lists tell. */
export function linkedNodeId(
  devices: readonly Device[],
  currentId: number | null,
): number | undefined {
  return currentId === null
    ? undefined
    : devices.find(({ linked_device_id }) => linked_device_id === currentId)
        ?.id;
}

/** Every node in the engine's order. */
export function nodeEntries(
  { nodes, devices, status }: Pick<NodesEngine, "nodes" | "devices" | "status">,
  {
    localId,
    checking,
    linkedId,
    currentId,
  }: {
    /** The node of this computer: null without, undefined while unknown. */
    readonly localId: number | null | undefined;
    /** Whether the app has not told about its node yet. */
    readonly checking: boolean;
    readonly linkedId: number | undefined;
    readonly currentId: number | null;
  },
): readonly NodeEntry[] {
  const labels = displayLabels(nodes, nodeLabel);
  const namesOfDevices = displayLabels(devices, deviceName);
  return nodes.map((node) => {
    const local = node.id === localId;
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
    // either identifies the node, its access must not be offered here.
    const elsewhere =
      node.id !== linkedId &&
      (localId !== undefined ||
        (currentId !== null &&
          device !== undefined &&
          (ownerId !== undefined || !checking) &&
          ownerId !== currentId));
    // A linked computer can limit any scope. For a node paired by hand,
    // only MCP has a specific fix to point to.
    let absent = 0;
    if (status === "online" && node.online) {
      absent =
        owner === null
          ? node.scopes & ~(node.effective ?? 0) & MCP
          : node.scopes & ~(node.effective ?? node.scopes);
    }
    return {
      node,
      label: labels.get(node.id) ?? nodeLabel(node),
      device,
      owner,
      access: local ? "computer" : elsewhere ? "here" : null,
      absent: absent === 0 ? "" : scopeNames(absent).join(", "),
    };
  });
}
