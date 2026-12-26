import type { NodeInfo } from "../connection";

/**
 * Node scope bits of the engine (ADR 0017): shell 1, files 2, screen 4,
 * browser 8, MCP 16. None implies another.
 */
export const SHELL = 1;
export const FILES = 2;
export const SCREEN = 4;
export const BROWSER = 8;
export const MCP = 16;

export const SCOPES = [
  { bit: SHELL, label: "Shell" },
  { bit: FILES, label: "Files" },
  { bit: SCREEN, label: "Screen" },
  { bit: BROWSER, label: "Browser" },
  { bit: MCP, label: "MCP" },
] as const;

/**
 * Whether bot `botId` may use what the node is granted. Null, and an engine
 * from before the choice of bots, let every bot use it.
 */
export function openTo(
  { bot_ids }: Pick<NodeInfo, "bot_ids">,
  botId: number,
): boolean {
  return bot_ids?.includes(botId) ?? true;
}

/**
 * The scope bits the engine that listed `node` can grant, all of which an
 * approval starts with. One from before MCP does not tell them, and one from
 * before Browser does not tell what a node offers either; both refuse a grant
 * with a bit they do not know.
 */
export function grantable({
  supported,
  effective,
}: Pick<NodeInfo, "supported" | "effective">): number {
  if (supported !== undefined) return supported;
  const first = SHELL | FILES | SCREEN;
  return effective === undefined ? first : first | BROWSER;
}
