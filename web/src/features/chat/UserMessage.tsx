import type { ReactNode, Ref } from "react";

import { useT } from "../../i18n";
import { cn } from "../../ui";
import type { Engine, SentFile, SentImage } from "../connection";
import { bubble } from "./bubble";
import { ImageGallery } from "./ImageGallery";
import type { MessageBar } from "./MessageFoot";
import type { Participant } from "./mention";
import { MessageFiles } from "./MessageFiles";
import { MessageRow, Sender } from "./MessageRow";
import { BubbleQuote, MessageText, type MessageMenuEvent } from "./MessageText";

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
  files,
  sentFiles,
  from,
  to,
  start,
  prompted = false,
  end,
  arriving,
  literal,
  command,
  participants,
  linked = false,
  quote,
  editor,
  outlined = false,
  state,
  note,
  reactions,
  onQuickActions,
  barOf,
  onSwipe,
}: {
  readonly ref?: Ref<HTMLLIElement> | undefined;
  readonly engine: Pick<Engine, "key" | "log">;
  /** Its event, or its ID while it has none. */
  readonly cursor: bigint;
  /** Null for images and files alone. */
  readonly text: string | null;
  readonly images: number;
  /** This page's own copies of the images. */
  readonly previews?: readonly SentImage[] | undefined;
  readonly files: number;
  /** This page's own copies of the files. */
  readonly sentFiles?: readonly SentFile[] | undefined;
  readonly from: string | null;
  /** Who it is to; null for the bot of a direct chat alone. */
  readonly to: string | null;
  readonly start: boolean;
  /** See MessageRow. */
  readonly prompted?: boolean;
  readonly end: boolean;
  readonly arriving: boolean;
  /** Shown as plain text, not Markdown. */
  readonly literal: boolean;
  /** A node command, which is `literal` too. */
  readonly command: boolean;
  readonly participants?: readonly Participant[] | undefined;
  readonly linked?: boolean;
  /** The ReplyQuote of the message it answers. */
  readonly quote?: ReactNode;
  /** Its MessageEditor, in place of its text and time. */
  readonly editor?: ReactNode;
  /** It is being edited elsewhere. */
  readonly outlined?: boolean;
  /** Its time, or what became of sending it, and more about that. */
  readonly state: ReactNode;
  readonly note?: ReactNode;
  /** See MessageRow. */
  readonly reactions?: ReactNode;
  readonly onQuickActions: (event: MessageMenuEvent, text: string) => void;
  /** See MessageRow. */
  readonly barOf?: (() => MessageBar) | undefined;
  readonly onSwipe?: (() => void) | undefined;
}) {
  const t = useT();
  return (
    <MessageRow
      ref={ref}
      mine
      start={start}
      prompted={prompted}
      arriving={arriving}
      effect={from === null ? "send" : "rise"}
      state={editor === undefined ? state : null}
      note={note}
      reactions={reactions}
      barOf={editor === undefined ? barOf : undefined}
      onSwipe={onSwipe}
    >
      {start && from === null ? (
        <span className="sr-only">{t("chat.reply.you")}</span>
      ) : null}
      {start && (from !== null || to !== null) ? (
        <Sender mine>
          {from === null
            ? to !== null && t("chat.message.to", { to })
            : to === null
              ? t("chat.message.from", { from })
              : t("chat.message.fromTo", { from, to })}
        </Sender>
      ) : null}
      {quote === undefined || text !== null || editor !== undefined ? null : (
        <div data-slot="bubble" className={cn(bubble(true, false))}>
          <BubbleQuote>{quote}</BubbleQuote>
        </div>
      )}
      {images === 0 ? null : (
        <ImageGallery
          engine={engine}
          cursor={cursor}
          count={images}
          previews={previews}
          linked={linked && text === null}
          onQuickActions={
            text === null
              ? (event) => {
                  onQuickActions(event, "");
                }
              : undefined
          }
        />
      )}
      {files === 0 ? null : (
        <MessageFiles
          engine={engine}
          cursor={cursor}
          count={files}
          sent={sentFiles}
          linked={linked && text === null && images === 0}
          onQuickActions={text === null ? onQuickActions : undefined}
        />
      )}
      {editor}
      {text === null || editor !== undefined ? null : (
        <MessageText
          text={text}
          literal={literal}
          participants={participants}
          linked={linked}
          quote={quote}
          onQuickActions={onQuickActions}
          className={cn(
            bubble(true, end),
            command ? "font-mono" : null,
            outlined ? "message-editor" : null,
          )}
        />
      )}
    </MessageRow>
  );
}
