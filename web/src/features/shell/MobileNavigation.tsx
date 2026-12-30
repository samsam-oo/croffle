import {
  createLucideIcon,
  Settings,
  UserRound,
  type LucideIcon,
} from "lucide-react";
import { createContext, useId, type ReactElement, type ReactNode } from "react";

import { selectionFeedback } from "../../haptics";
import { Badge, Button, cn, type ButtonProps } from "../../ui";

/** The same controls stay mounted in the rail and in the bottom bar. */
export const MobileNavigation = createContext(false);

/** A stable home outside the bar; only a visible, valid page covers the app. */
export const SettingsPane = createContext<
  (body: ReactNode, open: boolean) => ReactNode
>((body) => body);

const SolidUserRound = createLucideIcon({
  name: "solid-user-round",
  node: [
    ["circle", { cx: 12, cy: 7, r: 5, key: "head" }],
    [
      "path",
      {
        d: "M3 20c0-3.5 4-6.5 9-6.5s9 3 9 6.5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z",
        key: "shoulders",
      },
    ],
  ],
});

function NavigationIcon({
  icon,
  current,
}: {
  readonly icon: LucideIcon;
  readonly current: boolean;
}) {
  const cutout = useId();
  const Icon = current && icon === UserRound ? SolidUserRound : icon;
  const gear = current && icon === Settings;
  return (
    <Icon
      aria-hidden="true"
      stroke={Icon === SolidUserRound ? "none" : "currentColor"}
      strokeWidth={1.75}
      className={cn(
        `
          size-6 scale-110
          motion-safe:transition
          motion-safe:group-active/tab:scale-100
          motion-safe:group-active/tab:duration-100
        `,
        current ? "fill-current" : "fill-transparent",
      )}
      clipPath={gear ? `url(#${cutout})` : undefined}
    >
      {gear ? (
        <clipPath id={cutout}>
          <path
            clipRule="evenodd"
            d="M0 0H24V24H0ZM8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0Z"
          />
        </clipPath>
      ) : null}
    </Icon>
  );
}

/** The full column is the target; the filled icon marks the current page. */
export function NavigationButton({
  icon: Icon,
  label,
  current = false,
  indicator,
  description,
  onClick,
  ...props
}: ButtonProps & {
  readonly icon: LucideIcon;
  readonly label: string;
  readonly current?: boolean;
  readonly indicator?: number | "waiting" | ReactElement | null | undefined;
  readonly description?: ReactNode;
}) {
  const status = useId();
  return (
    <span className="relative grid min-w-0">
      <Button
        variant="ghost"
        aria-label={label}
        aria-current={current ? "page" : undefined}
        aria-describedby={description ? status : undefined}
        className={cn(
          `
            group/tab min-w-0 px-0 py-4
            hover:bg-transparent
            focus-visible:inset-ring-2 focus-visible:inset-ring-ring
            focus-visible:outline-hidden
            active:bg-transparent
          `,
          current && "text-foreground",
        )}
        {...props}
        onClick={(event) => {
          selectionFeedback();
          onClick?.(event);
        }}
      >
        <NavigationIcon icon={Icon} current={current} />
      </Button>
      {/* Over the icon, not in the button: a number shown in it would have to
          be part of its name. */}
      <span
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 m-auto h-6 w-6"
      >
        {indicator === "waiting" ? (
          <span
            className="
              absolute -top-0.5 -right-0.5 h-2 w-2 rounded-full bg-waiting
              ring-2 ring-sidebar
              forced-colors:border forced-colors:border-current
            "
          />
        ) : typeof indicator !== "number" ? (
          indicator
        ) : indicator > 0 ? (
          <Badge
            className="
              absolute -top-2 left-4 min-w-4 justify-center rounded-full
              bg-warning px-1 py-0 text-warning-foreground tabular-nums ring-2
              ring-sidebar
            "
          >
            {indicator > 99 ? "99+" : indicator}
          </Badge>
        ) : null}
      </span>
      {description ? (
        <span id={status} className="sr-only">
          {description}
        </span>
      ) : null}
    </span>
  );
}
