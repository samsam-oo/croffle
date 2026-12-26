import { newConfig, type ChannelConfig } from "../features/settings/channels";

/**
 * Design preview only: made-up app changes the AI asks for with `/manage`,
 * each waiting in a chat of its own. As with the real engine, the chat names
 * only the kind of change; its exact request comes from `/api/manage` in
 * api.ts, which alone can approve it.
 */

type Field = "token" | "app_token";

type Request =
  | {
      readonly op: "change_channels";
      readonly body: { readonly op: "save"; readonly config: ChannelConfig };
      readonly credentials: true;
    }
  | {
      readonly op: "change_mcp";
      readonly body: {
        readonly op: "add";
        readonly name: string;
        readonly url: string;
        readonly bot_ids: readonly number[];
      };
    }
  | { readonly op: "pair_node" };

/**
 * Stands in for a node's one-time token, in its form only: all zeros, which
 * no engine issues, so its link pairs nothing.
 */
export const NODE_TOKEN = "0".repeat(64);

/** The bot that asks for every change here. */
export const MANAGER = 1;

export interface Managed {
  /** Its chat, whose approval has the same ID. */
  readonly id: number;
  readonly title: string;
  /** What the user wrote before the AI asked. */
  readonly ask: string;
  readonly request: Request;
  /** The private values the person approving enters. */
  readonly fields: readonly Field[];
  /** What the AI writes once the change was made. */
  readonly done: string;
}

/**
 * The names differ from those in api.ts, which every new one must, and the
 * IDs follow those of the chats in fixtures.ts.
 */
export const MANAGED: readonly Managed[] = [
  {
    id: 18,
    title: "Connect Slack",
    ask: "Connect yourself to our Slack workspace.",
    request: {
      op: "change_channels",
      body: { op: "save", config: newConfig("slack", "Support workspace", 1) },
      credentials: true,
    },
    fields: ["token", "app_token"],
    done: "Slack is set up. Mention me in a channel I'm in to try it.",
  },
  {
    id: 19,
    title: "Connect Discord",
    ask: "Set yourself up on our Discord server.",
    request: {
      op: "change_channels",
      body: {
        op: "save",
        config: newConfig("discord", "Community server", 1),
      },
      credentials: true,
    },
    fields: ["token"],
    done: "Discord is set up. Mention me on the server to try it.",
  },
  {
    id: 20,
    title: "Add an MCP server",
    ask: "Add our release notes MCP server for yourself.",
    request: {
      op: "change_mcp",
      body: {
        op: "add",
        name: "Release notes",
        url: "https://releases.example.com/mcp",
        bot_ids: [1],
      },
    },
    fields: [],
    done: "I added Release notes and can use it from my next reply.",
  },
  {
    id: 21,
    title: "Pair a node",
    ask: "Get me a link to pair another computer.",
    request: { op: "pair_node" },
    fields: [],
    done: "Your link is ready above, where only you can see it. This is the design preview, so it is a sample that pairs nothing.",
  },
];

/** The chats of the preview shown, as far as these approvals need them. */
export interface ManagedChats {
  /** Whether approval `id` still waits for a decision. */
  readonly waiting: (id: number) => boolean;
  /** Logs approval `id` and how its change went: null or an error code. */
  readonly settle: (id: number, error: string | null) => void;
}

let chats: ManagedChats | null = null;

/** The chats shown now; null before the app rendered. */
export function managedChats(): ManagedChats | null {
  return chats;
}

/** Shows approvals in `shown` until the returned function is called. */
export function connectManaged(shown: ManagedChats): () => void {
  chats = shown;
  return () => {
    if (chats === shown) chats = null;
  };
}
