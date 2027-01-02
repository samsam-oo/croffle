import { RpcMethod } from "../generated/croffle/v1/rpc_pb";

/** DEV/test fixture labels, not routes or a production transport adapter. */
const fixtures: Readonly<
  Partial<Record<RpcMethod, readonly ["GET" | "POST", string]>>
> = {
  [RpcMethod.ACCOUNTS_GET]: ["GET", "/api/accounts"],
  [RpcMethod.LINKS_LIST]: ["GET", "/api/links"],
  [RpcMethod.ACCOUNTS_CHANGE]: ["POST", "/api/accounts"],
  [RpcMethod.SOCIAL_GET]: ["GET", "/api/social"],
  [RpcMethod.SOCIAL_CHANGE]: ["POST", "/api/social"],
  [RpcMethod.FEDERATION_GET]: ["GET", "/api/federation"],
  [RpcMethod.FEDERATION_CHANGE]: ["POST", "/api/federation"],
  [RpcMethod.BOTS_LIST]: ["GET", "/api/bots"],
  [RpcMethod.BOT_CREATE]: ["POST", "/api/bots"],
  [RpcMethod.BOT_IMPORT]: ["POST", "/api/bots/import"],
  [RpcMethod.BOT_DELETE]: ["POST", "/api/bots/delete"],
  [RpcMethod.BOT_PROFILE]: ["POST", "/api/bots/profile"],
  [RpcMethod.PEOPLE_GET]: ["GET", "/api/people"],
  [RpcMethod.PEOPLE_CHANGE]: ["POST", "/api/people"],
  [RpcMethod.PEOPLE_PENDING]: ["GET", "/api/people/pending"],
  [RpcMethod.NODES_LIST]: ["GET", "/api/nodes"],
  [RpcMethod.NODE_INVITE]: ["POST", "/api/nodes/pair"],
  [RpcMethod.LINKED_NODE_GET]: ["GET", "/api/nodes/linked"],
  [RpcMethod.LINKED_NODE_INVITE]: ["POST", "/api/nodes/linked"],
  [RpcMethod.DEVICES_LIST]: ["GET", "/api/devices"],
  [RpcMethod.CHAT_HISTORY]: ["POST", "/api/chat/history"],
  [RpcMethod.CHAT_CONTEXT]: ["POST", "/api/chat/context"],
  [RpcMethod.CHAT_COMPACT]: ["POST", "/api/chat/compact"],
  [RpcMethod.CHAT_CONTEXT_SETTINGS]: ["POST", "/api/chat/context/settings"],
  [RpcMethod.CHAT_SEARCH]: ["POST", "/api/chat/search"],
  [RpcMethod.CHAT_QUOTES]: ["POST", "/api/chat/quotes"],
  [RpcMethod.CHAT_REWIND]: ["POST", "/api/chat/rewind"],
  [RpcMethod.CHAT_REWIND_UNDO]: ["POST", "/api/chat/rewind/undo"],
  [RpcMethod.CHAT_FORK]: ["POST", "/api/chat/fork"],
  [RpcMethod.HIDDEN_CHATS_GET]: ["GET", "/api/chat/hidden"],
  [RpcMethod.HIDDEN_CHATS_CHANGE]: ["POST", "/api/chat/hidden"],
  [RpcMethod.IMAGE_UPLOAD]: ["POST", "/api/chat/images"],
  [RpcMethod.CHAT_TREE_GET]: ["GET", "/api/chat/tree"],
  [RpcMethod.CHAT_TREE_CHANGE]: ["POST", "/api/chat/tree"],
  [RpcMethod.TELEMETRY_GET]: ["GET", "/api/telemetry"],
  [RpcMethod.TELEMETRY_SET]: ["POST", "/api/telemetry"],
  [RpcMethod.TELEMETRY_REPORT]: ["POST", "/api/telemetry/report"],
  [RpcMethod.INBOX_GET]: ["GET", "/api/inbox"],
  [RpcMethod.INBOX_CHANGE]: ["POST", "/api/inbox"],
  [RpcMethod.ALERT_POLICY_GET]: ["GET", "/api/inbox/alerts"],
  [RpcMethod.ALERT_POLICY_SET]: ["POST", "/api/inbox/alerts"],
  [RpcMethod.NOTIFICATIONS_GET]: ["GET", "/api/notifications"],
  [RpcMethod.NOTIFICATIONS_SET]: ["POST", "/api/notifications"],
  [RpcMethod.WEB_NOTIFICATIONS_GET]: ["GET", "/api/notifications/web"],
  [RpcMethod.WEB_NOTIFICATIONS_SET]: ["POST", "/api/notifications/web"],
  [RpcMethod.NOTIFICATION_BINDING]: ["GET", "/api/notifications/binding"],
  [RpcMethod.NOTIFICATION_PREVIEW]: ["POST", "/api/notifications/preview"],
  [RpcMethod.NOTIFICATION_TEST]: ["POST", "/api/notifications/test"],
  [RpcMethod.AI_GET]: ["GET", "/api/ai"],
  [RpcMethod.AI_ACCOUNT_CREATE]: ["POST", "/api/ai/accounts"],
  [RpcMethod.AI_ACCOUNT_RENAME]: ["POST", "/api/ai/rename"],
  [RpcMethod.AI_SETTINGS_SET]: ["POST", "/api/ai/settings"],
  [RpcMethod.AI_HELPER_GET]: ["GET", "/api/ai/helper"],
  [RpcMethod.AI_HELPER_SET]: ["POST", "/api/ai/helper"],
  [RpcMethod.AI_IMAGES_GET]: ["GET", "/api/ai/images"],
  [RpcMethod.AI_IMAGES_SET]: ["POST", "/api/ai/images"],
  [RpcMethod.AI_APPROVALS_GET]: ["GET", "/api/ai/approvals"],
  [RpcMethod.AI_APPROVALS_SET]: ["POST", "/api/ai/approvals"],
  [RpcMethod.AI_LEARNING_GET]: ["GET", "/api/ai/learning"],
  [RpcMethod.AI_LEARNING_SET]: ["POST", "/api/ai/learning"],
  [RpcMethod.AI_DREAMS_GET]: ["GET", "/api/ai/dreams"],
  [RpcMethod.AI_DREAMS_CHANGE]: ["POST", "/api/ai/dreams"],
  [RpcMethod.AI_PERMISSIONS_GET]: ["GET", "/api/ai/permissions"],
  [RpcMethod.AI_PERMISSIONS_SET]: ["POST", "/api/ai/permissions"],
  [RpcMethod.AI_ASKING_GET]: ["GET", "/api/ai/asking"],
  [RpcMethod.AI_ASKING_SET]: ["POST", "/api/ai/asking"],
  [RpcMethod.AI_ASKING_ANSWERS_LIST]: ["POST", "/api/ai/asking/answers"],
  [RpcMethod.AI_ASKING_ANSWER_DELETE]: [
    "POST",
    "/api/ai/asking/answers/delete",
  ],
  [RpcMethod.AI_ACCOUNT_REMOVE]: ["POST", "/api/ai/remove"],
  [RpcMethod.AI_MODELS]: ["POST", "/api/ai/models"],
  [RpcMethod.AI_LOGIN]: ["POST", "/api/ai/login"],
  [RpcMethod.TURN_CANCEL]: ["POST", "/api/ai/cancel"],
  [RpcMethod.JOBS_LIST]: ["GET", "/api/jobs"],
  [RpcMethod.ACP_LIST]: ["POST", "/api/acp/list"],
  [RpcMethod.ACP_DETAIL]: ["POST", "/api/acp/detail"],
  [RpcMethod.ACP_BODY]: ["POST", "/api/acp/body"],
  [RpcMethod.ACP_ANSWER]: ["POST", "/api/acp/answer"],
  [RpcMethod.ACP_DECIDE]: ["POST", "/api/acp/decide"],
  [RpcMethod.ACP_INSTRUCT]: ["POST", "/api/acp/instruct"],
  [RpcMethod.ACP_STOP]: ["POST", "/api/acp/stop"],
  [RpcMethod.USAGE_GET]: ["GET", "/api/usage"],
  [RpcMethod.SCHEDULES_GET]: ["GET", "/api/schedules"],
  [RpcMethod.SCHEDULES_CHANGE]: ["POST", "/api/schedules"],
  [RpcMethod.SKILLS]: ["POST", "/api/skills"],
  [RpcMethod.MANAGE]: ["POST", "/api/manage"],
  [RpcMethod.DOCUMENTS]: ["POST", "/api/documents"],
  [RpcMethod.MCP_GET]: ["GET", "/api/mcp"],
  [RpcMethod.MCP_CHANGE]: ["POST", "/api/mcp"],
  [RpcMethod.MCP_OAUTH_GET]: ["GET", "/api/mcp/oauth"],
  [RpcMethod.MCP_OAUTH_CHANGE]: ["POST", "/api/mcp/oauth"],
  [RpcMethod.INTEGRATIONS_GET]: ["GET", "/api/integrations"],
  [RpcMethod.INTEGRATIONS_CHANGE]: ["POST", "/api/integrations"],
  [RpcMethod.VAULT_GET]: ["GET", "/api/vault"],
  [RpcMethod.VAULT_CHANGE]: ["POST", "/api/vault"],
  [RpcMethod.VAULT_REQUESTS_GET]: ["GET", "/api/vault/requests"],
  [RpcMethod.VAULT_REQUESTS_CHANGE]: ["POST", "/api/vault/requests"],
  [RpcMethod.QUESTIONS_GET]: ["GET", "/api/asking"],
  [RpcMethod.QUESTION_ANSWER]: ["POST", "/api/asking"],
  [RpcMethod.CHANNELS_GET]: ["GET", "/api/channels"],
  [RpcMethod.CHANNELS_CHANGE]: ["POST", "/api/channels"],
  [RpcMethod.CONNECTED_APPS]: ["POST", "/api/connect"],
  [RpcMethod.CONNECTED_APP_CONSENT]: ["POST", "/api/connect/consent"],
  [RpcMethod.MCP_OAUTH_NATIVE_COMPLETE]: [
    "POST",
    "/api/mcp/oauth/native-complete",
  ],
  [RpcMethod.BOT_WAITS_LIST]: ["GET", "/api/bot-waits"],
  [RpcMethod.AUTO_ORGANIZE_GET]: ["GET", "/api/chat/auto-organize"],
  [RpcMethod.AUTO_ORGANIZE_SET]: ["POST", "/api/chat/auto-organize"],
  [RpcMethod.CHAT_ARCHIVED]: ["POST", "/api/chat/archived"],
  [RpcMethod.SECURITY_NOTIFICATIONS_GET]: [
    "GET",
    "/api/notifications/security",
  ],
  [RpcMethod.SECURITY_NOTIFICATIONS_SET]: [
    "POST",
    "/api/notifications/security",
  ],
};

export interface FixtureOptions {
  target?: bigint;
  index?: number;
  scopes?: number;
  etag?: string;
  mime?: string;
  body?: string | Blob;
  maxBytes?: number;
  timeoutMs?: number;
  signal?: AbortSignal;
}

/** Selects a closed fixture label; callers cannot supply a URL or verb. */
export function domainFixture(method: RpcMethod, options: FixtureOptions = {}) {
  const target = String(options.target ?? 0n);
  let fixture = fixtures[method];
  switch (method) {
    case RpcMethod.NODE_SET_SCOPES:
      fixture = ["POST", `/api/nodes/${target}/scopes`];
      break;
    case RpcMethod.NODE_SET_NAME:
      fixture = ["POST", `/api/nodes/${target}/name`];
      break;
    case RpcMethod.NODE_UPDATE_STATUS:
      fixture = ["GET", `/api/nodes/${target}/update`];
      break;
    case RpcMethod.NODE_UPDATE_START:
      fixture = ["POST", `/api/nodes/${target}/update`];
      break;
    case RpcMethod.NODE_BOT_IMPORT:
      fixture = ["POST", `/api/nodes/${target}/bot-import`];
      break;
    case RpcMethod.NODE_MCP_CATALOG:
      fixture = ["GET", `/api/mcp/nodes/${target}`];
      break;
    case RpcMethod.DEVICE_REVOKE:
      fixture = ["POST", `/api/devices/${target}/revoke`];
      break;
    case RpcMethod.IMAGE_DOWNLOAD:
      fixture = [
        "GET",
        `/api/chat/images/${target}/${String(options.index ?? 0)}`,
      ];
      break;
    case RpcMethod.JOB_GET:
      fixture = ["GET", `/api/jobs/${target}`];
      break;
    case RpcMethod.JOB_STOP:
      fixture = ["POST", `/api/jobs/${target}/stop`];
      break;
    case RpcMethod.BOT_WAIT_REPLY:
      fixture = ["GET", `/api/bot-waits/${target}/reply`];
      break;
  }
  if (fixture === undefined)
    throw new Error(`No domain fixture for method ${String(method)}`);
  const [verb, label] = fixture;
  let path = label;
  let body = options.body;
  if (
    (method === RpcMethod.BOT_WAITS_LIST ||
      method === RpcMethod.BOT_WAIT_REPLY ||
      method === RpcMethod.USAGE_GET ||
      method === RpcMethod.JOBS_LIST) &&
    typeof body === "string"
  ) {
    const fields = JSON.parse(body) as Record<string, string>;
    const query = new URLSearchParams(fields).toString();
    if (query !== "") path += `?${query}`;
    body = undefined;
  }
  return { verb, path, body };
}
