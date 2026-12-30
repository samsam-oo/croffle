/**
 * The AI's requests to read or change croffle itself (`/manage`), as the app
 * words them. The log holds only the fixed name of a request that asks for an
 * approval; what exactly it asks comes from `POST /api/manage` (manageFlow.ts)
 * to a device that reviews it, and goes nowhere else. A change that ran
 * without one tells there what it changed (toolDetail.ts).
 */
import { t } from "../../i18n";
import type { Json } from "../connection/http";

/** One kind of request, by the fixed name the engine logs. */
interface Operation {
  /** What it does, as a plain request. */
  readonly label: string;
  /** What it destroys that the label does not name. */
  readonly scope?: string;
  /** More exact labels, by the `op` or `action` of its body. */
  readonly kinds?: Readonly<Record<string, string>>;
}

const OPERATIONS = {
  bots: {
    label: "Read the bot list",
  },
  nodes: {
    label: "Read the nodes",
  },
  devices: {
    label: "Read the devices",
  },
  chats: {
    label: "Read the chat list",
  },
  ai: {
    label: "Read the AI accounts",
  },
  image_accounts: {
    get label() {
      return t("chat.manage.imageAccounts");
    },
  },
  helper: {
    label: "Read the helper model",
  },
  approvals: {
    label: "Read the approval settings",
  },
  learning: {
    label: "Read the learning settings",
  },
  telemetry: {
    label: "Read the telemetry setting",
  },
  mcp: {
    label: "Read the MCP servers",
  },
  mcp_oauth: {
    label: "Read the MCP sign-ins",
  },
  mcp_node: {
    label: "Read a node's MCP servers",
  },
  integrations: {
    label: "Read the integrations",
  },
  channels: {
    label: "Read the channels",
  },
  history: {
    label: "Read a chat's history",
  },
  models: {
    label: "Read an account's models",
  },
  create_bot: {
    label: "Create a bot",
  },
  delete_bot: {
    label: "Delete a bot",
    scope: "Every private chat that includes it is lost.",
  },
  pair_node: {
    label: "Pair a new node",
  },
  node_scopes: {
    label: "Change what a node allows",
  },
  node_name: {
    label: "Rename a node",
  },
  revoke_device: {
    label: "Revoke a device or node",
    scope: "Schedules it approved are deleted.",
  },
  chat: {
    label: "Change the chat list",
    kinds: {
      chat: "Create a chat",
      folder: "Create a folder",
      rename: "Rename a chat or folder",
      reorder: "Reorder the chat list",
      move: "Move a chat",
      pin: "Pin or unpin a chat",
      archive: "Archive or restore a chat or folder",
      get hide() {
        return t("chat.manage.hide");
      },
      organize: "Sort chats into folders",
      undo_organize: "Undo sorting chats into folders",
    },
  },
  cancel_turn: {
    label: "Stop a reply",
  },
  schedules: {
    label: "Manage schedules",
    kinds: { list: "Read schedules", cancel: "Cancel a schedule" },
  },
  add_account: {
    label: "Add an AI account",
  },
  rename_account: {
    label: "Rename an AI account",
  },
  remove_account: {
    label: "Remove an AI account",
  },
  login: {
    label: "Sign in to an AI account",
    kinds: {
      start: "Start signing in to an AI account",
      poll: "Check an AI account's sign-in",
      check: "Check an AI account",
      cancel: "Cancel an AI account's sign-in",
      submit: "Finish signing in to an AI account",
    },
  },
  set_ai: {
    label: "Change a bot's models",
  },
  set_image_accounts: {
    get label() {
      return t("chat.manage.setImageAccounts");
    },
  },
  set_helper: {
    label: "Change the helper model",
  },
  set_approvals: {
    label: "Change approval settings",
  },
  set_learning: {
    label: "Change what a bot learns",
  },
  set_telemetry: {
    label: "Change the telemetry setting",
  },
  change_mcp: {
    label: "Change the MCP servers",
    kinds: {
      add: "Add an MCP server",
      assign: "Change which bots use an MCP server",
      update: "Change an MCP server",
      remove: "Remove an MCP server",
    },
  },
  change_mcp_oauth: {
    label: "Change an MCP sign-in",
    kinds: {
      start: "Start signing in to an MCP server",
      cancel: "Cancel an MCP server's sign-in",
      disconnect: "Sign out of an MCP server",
    },
  },
  change_integrations: {
    label: "Change the integrations",
    kinds: {
      add_profile: "Add a Composio provider",
      replace_key: "Replace a Composio API key",
      remove_profile: "Remove a Composio provider and its app accounts",
      apps: "Read the apps Composio offers",
      existing: "Read a Composio provider's sign-ins",
      import: "Add an existing app account",
      start: "Start connecting an app account",
      poll: "Check an app account's sign-in",
      finish: "Finish connecting an app account",
      cancel: "Cancel an app account's sign-in",
      assign: "Change which bots use an app account",
      rename: "Rename an app account",
      disconnect: "Disconnect an app account",
    },
  },
  change_channels: {
    label: "Change the channels",
    kinds: {
      save: "Save a channel connection",
      patch: "Change a channel connection",
      remove: "Remove a channel connection",
      test: "Test a channel's rules",
    },
  },
  connected_apps: {
    label: "Manage connected apps",
    kinds: {
      get: "Read a bot's connected apps and their messages",
      permissions: "Change what a connected app may do",
      disconnect: "Disconnect an app from a bot",
      dismiss: "Dismiss a connected app's message",
      reply: "Reply to a connected app",
      send: "Send a message to a connected app",
    },
  },
  local: {
    label: "Change this app",
    kinds: {
      theme: "Change the theme here",
      compact_chats: "Change the chat list's density here",
      pane_width: "Resize the chat list here",
      folder: "Open or close a folder here",
      search_chats: "Search chats here",
      chat_model: "Pick a chat's model here",
      open_chats: "Show the chat list here",
      open_chat: "Open a chat here",
      open_screen: "Open a node's screen here",
      open_browser: "Open a bot's browser here",
      new_chat: "Open a new chat draft here",
      screen_view: "Resize or move the floating screen here",
      close_screen: "Close the floating screen here",
      reconnect_screen: "Reconnect the floating screen here",
      offer_takeover: "Point to the button that takes control here",
      return_control: "Give control of the screen back here",
      draft: "Put a draft in a message field here, without sending it",
      open_disconnect: "Ask whether to disconnect this device",
      open_settings: "Open Settings here",
      close_settings: "Close Settings here",
    },
  },
} as const satisfies Readonly<Record<string, Operation>>;

export type ManageOp = keyof typeof OPERATIONS;

export function isManageOp(value: string): value is ManageOp {
  return Object.hasOwn(OPERATIONS, value);
}

/** The request an approval's text names, or null when it is something else. */
export function manageOp(action: string): ManageOp | null {
  const [, name = ""] = /^\/manage ([a-z_]+)$/u.exec(action) ?? [];
  return isManageOp(name) ? name : null;
}

/** A reviewed request, exactly as the engine will run it. */
export interface ManageRequest {
  readonly op: ManageOp;
  readonly id?: number;
  readonly body?: Readonly<Record<string, Json>>;
  readonly credentials?: boolean;
}

/** `op` of the body, or `action` of a sign-in; "" without one. */
export function bodyKind({ op, body }: ManageRequest): string {
  const kind = body?.[op === "login" ? "action" : "op"];
  return typeof kind === "string" ? kind : "";
}

export interface ManageText {
  readonly label: string;
  readonly scope: string | undefined;
}

/** What a request does, more exactly once it was reviewed. */
export function manageText(
  op: ManageOp,
  request: ManageRequest | null,
): ManageText {
  const { label, scope, kinds }: Operation = OPERATIONS[op];
  const kind = request === null ? "" : bodyKind(request);
  return {
    label:
      kinds !== undefined && Object.hasOwn(kinds, kind)
        ? (kinds[kind] ?? label)
        : label,
    scope,
  };
}

/** `value` as indented JSON with exact numbers, only to be read. */
export function prettyJson(value: Json, indent = ""): string {
  if (typeof value === "bigint") {
    return value.toString();
  }
  if (typeof value !== "object" || value === null) {
    return JSON.stringify(value);
  }
  const inner = `${indent}  `;
  const lines = Array.isArray(value)
    ? value.map((item) => `${inner}${prettyJson(item, inner)}`)
    : Object.entries(value).map(
        ([key, item]) =>
          `${inner}${JSON.stringify(key)}: ${prettyJson(item, inner)}`,
      );
  const inside = lines.length === 0 ? "" : `\n${lines.join(",\n")}\n${indent}`;
  return Array.isArray(value) ? `[${inside}]` : `{${inside}}`;
}

/** Why a request did not run, from the engine's fault code. */
export function manageFault(code: string): string {
  switch (code) {
    case "invalid":
      return "The engine refused this request as invalid.";
    case "forbidden":
      return "Not allowed, or the provider refused it.";
    case "conflict":
      return "It was already decided, or something changed first.";
    case "not_found":
      return "What it is about no longer exists.";
    case "limited":
      return "Over a limit, or too many requests. Try again later.";
    case "unauthorized":
      return "This device is no longer authorized.";
    case "unavailable":
      return "The engine or the provider could not finish it.";
    default:
      return `Failed (${code}).`;
  }
}
