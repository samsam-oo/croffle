import { memo, useId, useState } from "react";

import { useLocale } from "../../i18n";
import { PictureChoice } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { PARTS, choose, chosen, type Slot } from "../bots/look";
import { ChannelPanel, ChannelTabs, tabId } from "../settings/ChannelTabs";

const GROUPS: readonly {
  readonly id: Slot;
  readonly label: string;
  /** What a look without a part in the slot is called. */
  readonly empty: "Auto" | "None";
}[] = [
  { id: "shape", label: "Shape", empty: "Auto" },
  { id: "glaze", label: "Color", empty: "Auto" },
  { id: "temper", label: "Personality", empty: "Auto" },
  { id: "eyes", label: "Eyes", empty: "None" },
  { id: "head", label: "Head", empty: "None" },
  { id: "neck", label: "Neck", empty: "None" },
];

/** As `grid-cols-6`: wide enough to press at 320 px. */
const COLUMNS = 6;

/**
 * What the bot's drawn picture is made of, each choice shown on the bot
 * itself. One group shows at a time, and only its pictures are drawn.
 */
export const LookPicker = memo(function LookPicker({
  name,
  look,
  disabled,
  onChange,
}: {
  readonly name: string;
  readonly look: string;
  readonly disabled: boolean;
  readonly onChange: (look: string) => void;
}) {
  useLocale();
  const base = useId();
  const headingId = `${base}-heading`;
  const [shown, setShown] = useState<Slot>("shape");
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2">
      <div className="flex items-baseline justify-between gap-2">
        <h3 id={headingId} className="text-sm font-medium">
          Look
        </h3>
        {/* Touch has no tooltips. The checked radio says it already. */}
        <span aria-hidden="true" className="text-xs text-muted-foreground">
          {chosen(look, shown)?.label ??
            GROUPS.find(({ id }) => id === shown)?.empty}
        </span>
      </div>
      <ChannelTabs
        base={base}
        label="Parts of the look"
        tabs={GROUPS}
        active={shown}
        wraps
        onChange={setShown}
      />
      {GROUPS.map(({ id: slot, empty }) => (
        <ChannelPanel key={slot} base={base} id={slot} active={slot === shown}>
          {slot === shown && (
            <div
              role="radiogroup"
              aria-labelledby={tabId(base, slot)}
              // Two rows even for one, so the form below stays in place.
              className="grid grid-cols-6 grid-rows-2 gap-0.5"
            >
              {[
                { id: null, label: empty },
                ...PARTS.filter((part) => part.slot === slot),
              ].map(({ id, label }, index) => {
                const column = index % COLUMNS;
                const auto = id === null && empty === "Auto";
                const avatar = (
                  <BotAvatar
                    name={name}
                    look={choose(look, slot, id)}
                    size={auto ? "tile" : "lg"}
                  />
                );
                return (
                  <PictureChoice
                    key={id}
                    name={`${base}-${slot}`}
                    label={label}
                    align={
                      column === 0
                        ? "start"
                        : column === COLUMNS - 1
                          ? "end"
                          : undefined
                    }
                    checked={id === (chosen(look, slot)?.id ?? null)}
                    disabled={disabled}
                    onChoose={() => {
                      onChange(choose(look, slot, id));
                    }}
                  >
                    {auto ? (
                      // Another choice has the same picture.
                      <span className="flex flex-col items-center">
                        {avatar}
                        <span
                          aria-hidden="true"
                          className="text-xs leading-tight"
                        >
                          {label}
                        </span>
                      </span>
                    ) : (
                      avatar
                    )}
                  </PictureChoice>
                );
              })}
            </div>
          )}
        </ChannelPanel>
      ))}
    </section>
  );
});
