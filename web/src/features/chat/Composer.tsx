import { ArrowUp, CircleHelp, Square } from "lucide-react";
import { useId, useState, type KeyboardEvent, type SubmitEvent } from "react";

import type { Bot, Engine } from "../connection";
import { Button, cn, Textarea } from "../../ui";
import { CommandHelp } from "./CommandHelp";
import { byteLength, MAX_MESSAGE_BYTES } from "./text";

/** Why sending is not possible right now, or null when it is. */
function blocker(status: Engine["status"], replying: boolean): string | null {
  switch (status) {
    case "online":
      return replying ? "Wait for the reply to finish before sending." : null;
    case "connecting":
    case "pairing":
      return "Connecting to the engine…";
    case "offline":
      return "Offline. You can send once the engine reconnects.";
    case "unpaired":
      return "Pair this device to send messages.";
  }
}

/**
 * Message field and send button. Enter sends and Shift+Enter adds a line.
 * The draft is kept until the engine accepts the message, and belongs to
 * one session. While an AI turn is open, a Stop button replaces Send.
 */
export function Composer({
  engine,
  bot,
  replying,
  turn,
}: {
  readonly engine: Engine;
  readonly bot: Bot;
  /** A reply is on its way; sending waits for it. */
  readonly replying: boolean;
  /** The open AI turn that Stop ends, or 0 when there is none to stop. */
  readonly turn: bigint;
}) {
  const hintId = useId();
  const helpId = useId();
  const [draft, setDraft] = useState(() => ({
    sessionId: bot.sessionId,
    // Design preview only: the first bot starts with a multi-line draft.
    text:
      import.meta.env.DEV &&
      window.location.hash === "#design-preview-app" &&
      bot.sessionId === 1n
        ? "Keep the last two versions.\nSummarize the backup for us.\nLeave the originals in place."
        : "",
  }));
  const [failed, setFailed] = useState(false);
  const [helpOpen, setHelpOpen] = useState(false);
  // The turn a stop was requested for; Stop stays disabled until it ends.
  const [stopping, setStopping] = useState(0n);

  const text = draft.sessionId === bot.sessionId ? draft.text : "";
  const bytes = byteLength(text);
  const tooLong = bytes > MAX_MESSAGE_BYTES;
  // The engine rejects NUL characters; say so instead of a vague failure.
  const hasNul = text.includes("\0");
  const invalid = tooLong || hasNul;
  const blocked = blocker(engine.status, replying);
  const canSend = blocked === null && !invalid && text.trim() !== "";
  const hint = tooLong
    ? `Too long: ${bytes.toString()} of ${MAX_MESSAGE_BYTES.toString()} bytes.`
    : hasNul
      ? "Remove the NUL character (U+0000) to send."
      : failed
        ? "Not sent. Check the connection and try again."
        : (blocked ?? "Enter to send, Shift+Enter for a new line.");

  const send = () => {
    if (!canSend) {
      return;
    }
    const accepted = engine.send(bot.sessionId, text);
    setFailed(!accepted);
    if (accepted) {
      setDraft({ sessionId: bot.sessionId, text: "" });
    }
  };
  const stop = () => {
    setStopping(turn);
    void engine.cancel(bot.sessionId, turn).then((accepted) => {
      if (!accepted) {
        setStopping(0n);
      }
    });
  };
  const onSubmit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    send();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (
      event.key === "Enter" &&
      !event.shiftKey &&
      !event.nativeEvent.isComposing
    ) {
      event.preventDefault();
      send();
    }
  };

  return (
    <form
      aria-label={`Message ${bot.name}`}
      onSubmit={onSubmit}
      className="mx-auto flex min-h-0 w-full thread-width flex-col gap-2"
    >
      {helpOpen ? (
        <div
          id={helpId}
          className="min-h-0 overflow-y-auto rounded-2xl bg-surface p-4"
        >
          <CommandHelp botName={bot.name} />
        </div>
      ) : null}
      <div
        className="
          flex shrink-0 items-end gap-2 rounded-2xl bg-input p-2
          focus-within:outline-2 focus-within:outline-offset-2
          focus-within:outline-ring
        "
      >
        <Textarea
          className="
            bg-transparent px-2 text-lg
            focus-visible:outline-none
          "
          aria-label="Message"
          aria-describedby={hintId}
          aria-invalid={invalid}
          placeholder={`Message ${bot.name}, or /run a command`}
          rows={1}
          maxLength={MAX_MESSAGE_BYTES}
          value={text}
          onChange={(event) => {
            setDraft({
              sessionId: bot.sessionId,
              text: event.currentTarget.value,
            });
            setFailed(false);
          }}
          onKeyDown={onKeyDown}
        />
        {turn > 0n ? (
          <Button
            variant="outline"
            aria-label="Stop the reply"
            disabled={stopping === turn || engine.status !== "online"}
            onClick={stop}
          >
            <Square aria-hidden="true" className="size-4" />
            {stopping === turn ? "Stopping…" : "Stop"}
          </Button>
        ) : (
          <Button
            type="submit"
            size="icon"
            aria-label="Send message"
            disabled={!canSend}
          >
            <ArrowUp aria-hidden="true" className="size-4" />
          </Button>
        )}
      </div>
      <div className="flex shrink-0 items-center justify-end gap-2 px-3">
        <p
          id={hintId}
          className={cn(
            "mr-auto text-xs",
            !invalid && !failed && blocked === null && "pointer-coarse:sr-only",
            invalid || failed ? "text-destructive" : "text-muted-foreground",
          )}
        >
          {hint}
        </p>
        <Button
          variant="ghost"
          size="sm"
          aria-expanded={helpOpen}
          aria-controls={helpOpen ? helpId : undefined}
          onClick={() => {
            setHelpOpen((open) => !open);
          }}
        >
          <CircleHelp aria-hidden="true" className="size-4" />
          Command help
        </Button>
      </div>
    </form>
  );
}
