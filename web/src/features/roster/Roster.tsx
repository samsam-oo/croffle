import type { Bot } from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import { CreateBotDialog } from "../bots/CreateBotDialog";
import { Button, cn } from "../../ui";

/** The shared bot roster: a column on wide screens, a scrolling strip on narrow ones. */
export function Roster({
  bots,
  selectedId,
  onSelect,
  onCreate,
  canCreate,
}: {
  readonly bots: readonly Bot[];
  readonly selectedId: number | null;
  readonly onSelect: (id: number) => void;
  readonly onCreate: (name: string) => void;
  readonly canCreate: boolean;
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
      <div className="flex items-center justify-between gap-2 pl-2">
        <h2
          id="roster-heading"
          className="text-sm font-semibold text-foreground"
        >
          Bots
        </h2>
        <CreateBotDialog onCreate={onCreate} disabled={!canCreate} />
      </div>
      {bots.length === 0 ? (
        <p className="px-2 text-sm text-muted-foreground">No bots yet.</p>
      ) : (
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
                  <BotAvatar name={bot.name} />
                  <span className="min-w-0 truncate text-sm font-medium">
                    {bot.name}
                  </span>
                </Button>
              </li>
            );
          })}
        </ul>
      )}
    </nav>
  );
}
