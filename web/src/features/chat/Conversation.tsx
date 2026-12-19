import { ArrowUp, FileText, Globe, SquareTerminal } from "lucide-react";
import { BotAvatar } from "../bots/BotAvatar";
import {
  stateLabels,
  type SampleBot,
  type ThreadEntry,
} from "../bots/sample-bots";
import { Badge, Button, Input } from "../../ui";

const stepIcons = {
  browser: Globe,
  shell: SquareTerminal,
  file: FileText,
} as const;

function Entry({
  entry,
  bot,
}: {
  readonly entry: ThreadEntry;
  readonly bot: SampleBot;
}) {
  if (entry.kind === "step") {
    const Icon = stepIcons[entry.step];
    return (
      <li className="flex pl-12">
        <span
          className="
            flex min-w-0 items-center gap-2 rounded-full border border-border
            bg-card px-3 py-1 text-xs text-muted-foreground
          "
        >
          <Icon aria-hidden="true" className="size-4 shrink-0" />
          <span className="truncate font-mono">{entry.text}</span>
        </span>
      </li>
    );
  }

  if (entry.kind === "user") {
    return (
      <li className="flex flex-col items-end gap-1 pl-12">
        <p
          className="
            rounded-lg bg-muted px-4 py-2 text-base leading-normal
            text-foreground
          "
        >
          {entry.text}
        </p>
        <span className="text-xs text-muted-foreground">
          You · <time>{entry.time}</time>
        </span>
      </li>
    );
  }

  return (
    <li className="flex gap-4 pr-12">
      <BotAvatar mark={bot.mark} />
      <div className="flex min-w-0 flex-col gap-1">
        <span className="text-xs text-muted-foreground">
          <span className="font-medium text-foreground">{bot.name}</span> ·{" "}
          <time>{entry.time}</time>
        </span>
        <p className="text-base leading-normal text-foreground">{entry.text}</p>
      </div>
    </li>
  );
}

export function Conversation({ bot }: { readonly bot: SampleBot }) {
  return (
    <section
      aria-labelledby="conversation-heading"
      className="
        flex min-w-0 flex-col
        lg:col-span-6 lg:min-h-0
        xl:col-span-7
      "
    >
      <div
        className="
          flex items-center gap-3 border-b border-border px-4 py-3
          sm:px-6
        "
      >
        <BotAvatar mark={bot.mark} size="lg" />
        <div className="flex min-w-0 flex-col">
          <h2
            id="conversation-heading"
            className="truncate text-lg font-semibold text-foreground"
          >
            {bot.name}
          </h2>
          <p className="truncate text-xs text-muted-foreground">{bot.role}</p>
        </div>
        <Badge variant={bot.state} dot className="ml-auto">
          {stateLabels[bot.state]}
        </Badge>
      </div>

      <div
        className="
          flex flex-1 flex-col px-4 py-6
          sm:px-6
          lg:min-h-0 lg:overflow-y-auto
        "
      >
        <div
          className="
            mx-auto flex w-full flex-1 flex-col gap-6
            xl:w-5/6
          "
        >
          <p
            className="
              self-center rounded-full border border-border px-3 py-1 text-xs
              text-muted-foreground
            "
          >
            Sample conversation · not connected to an engine
          </p>
          {bot.thread.length === 0 ? (
            <div
              className="
                flex flex-1 flex-col items-center justify-center gap-2 py-12
                text-center
              "
            >
              <BotAvatar mark={bot.mark} size="lg" />
              <p className="text-base font-medium text-foreground">
                No conversation with {bot.name} yet
              </p>
              <p className="text-sm text-muted-foreground">
                Messages will appear here once chat is available.
              </p>
            </div>
          ) : (
            <ol
              aria-label={`Conversation with ${bot.name}`}
              className="flex flex-col gap-4"
            >
              {bot.thread.map((entry) => (
                <Entry key={entry.id} entry={entry} bot={bot} />
              ))}
            </ol>
          )}
        </div>
      </div>

      <div
        className="
          border-t border-border px-4 py-4
          sm:px-6
        "
      >
        <div
          className="
            mx-auto flex w-full flex-col gap-2
            xl:w-5/6
          "
        >
          <div className="flex items-center gap-2">
            <Input
              disabled
              aria-label={`Message ${bot.name}`}
              placeholder={`Message ${bot.name}`}
            />
            <Button size="icon" disabled aria-label="Send message">
              <ArrowUp aria-hidden="true" className="size-4" />
            </Button>
          </div>
          <p className="text-xs text-muted-foreground">
            Sending messages is not available in this preview.
          </p>
        </div>
      </div>
    </section>
  );
}
