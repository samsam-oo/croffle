import { Hand, Undo2 } from "lucide-react";
import { type RefObject, useEffect, useState } from "react";

import { t } from "../../i18n";
import { Button, cn } from "../../ui";
import { useViewerLayout } from "../screen/ViewerFrame";

/** How long a new control shows the keys that end it. */
const HINT_MS = 4000;

/**
 * Takes control, takes the request for it back, or returns it. The keys that
 * also return it show beside it at first, and whenever it is pointed at; on a
 * phone, which has none, never.
 */
export function ControlButton({
  button,
  state,
  who,
  hintId,
  disabled,
  onPress,
}: {
  readonly button: RefObject<HTMLButtonElement | null>;
  readonly state: "none" | "taking" | "held";
  /** What the bot is called, to which control returns. */
  readonly who: string;
  /** For the text that names the keys, only there while `held`. */
  readonly hintId: string;
  readonly disabled: boolean;
  readonly onPress: () => void;
}) {
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const Icon = state === "none" ? Hand : Undo2;
  return (
    <span
      className="relative inline-flex shrink-0"
      onPointerEnter={(event) => {
        setHovered(event.pointerType !== "touch");
      }}
      onPointerLeave={() => {
        setHovered(false);
      }}
      onFocus={(event) => {
        setFocused(event.target.matches(":focus-visible"));
      }}
      onBlur={() => {
        setFocused(false);
      }}
    >
      <Button
        ref={button}
        variant={state === "none" ? "outline" : "default"}
        aria-describedby={state === "held" ? hintId : undefined}
        size="sm"
        className={cn(
          "gap-2 rounded-full px-3 text-sm",
          state === "none" && "bg-background",
        )}
        disabled={disabled}
        onClick={onPress}
      >
        <Icon aria-hidden="true" className="size-4" />
        {state === "held"
          ? t("browser.return", { who })
          : state === "taking"
            ? t("browser.cancelTake")
            : t("browser.take")}
      </Button>
      {state === "held" ? (
        <ReturnHint id={hintId} open={hovered || focused} />
      ) : null}
    </span>
  );
}

function ReturnHint({
  id,
  open,
}: {
  readonly id: string;
  readonly open: boolean;
}) {
  const phone = useViewerLayout() === "phone";
  const [fresh, setFresh] = useState(true);
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setFresh(false);
    }, HINT_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, []);
  return (
    <span
      hidden={phone || !(open || fresh)}
      className="
        pointer-events-none absolute top-8 right-0 z-overlay pt-2
        pointer-coarse:hidden
      "
    >
      <span
        id={id}
        role="tooltip"
        className="
          flex animate-fade-in rounded-lg bg-primary px-2 py-1 text-xs
          font-medium whitespace-nowrap text-primary-foreground shadow-md
        "
      >
        {t("browser.returnHint")}
      </span>
    </span>
  );
}
