import type { ReactNode, Ref } from "react";

import { cn } from "../../ui";
import type { Engine, SentImage } from "../connection";
import { Arrival } from "./Arrival";
import { ImageGallery } from "./ImageGallery";
import type { Participant } from "./mention";
import { MessageText, type MessageMenuEvent } from "./MessageText";

/**
 * A message of the user in the log: from this device (`from` null), which
 * needs no visible name, or another one. A message on its way looks the same,
 * so it stays as it is once it is confirmed.
 */
export function UserMessage({
  ref,
  engine,
  cursor,
  text,
  images,
  previews,
  from,
  to,
  start,
  end,
  arriving,
  literal,
  command,
  participants,
  linked = false,
  onQuickActions,
  children,
}: {
  readonly ref?: Ref<HTMLLIElement> | undefined;
  readonly engine: Pick<Engine, "key" | "log">;
  /** Its event, or its ID while it has none. */
  readonly cursor: bigint;
  /** Null for images alone. */
  readonly text: string | null;
  readonly images: number;
  /** This page's own copies of the images. */
  readonly previews?: readonly SentImage[] | undefined;
  readonly from: string | null;
  /** Who it is to; null for the bot of a direct chat alone. */
  readonly to: string | null;
  readonly start: boolean;
  readonly end: boolean;
  readonly arriving: boolean;
  /** Shown as plain text, not Markdown. */
  readonly literal: boolean;
  /** A node command, which is `literal` too. */
  readonly command: boolean;
  readonly participants?: readonly Participant[] | undefined;
  readonly linked?: boolean;
  readonly onQuickActions: (event: MessageMenuEvent, text: string) => void;
  /** Its time, or what became of sending it. */
  readonly children: ReactNode;
}) {
  return (
    <li
      ref={ref}
      className={cn(
        `
          pl-8
          sm:pl-24
        `,
        start && "mt-4",
        start && "sm:mt-6",
      )}
    >
      <Arrival
        arriving={arriving}
        effect={from === null ? "send" : "rise"}
        className="flex flex-col items-end gap-1"
      >
        {start ? (
          from === null ? (
            <>
              <span className="sr-only">You</span>
              {to === null ? null : (
                <span
                  className="
                    px-3 text-xs text-muted-foreground
                    lg:px-4
                  "
                >
                  To {to}
                </span>
              )}
            </>
          ) : (
            <span
              className="
                px-3 text-xs text-muted-foreground
                lg:px-4
              "
            >
              From {from}
              {to === null ? null : ` to ${to}`}
            </span>
          )
        ) : null}
        {images === 0 ? null : (
          <ImageGallery
            engine={engine}
            cursor={cursor}
            count={images}
            previews={previews}
            linked={linked && text === null}
          />
        )}
        {text === null ? null : (
          <MessageText
            text={text}
            literal={literal}
            participants={participants}
            linked={linked}
            onQuickActions={onQuickActions}
            className={cn(
              `
                max-w-full rounded-2xl bg-bubble-self px-3 py-2 text-lg
                leading-normal wrap-break-word whitespace-pre-wrap
                text-bubble-self-foreground
                sm:text-base
                lg:px-4
              `,
              // Bubbles of one group meet with tighter corners.
              start ? "max-lg:rounded-tr-md" : "rounded-tr-md",
              end ? null : "rounded-br-md",
              command ? "font-mono" : null,
            )}
          />
        )}
        {children}
      </Arrival>
    </li>
  );
}
