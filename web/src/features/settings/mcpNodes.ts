import type { NodeInfo } from "../connection";
import { MCP, SHELL } from "../screen/scopes";

/** What a server's node is called once the engine no longer lists it. */
export const MISSING_NODE = "Missing node";

/** Why a node cannot call MCP servers, or run entered commands, now. */
export interface NodeTrouble {
  /** A few words beside its name in a list of nodes. */
  readonly state: string;
  /** A sentence that says what to do. */
  readonly text: string;
}

/**
 * Why a paired node cannot call MCP servers now, or null when it can: it is
 * online, offers MCP, and the user allowed it. Undefined is a node the
 * engine does not list.
 */
export function nodeTrouble(node: NodeInfo | undefined): NodeTrouble | null {
  if (node === undefined) {
    return {
      state: "missing",
      text: "Node not found. It may have been revoked.",
    };
  }
  if (node.scopes === 0) {
    return {
      state: "not approved",
      text: "This node is not approved. Approve it in Nodes and allow MCP.",
    };
  }
  if ((node.scopes & MCP) === 0) {
    return {
      state: "MCP not allowed",
      text: "MCP is not allowed on this node. Allow it in Nodes.",
    };
  }
  if (!node.online) {
    return {
      state: "offline",
      text: "Node offline. Calls fail until it reconnects.",
    };
  }
  if (((node.effective ?? 0) & MCP) === 0) {
    return {
      state: "MCP not offered",
      text: "This node does not offer MCP. Update it, or check its CROFFLE_NODE_SCOPES.",
    };
  }
  return null;
}

/**
 * Why a node that can otherwise call MCP servers may not run a command
 * entered in the app, which needs Shell as well, or null when it may. A node
 * that is offline or not listed has lost no scope; `nodeTrouble` tells that.
 */
export function shellTrouble(node: NodeInfo | undefined): NodeTrouble | null {
  if (node === undefined) return null;
  if ((node.scopes & SHELL) === 0) {
    return {
      state: "Shell not allowed",
      text: "Shell is not allowed on this node. Allow it in Nodes.",
    };
  }
  if (node.online && ((node.effective ?? 0) & SHELL) === 0) {
    return {
      state: "Shell not offered",
      text: "This node does not offer Shell. Check its CROFFLE_NODE_SCOPES.",
    };
  }
  return null;
}
