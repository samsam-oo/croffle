/**
 * The AI's requests to read or change croffle itself (`/manage`), as the app
 * words them. The log holds only the fixed name of a request that asks for an
 * approval; what exactly it asks comes from `POST /api/manage` (manageFlow.ts)
 * to a device that reviews it, and goes nowhere else. A change that ran
 * without one tells there what it changed (toolDetail.ts).
 */
import { t, type PlainKey } from "../../i18n";
import type { Json } from "../connection/http";

/** One kind of request, by the fixed name the engine logs. */
interface Operation {
  /** What it does, as a plain request. */
  readonly label: PlainKey;
  /** It only reads. */
  readonly reads?: true;
  /** What it destroys that the label does not name. */
  readonly scope?: PlainKey;
  /** More exact labels, by the `op` or `action` of its body. */
  readonly kinds?: Readonly<Record<string, PlainKey>>;
}

const OPERATIONS = {
  bots: {
    label: "chatManage.op.bots",
    reads: true,
  },
  nodes: {
    label: "chatManage.op.nodes",
    reads: true,
  },
  devices: {
    label: "chatManage.op.devices",
    reads: true,
  },
  chats: {
    label: "chatManage.op.chats",
    reads: true,
  },
  ai: {
    label: "chatManage.op.ai",
    reads: true,
  },
  image_accounts: {
    label: "chat.manage.imageAccounts",
    reads: true,
  },
  helper: {
    label: "chatManage.op.helper",
    reads: true,
  },
  approvals: {
    label: "chatManage.op.approvals",
    reads: true,
  },
  learning: {
    label: "chatManage.op.learning",
    reads: true,
  },
  telemetry: {
    label: "chatManage.op.telemetry",
    reads: true,
  },
  mcp: {
    label: "chatManage.op.mcp",
    reads: true,
  },
  mcp_oauth: {
    label: "chatManage.op.mcpOauth",
    reads: true,
  },
  mcp_node: {
    label: "chatManage.op.mcpNode",
    reads: true,
  },
  integrations: {
    label: "chatManage.op.integrations",
    reads: true,
  },
  channels: {
    label: "chatManage.op.channels",
    reads: true,
  },
  history: {
    label: "chatManage.op.history",
    reads: true,
  },
  models: {
    label: "chatManage.op.models",
    reads: true,
  },
  create_bot: {
    label: "chatManage.op.createBot",
  },
  delete_bot: {
    label: "chatManage.op.deleteBot",
    scope: "chatManage.op.deleteBot.scope",
  },
  pair_node: {
    label: "chatManage.op.pairNode",
  },
  node_scopes: {
    label: "chatManage.op.nodeScopes",
  },
  node_name: {
    label: "chatManage.op.nodeName",
  },
  revoke_device: {
    label: "chatManage.op.revokeDevice",
    scope: "chatManage.op.revokeDevice.scope",
  },
  chat: {
    label: "chatManage.op.chat",
    kinds: {
      chat: "chatManage.op.chat.chat",
      folder: "chatManage.op.chat.folder",
      rename: "chatManage.op.chat.rename",
      reorder: "chatManage.op.chat.reorder",
      move: "chatManage.op.chat.move",
      pin: "chatManage.op.chat.pin",
      archive: "chatManage.op.chat.archive",
      hide: "chat.manage.hide",
      organize: "chatManage.op.chat.organize",
      undo_organize: "chatManage.op.chat.undoOrganize",
    },
  },
  cancel_turn: {
    label: "chatManage.op.cancelTurn",
  },
  schedules: {
    label: "chatManage.op.schedules",
    kinds: {
      list: "chatManage.op.schedules.list",
      cancel: "chatManage.op.schedules.cancel",
    },
  },
  add_account: {
    label: "chatManage.op.addAccount",
  },
  rename_account: {
    label: "chatManage.op.renameAccount",
  },
  remove_account: {
    label: "chatManage.op.removeAccount",
  },
  login: {
    label: "chatManage.op.login",
    kinds: {
      start: "chatManage.op.login.start",
      poll: "chatManage.op.login.poll",
      check: "chatManage.op.login.check",
      cancel: "chatManage.op.login.cancel",
      submit: "chatManage.op.login.submit",
    },
  },
  set_ai: {
    label: "chatManage.op.setAi",
  },
  set_image_accounts: {
    label: "chat.manage.setImageAccounts",
  },
  set_helper: {
    label: "chatManage.op.setHelper",
  },
  set_approvals: {
    label: "chatManage.op.setApprovals",
  },
  set_learning: {
    label: "chatManage.op.setLearning",
  },
  set_telemetry: {
    label: "chatManage.op.setTelemetry",
  },
  change_mcp: {
    label: "chatManage.op.changeMcp",
    kinds: {
      add: "chatManage.op.changeMcp.add",
      assign: "chatManage.op.changeMcp.assign",
      update: "chatManage.op.changeMcp.update",
      remove: "chatManage.op.changeMcp.remove",
    },
  },
  change_mcp_oauth: {
    label: "chatManage.op.changeMcpOauth",
    kinds: {
      start: "chatManage.op.changeMcpOauth.start",
      cancel: "chatManage.op.changeMcpOauth.cancel",
      disconnect: "chatManage.op.changeMcpOauth.disconnect",
    },
  },
  change_integrations: {
    label: "chatManage.op.changeIntegrations",
    kinds: {
      add_profile: "chatManage.op.changeIntegrations.addProfile",
      replace_key: "chatManage.op.changeIntegrations.replaceKey",
      remove_profile: "chatManage.op.changeIntegrations.removeProfile",
      apps: "chatManage.op.changeIntegrations.apps",
      existing: "chatManage.op.changeIntegrations.existing",
      import: "chatManage.op.changeIntegrations.import",
      start: "chatManage.op.changeIntegrations.start",
      poll: "chatManage.op.changeIntegrations.poll",
      finish: "chatManage.op.changeIntegrations.finish",
      cancel: "chatManage.op.changeIntegrations.cancel",
      assign: "chatManage.op.changeIntegrations.assign",
      rename: "chatManage.op.changeIntegrations.rename",
      disconnect: "chatManage.op.changeIntegrations.disconnect",
    },
  },
  change_channels: {
    label: "chatManage.op.changeChannels",
    kinds: {
      save: "chatManage.op.changeChannels.save",
      patch: "chatManage.op.changeChannels.patch",
      remove: "chatManage.op.changeChannels.remove",
      test: "chatManage.op.changeChannels.test",
    },
  },
  connected_apps: {
    label: "chatManage.op.connectedApps",
    kinds: {
      get: "chatManage.op.connectedApps.get",
      permissions: "chatManage.op.connectedApps.permissions",
      disconnect: "chatManage.op.connectedApps.disconnect",
      dismiss: "chatManage.op.connectedApps.dismiss",
      reply: "chatManage.op.connectedApps.reply",
      send: "chatManage.op.connectedApps.send",
    },
  },
  local: {
    label: "chatManage.op.local",
    kinds: {
      theme: "chatManage.op.local.theme",
      compact_chats: "chatManage.op.local.compactChats",
      pane_width: "chatManage.op.local.paneWidth",
      folder: "chatManage.op.local.folder",
      search_chats: "chatManage.op.local.searchChats",
      chat_model: "chatManage.op.local.chatModel",
      open_chats: "chatManage.op.local.openChats",
      open_chat: "chatManage.op.local.openChat",
      open_screen: "chatManage.op.local.openScreen",
      open_browser: "chatManage.op.local.openBrowser",
      new_chat: "chatManage.op.local.newChat",
      screen_view: "chatManage.op.local.screenView",
      close_screen: "chatManage.op.local.closeScreen",
      reconnect_screen: "chatManage.op.local.reconnectScreen",
      offer_takeover: "chatManage.op.local.offerTakeover",
      return_control: "chatManage.op.local.returnControl",
      draft: "chatManage.op.local.draft",
      open_disconnect: "chatManage.op.local.openDisconnect",
      open_settings: "chatManage.op.local.openSettings",
      close_settings: "chatManage.op.local.closeSettings",
    },
  },
} as const satisfies Readonly<Record<string, Operation>>;

export type ManageOp = keyof typeof OPERATIONS;

export function isManageOp(value: string): value is ManageOp {
  return Object.hasOwn(OPERATIONS, value);
}

/** Whether a request only reads, whatever its body says. */
export function readsOnly(op: ManageOp): boolean {
  const { reads }: Operation = OPERATIONS[op];
  return reads === true;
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

/** What a request does, more exactly once it was reviewed; made to be shown. */
export function manageText(
  op: ManageOp,
  request: ManageRequest | null,
): ManageText {
  const { label, scope, kinds }: Operation = OPERATIONS[op];
  const kind = request === null ? "" : bodyKind(request);
  return {
    label: t(
      kinds !== undefined && Object.hasOwn(kinds, kind)
        ? (kinds[kind] ?? label)
        : label,
    ),
    scope: scope === undefined ? undefined : t(scope),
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
      return t("chatManage.fault.invalid");
    case "forbidden":
      return t("chatManage.fault.forbidden");
    case "conflict":
      return t("chatManage.fault.conflict");
    case "not_found":
      return t("chatManage.fault.notFound");
    case "limited":
      return t("chatManage.fault.limited");
    case "unauthorized":
      return t("chatManage.fault.unauthorized");
    case "unavailable":
      return t("chatManage.fault.unavailable");
    default:
      return t("chatManage.fault.other", { code });
  }
}
