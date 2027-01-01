import type { ComponentProps, ReactNode } from "react";

import { cn } from "../../ui";
import { LogItem } from "./LogItem";
import { PlainText } from "./PlainText";

/** Which rows of activity stand right around one, with nothing between. */
export interface InRun {
  /** One stands right above it. */
  readonly above: boolean;
  /** One stands right below it. */
  readonly below: boolean;
}

/**
 * What went on beside the messages of a log, such as a step of a bot or the
 * end of a background command, as one low row. Those in a row form a run: no
 * space between them, and one line through all their icons, of which each row
 * draws its own part (`activity-node` in tokens.css). `opens` is for one that
 * lists more rows below its own, which then go on with the line themselves.
 */
export function ActivityRow({
  above,
  below,
  opens = false,
  className,
  ...props
}: ComponentProps<"li"> & InRun & { readonly opens?: boolean }) {
  return (
    <LogItem
      data-above={above || undefined}
      data-below={(below && !opens) || undefined}
      className={cn(
        "activity-node",
        !above && "mt-1",
        !below && "mb-1",
        className,
      )}
      {...props}
    />
  );
}

/**
 * What such a row shows, in a flex box: its icon in the column of all icons,
 * which is that of the avatars where there is one, then the words with `after`
 * right behind them, and `end` at the right edge.
 */
export function ActivityLine({
  icon,
  after,
  end,
  children,
}: {
  readonly icon: ReactNode;
  readonly after?: ReactNode;
  readonly end?: ReactNode;
  readonly children: ReactNode;
}) {
  return (
    <>
      <span
        className="
          flex h-8 w-8 shrink-0 items-center justify-center
          lg:w-6
        "
      >
        {icon}
      </span>
      <span
        className="
          flex min-w-0 flex-1 items-center gap-2 pr-2 pl-3
          lg:pl-2
        "
      >
        {children}
        {after}
        {end === undefined ? null : (
          <span className="ml-auto flex shrink-0 items-center gap-1">
            {end}
          </span>
        )}
      </span>
    </>
  );
}

/** Whose row it is, at its end, where several bots may speak. */
export function ActivityBot({ name }: { readonly name: string }) {
  return (
    <bdi className="max-w-24 truncate">
      <PlainText text={name} />
    </bdi>
  );
}
