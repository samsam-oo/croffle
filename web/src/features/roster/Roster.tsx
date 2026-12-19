import { BotAvatar } from "../bots/BotAvatar";
import { stateLabels, type SampleBot } from "../bots/sample-bots";
import { Badge, Button, cn } from "../../ui";

export function Roster({
  bots,
  selectedId,
  onSelect,
}: {
  readonly bots: readonly SampleBot[];
  readonly selectedId: string;
  readonly onSelect: (id: string) => void;
}) {
  return (
    <nav
      aria-labelledby="roster-heading"
      className="
        flex min-w-0 flex-col gap-3 border-b border-border p-3
        lg:col-span-3 lg:min-h-0 lg:border-r lg:border-b-0
        xl:col-span-2
      "
    >
      <div className="flex items-center justify-between gap-2 px-2">
        <h2
          id="roster-heading"
          className="text-sm font-semibold text-foreground"
        >
          Bots
        </h2>
        <Badge variant="secondary">Sample</Badge>
      </div>
      <ul
        className="
          flex gap-1 overflow-x-auto
          lg:flex-col lg:overflow-y-auto
        "
      >
        {bots.map((bot) => {
          const selected = bot.id === selectedId;
          return (
            <li key={bot.id} className="shrink-0">
              <Button
                variant="ghost"
                aria-current={selected ? "true" : undefined}
                onClick={() => {
                  onSelect(bot.id);
                }}
                className={cn(
                  "w-full justify-start gap-3 px-2 py-2 text-left",
                  selected && "bg-muted text-foreground",
                )}
              >
                <BotAvatar mark={bot.mark} state={bot.state} />
                <span className="flex min-w-0 flex-col">
                  <span className="truncate text-sm font-medium text-foreground">
                    {bot.name}
                  </span>
                  <span
                    className="
                      truncate text-xs font-normal text-muted-foreground
                    "
                  >
                    {bot.role} · {stateLabels[bot.state]}
                  </span>
                </span>
              </Button>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
