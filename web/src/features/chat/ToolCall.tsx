import { Wrench } from "lucide-react";

import type { Bot, Engine } from "../connection";
import { Badge } from "../../ui";
import { actorName } from "./actors";
import { Outcome } from "./Outcome";
import { PlainText } from "./PlainText";
import {
  actionLabels,
  channelLabels,
  parseAction,
  parseChannelCommand,
  platformNames,
} from "./text";
import type { Item } from "./timeline";

type Tool = Extract<Item, { type: "tool" }>;

/**
 * An action the AI ran during its turn without needing approval, on a node
 * or a linked room: the exact action, hidden characters shown, then its
 * outcome. Messages read from a room are marked as untrusted.
 */
export function ToolCall({
  tool,
  bot,
  engine,
}: {
  readonly tool: Tool;
  readonly bot: Bot;
  readonly engine: Engine;
}) {
  const action = parseAction(tool.action);
  const channel = action ? null : parseChannelCommand(tool.action);
  const label = action
    ? actionLabels[action.verb]
    : channel
      ? `${channelLabels[channel.verb]} · ${platformNames[channel.platform]} room`
      : "Action";
  return (
    <div className="flex min-w-0 flex-col gap-2 rounded-xl bg-surface p-3">
      <p className="flex items-center gap-1 text-xs text-muted-foreground">
        <Wrench aria-hidden="true" className="size-4 shrink-0" />
        <span>
          <span className="font-medium text-foreground">{label}</span> by{" "}
          {bot.name}
          {tool.outcome
            ? null
            : channel
              ? " · in progress"
              : " · running on a node"}
        </span>
      </p>
      <pre
        className="
          rounded-lg bg-surface-sunken px-3 py-2 font-mono text-sm
          wrap-break-word whitespace-pre-wrap text-foreground
        "
      >
        <PlainText text={tool.action} strict />
      </pre>
      {channel?.verb === "recent" && tool.outcome?.kind === "result" ? (
        <Badge variant="outline" className="self-start">
          External, untrusted
        </Badge>
      ) : null}
      {tool.outcome ? (
        <Outcome
          outcome={tool.outcome}
          actor={actorName(tool.outcome.actorId, engine)}
        />
      ) : null}
    </div>
  );
}
