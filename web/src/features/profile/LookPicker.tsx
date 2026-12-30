import { memo, useId, useState } from "react";

import { t, useLocale, type PlainKey } from "../../i18n";
import { PictureChoice } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { PARTS, choose, chosen, type Slot } from "../bots/look";
import { ChannelPanel, ChannelTabs, tabId } from "../settings/ChannelTabs";

const GROUPS: readonly {
  readonly id: Slot;
  readonly label: PlainKey;
  /** What a look without a part in the slot is called. */
  readonly empty: "profile.look.auto" | "profile.look.none";
}[] = [
  { id: "shape", label: "profile.look.shape", empty: "profile.look.auto" },
  { id: "glaze", label: "profile.look.glaze", empty: "profile.look.auto" },
  { id: "temper", label: "profile.look.temper", empty: "profile.look.auto" },
  { id: "eyes", label: "profile.look.eyes", empty: "profile.look.none" },
  { id: "head", label: "profile.look.head", empty: "profile.look.none" },
  { id: "neck", label: "profile.look.neck", empty: "profile.look.none" },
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
  const none = GROUPS.find(({ id }) => id === shown)?.empty;
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2">
      <div className="flex items-baseline justify-between gap-2">
        <h3 id={headingId} className="text-sm font-medium">
          {t("profile.look")}
        </h3>
        {/* Touch has no tooltips. The checked radio says it already. */}
        <span aria-hidden="true" className="text-xs text-muted-foreground">
          {chosen(look, shown)?.label ?? (none && t(none))}
        </span>
      </div>
      <ChannelTabs
        base={base}
        label={t("profile.look.parts")}
        tabs={GROUPS.map(({ id, label }) => ({ id, label: t(label) }))}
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
                { id: null, label: t(empty) },
                ...PARTS.filter((part) => part.slot === slot),
              ].map(({ id, label }, index) => {
                const column = index % COLUMNS;
                const auto = id === null && empty === "profile.look.auto";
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
