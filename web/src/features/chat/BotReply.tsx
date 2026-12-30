import { FileText, LoaderCircle } from "lucide-react";
import { useEffect, useEffectEvent, useState } from "react";

import { useT } from "../../i18n";
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  useDialogLeaving,
} from "../../ui";
import type { Engine } from "../connection";
import { readBotReply, type BotWait } from "./botWaits";
import { Markdown } from "./Markdown";

interface Props {
  readonly engine: Pick<Engine, "key" | "log" | "botReply">;
  readonly sessionId: bigint;
  readonly wait: BotWait;
}

/** Reads a reported bot reply without asking either bot to send it again. */
export function BotReply({ engine, sessionId, wait }: Props) {
  return (
    <Reader
      key={[engine.log ?? 0, sessionId, wait.job_id, wait.report_turn].join(
        ":",
      )}
      engine={engine}
      sessionId={sessionId}
      wait={wait}
    />
  );
}

function Reader({ engine, sessionId, wait }: Props) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [paired, setPaired] = useState(engine.key);
  if (paired !== engine.key) {
    setPaired(engine.key);
    setOpen(false);
  }
  const targetName = wait.target_bot_name?.trim();
  const sourceName = wait.source_bot_name?.trim();
  const name =
    targetName === undefined || targetName === ""
      ? t("chat.bot.unknown")
      : targetName;
  const source =
    sourceName === undefined || sourceName === ""
      ? t("chat.bot.unknown")
      : sourceName;

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button
          data-slot="bot-reply-action"
          variant="ghost"
          size="sm"
          className="
            max-w-full justify-start gap-2 px-2 py-1 text-left font-normal
            whitespace-normal
          "
        >
          <FileText aria-hidden="true" className="size-4 shrink-0" />
          <span className="min-w-0 wrap-anywhere">
            {t("chat.botReply.open", { name })}
          </span>
        </Button>
      </DialogTrigger>
      <DialogContent
        className="max-h-4/5 node-dialog-width overflow-hidden"
        onOpenAutoFocus={(event) => {
          if (event.currentTarget instanceof HTMLElement) {
            event.preventDefault();
            event.currentTarget.focus({ preventScroll: true });
          }
        }}
      >
        <DialogHeader>
          <DialogTitle className="text-base">
            {t("chat.botReply.title", { name })}
          </DialogTitle>
          <DialogDescription className="text-xs">
            {t("chat.botReply.truncated", { name: source })}
          </DialogDescription>
        </DialogHeader>
        <ReplyBody engine={engine} sessionId={sessionId} wait={wait} />
      </DialogContent>
    </Dialog>
  );
}

/** Mounted by the dialog only while reading, including its brief exit. */
function ReplyBody({ engine, sessionId, wait }: Props) {
  const t = useT();
  const leaving = useDialogLeaving();
  const [attempt, setAttempt] = useState(0);
  // Undefined while loading, null if the read failed; an empty reply is valid.
  const [text, setText] = useState<string | null | undefined>();
  const read = useEffectEvent((signal: AbortSignal) =>
    readBotReply(engine, sessionId, wait, signal),
  );

  useEffect(() => {
    if (leaving) return;
    const controller = new AbortController();
    void read(controller.signal).then(
      (reply) => {
        if (!controller.signal.aborted) setText(reply);
      },
      () => {
        if (!controller.signal.aborted) setText(null);
      },
    );
    return () => {
      controller.abort();
    };
  }, [leaving, attempt]);

  return (
    <div
      data-slot="bot-reply-scroll"
      tabIndex={0}
      className="
        flex min-h-0 flex-col gap-3 overflow-y-auto overscroll-contain pr-1
        text-sm leading-normal wrap-anywhere
        focus-visible:outline-2 focus-visible:outline-offset-2
        focus-visible:outline-ring
        lg:text-xs
      "
    >
      {text === undefined ? (
        <p
          role="status"
          className="flex items-center gap-2 text-muted-foreground"
        >
          <LoaderCircle aria-hidden="true" className="size-4 sign-in-spinner" />
          {t("chat.botReply.loading")}
        </p>
      ) : text === null ? (
        <div className="flex flex-col items-start gap-3">
          <p role="alert">{t("chat.botReply.failed")}</p>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setText(undefined);
              setAttempt((previous) => previous + 1);
            }}
          >
            {t("chat.retry")}
          </Button>
        </div>
      ) : (
        <Markdown text={text} />
      )}
    </div>
  );
}
