import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";

import { cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { ProfileAvatar } from "../people/ProfileAvatar";
import type { Face } from "./explorer";

/**
 * Who is in a closed folder, set apart by the tone behind them (`--cut`).
 * Decorative: opening it shows their names.
 */
export function FolderFaces({ faces }: { readonly faces: readonly Face[] }) {
  return faces.map(({ key, name, botId, avatar }, at) => (
    <span key={key} className={cn(at > 0 && "-ml-0.5 avatar-cut cut-fine")}>
      {avatar === undefined ? (
        <BotAvatar name={name} botId={botId} size="sm" />
      ) : (
        <ProfileAvatar name={name} avatar={avatar} size="sm" />
      )}
    </span>
  ));
}

/** What a folder's head ends in, on one edge at every depth. */
export function FolderEnd({
  open,
  status,
}: {
  readonly open: boolean;
  /** Its unread messages, and closed what a chat in it is doing. */
  readonly status: ReactNode;
}) {
  return (
    <span className="flex shrink-0 items-center gap-2">
      {status}
      <ChevronRight
        aria-hidden="true"
        className={cn(
          `
            size-4 shrink-0 text-muted-foreground transition-transform
            duration-150
            motion-reduce:transition-none
          `,
          open && "rotate-90",
        )}
      />
    </span>
  );
}

/**
 * The head of a folder, closed or open: both keep its height and columns, so
 * opening it moves nothing in it. The tools that show on hover take the place
 * of the faces, whose room is never narrower.
 */
export function FolderHead({
  title,
  faces,
  open,
  status,
}: {
  readonly title: string;
  readonly faces: ReactNode;
  readonly open: boolean;
  readonly status: ReactNode;
}) {
  return (
    <>
      <span title={title} className="min-w-0 flex-1 truncate">
        {title}
      </span>
      <span
        className="
          flex shrink-0 justify-end
          lg:pointer-fine:min-w-8
          lg:pointer-fine:group-hover:invisible
          lg:pointer-fine:group-has-focus-visible:invisible
        "
      >
        {faces}
      </span>
      <FolderEnd open={open} status={status} />
    </>
  );
}
