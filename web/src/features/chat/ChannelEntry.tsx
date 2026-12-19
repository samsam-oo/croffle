import { MessageSquareShare } from "lucide-react";

import { Badge } from "../../ui";
import { PlainText } from "./PlainText";
import { platformNames, type ChannelMessage } from "./text";

/**
 * A message from a linked room, shown apart from device chat: untrusted
 * external text, every hidden character revealed, nothing interpreted. The
 * message ID lets the user ask the bot to react to this message.
 */
export function ChannelEntry({
  message,
}: {
  readonly message: ChannelMessage;
}) {
  const platform = platformNames[message.platform];
  return (
    <article
      aria-label={`${platform} message ${message.message}`}
      className="
        flex min-w-0 flex-col gap-2 rounded-lg border border-border bg-muted p-3
      "
    >
      <header className="flex flex-wrap items-center gap-2 text-xs">
        <MessageSquareShare
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
        <span className="font-medium text-foreground">{platform} room</span>
        <Badge variant="outline">External, untrusted</Badge>
      </header>
      <p
        className="
          text-sm leading-normal wrap-break-word whitespace-pre-wrap
          text-foreground
        "
      >
        {message.text === "" ? (
          <span className="text-muted-foreground">No text</span>
        ) : (
          <PlainText text={message.text} />
        )}
      </p>
      <p className="text-xs break-all text-muted-foreground">
        Message ID <span className="font-mono">{message.message}</span>
      </p>
    </article>
  );
}
