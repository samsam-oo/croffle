import { t } from "../../i18n";
import type { NodeInfo } from "../connection";
import { MCP, SHELL } from "../screen/scopes";

/** Why a node cannot call MCP servers, or run entered commands, now. */
export interface NodeTrouble {
  /** A few words beside its name in a list of nodes. */
  readonly state: string;
  /** What is wrong, with what to do about it. */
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
      state: t("mcp.node.unknown"),
      text: t("mcp.node.unknown.text"),
    };
  }
  if (node.scopes === 0) {
    return {
      state: t("mcp.node.unapproved"),
      text: t("mcp.node.unapproved.text"),
    };
  }
  if ((node.scopes & MCP) === 0) {
    return {
      state: t("mcp.node.mcpNotAllowed"),
      text: t("mcp.node.mcpNotAllowed.text"),
    };
  }
  if (!node.online) {
    return {
      state: t("mcp.node.offline"),
      text: t("mcp.node.offline.text"),
    };
  }
  if (((node.effective ?? 0) & MCP) === 0) {
    return {
      state: t("mcp.node.mcpNotOffered"),
      text: t("mcp.node.mcpNotOffered.text"),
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
      state: t("mcp.node.shellNotAllowed"),
      text: t("mcp.node.shellNotAllowed.text"),
    };
  }
  if (node.online && ((node.effective ?? 0) & SHELL) === 0) {
    return {
      state: t("mcp.node.shellNotOffered"),
      text: t("mcp.node.shellNotOffered.text"),
    };
  }
  return null;
}
