import { useId, type Ref } from "react";

import type { Bot } from "../connection";
import { BotAvatar } from "../bots/BotAvatar";
import { CreateBotDialog } from "../bots/CreateBotDialog";
import { PlainText } from "../chat/PlainText";
import { Button, cn } from "../../ui";
import type { BotState, BotSummary } from "./summary";

/**
 * Every state is a colored dot; its label is the dot's title and the start of
 * the row's description. Non-idle states also show the label (or its shorter
 * `short` form) as quiet text beside the dot, so they never rely on color alone.
 */
const stateDots: Readonly<
  Record<
    BotState,
    { readonly label: string; readonly short?: string; readonly dot: string }
  >
> = {
  idle: { label: "Idle", dot: "bg-idle" },
  thinking: { label: "Replying", dot: "bg-thinking" },
  working: { label: "Running", dot: "bg-working" },
  waiting: { label: "Needs approval", short: "Approval", dot: "bg-waiting" },
  blocked: { label: "Failed", dot: "bg-blocked" },
  done: { label: "Done", dot: "bg-done" },
};

/**
 * One bot as a messenger row; the selected row inverts its avatar. The
 * accessible name stays the bot name; the state and the preview are its
 * description.
 */
function BotRow({
  bot,
  summary,
  selected,
  selectedRef,
  onSelect,
}: {
  readonly bot: Bot;
  readonly summary: BotSummary | undefined;
  readonly selected: boolean;
  readonly selectedRef: Ref<HTMLButtonElement>;
  readonly onSelect: (id: number) => void;
}) {
  const descriptionId = useId();
  const state = stateDots[summary?.state ?? "idle"];
  const preview = summary?.preview ?? null;
  return (
    <li>
      <Button
        ref={selected ? selectedRef : undefined}
        variant="ghost"
        aria-current={selected ? "true" : undefined}
        aria-describedby={descriptionId}
        onClick={() => {
          onSelect(bot.id);
        }}
        className={cn(
          "w-full justify-start gap-3 rounded-xl px-3 py-2 text-left",
          selected
            ? `
              bg-surface-raised
              hover:bg-surface-raised
            `
            : "hover:bg-surface-raised/60",
        )}
      >
        <BotAvatar name={bot.name} size="lg" inverted={selected} />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-center gap-2">
            <span
              className="
                min-w-0 flex-1 truncate text-base font-medium text-foreground
              "
            >
              {bot.name}
            </span>
            {summary !== undefined && summary.state !== "idle" && (
              <span
                aria-hidden="true"
                className="
                  shrink-0 text-xs whitespace-nowrap text-muted-foreground
                "
              >
                {state.short ?? state.label}
              </span>
            )}
            <span
              aria-hidden="true"
              title={state.label}
              className={cn("h-2 w-2 shrink-0 rounded-full", state.dot)}
            />
          </span>
          <span
            id={descriptionId}
            aria-hidden="true"
            className="truncate text-sm font-normal text-muted-foreground"
          >
            <span className="sr-only">{state.label}, </span>
            {preview === null ? (
              "No messages yet"
            ) : (
              <PlainText text={preview} />
            )}
          </span>
        </span>
      </Button>
    </li>
  );
}

/** The shared bot roster as a messenger list: avatar, name, state, and the latest message. */
export function Roster({
  bots,
  summaries,
  selectedId,
  selectedRef,
  onSelect,
  onCreate,
  canCreate,
}: {
  readonly bots: readonly Bot[];
  readonly summaries: ReadonlyMap<number, BotSummary>;
  readonly selectedId: number | null;
  /** Receives the selected row, to return focus to it. */
  readonly selectedRef: Ref<HTMLButtonElement>;
  readonly onSelect: (id: number) => void;
  readonly onCreate: (name: string) => void;
  readonly canCreate: boolean;
}) {
  return (
    <nav
      aria-labelledby="roster-heading"
      className="flex min-h-0 flex-1 flex-col gap-3 pt-4"
    >
      <div className="flex items-center justify-between gap-2 pr-3 pl-5">
        <h2
          id="roster-heading"
          className="text-lg font-semibold tracking-tight text-foreground"
        >
          Bots
        </h2>
        <CreateBotDialog onCreate={onCreate} disabled={!canCreate} />
      </div>
      {bots.length === 0 ? (
        <p className="px-5 text-sm text-muted-foreground">No bots yet.</p>
      ) : (
        <ul
          className="
            relative flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto px-2
            pb-3
          "
        >
          {bots.map((bot) => (
            <BotRow
              key={bot.id}
              bot={bot}
              summary={summaries.get(bot.id)}
              selected={bot.id === selectedId}
              selectedRef={selectedRef}
              onSelect={onSelect}
            />
          ))}
        </ul>
      )}
    </nav>
  );
}
