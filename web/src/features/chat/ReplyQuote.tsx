import { Reply, X } from "lucide-react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { PlainText } from "./PlainText";

/** The message another one answers, as far as is known. */
export type Quoted =
  | {
      readonly state: "shown";
      /** Who wrote it; null for the user here. */
      readonly name: string | null;
      /** The start of it on one line, without the marks of its Markdown. */
      readonly text: string;
    }
  /** Still being read from the engine. */
  | { readonly state: "loading" }
  /** Deleted, so nothing of it shows any more. */
  | { readonly state: "gone" };

/**
 * The message that another one answers, on two short lines: who wrote it, or
 * in the message field whom the answer is to (`to`), over the start of its
 * text. It looks the same in the field, where `onRemove` lets go of it, and in
 * the bubble once sent, where a press (`onOpen`) goes to the message.
 */
export function ReplyQuote({
  quoted,
  to = false,
  onOpen,
  onRemove,
  className,
}: {
  readonly quoted: Quoted;
  readonly to?: boolean;
  readonly onOpen?: (() => void) | undefined;
  readonly onRemove?: (() => void) | undefined;
  readonly className?: string;
}) {
  const t = useT();
  const lines = (
    <>
      <Reply
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
      <span className="flex min-w-0 flex-1 flex-col text-left leading-normal">
        {quoted.state === "shown" ? (
          <>
            <span className="truncate text-xs font-semibold text-foreground">
              {onOpen === undefined ? null : (
                <span className="sr-only">{t("chat.reply.answers")} </span>
              )}
              <bdi>
                <PlainText
                  text={
                    quoted.name === null
                      ? t(to ? "chat.reply.toYou" : "chat.reply.you")
                      : to
                        ? t("chat.reply.to", { name: quoted.name })
                        : quoted.name
                  }
                  strict
                />
              </bdi>
            </span>
            <span className="truncate text-xs font-normal text-muted-foreground">
              <PlainText text={quoted.text} strict />
            </span>
          </>
        ) : (
          // As tall as the two lines, so nothing moves once they are there.
          <span
            className="
              flex quote-lines items-center text-xs font-normal
              text-muted-foreground
            "
          >
            {t(quoted.state === "gone" ? "chat.reply.gone" : "common.loading")}
          </span>
        )}
      </span>
    </>
  );
  const box = `
    flex w-full min-w-0 items-center gap-3 rounded-lg bg-foreground/6 px-3
    py-1
  `;
  if (onRemove !== undefined) {
    return (
      <div data-slot="reply-quote" className={cn(box, "pr-1", className)}>
        {lines}
        <Button
          variant="ghost"
          size="icon"
          className="pointer-coarse:-my-1"
          aria-label={t("chat.reply.cancel")}
          // The field keeps the focus, and with it the on-screen keyboard.
          onMouseDown={(event) => {
            event.preventDefault();
          }}
          onClick={onRemove}
        >
          <X aria-hidden="true" className="size-4 text-foreground" />
        </Button>
      </div>
    );
  }
  return onOpen === undefined || quoted.state === "gone" ? (
    <div data-slot="reply-quote" className={cn(box, className)}>
      {lines}
    </div>
  ) : (
    <Button
      variant="ghost"
      data-slot="reply-quote"
      onClick={onOpen}
      className={cn(
        box,
        `
          hover:bg-foreground/10
          active:bg-foreground/10
        `,
        className,
      )}
    >
      {lines}
    </Button>
  );
}
