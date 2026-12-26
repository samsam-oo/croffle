import { useRef, useState, type ReactNode } from "react";

import { Button, composes, Textarea } from "../../ui";
import { Caution, ExactText } from "../chat/ApprovalFrame";
import { bytes } from "./types";

/** A private brief is never a public message. Remount on a change of sender or destination. */
export function MessageField({
  busy,
  chatComposer,
  label,
  confirmation,
  send,
}: {
  readonly busy: boolean;
  readonly chatComposer?: boolean;
  readonly label: string;
  readonly confirmation?: ReactNode;
  readonly send: (text: string) => Promise<unknown>;
}) {
  const [text, setText] = useState("");
  const [review, setReview] = useState(false);
  const [sending, setSending] = useState(false);
  const compositionEnd = useRef(Number.NEGATIVE_INFINITY);
  const long = bytes(text) > 4096;
  const locked = busy || sending;
  const disabled = locked || long || text.trim() === "";

  async function submit() {
    if (disabled) return;
    if (confirmation !== undefined && !review) {
      setReview(true);
      return;
    }
    setSending(true);
    try {
      await send(text);
      setText("");
      setReview(false);
    } catch {
      // The shell reports failures. Keep the draft for editing or retry.
      setReview(false);
    } finally {
      setSending(false);
    }
  }

  if (review) {
    return (
      <div className="flex min-w-0 flex-col gap-2 rounded-xl bg-surface p-3">
        {confirmation}
        <p className="text-sm font-medium">Private brief</p>
        <ExactText>{text}</ExactText>
        <Caution>
          Your bot and its AI provider get the brief. The bot posts its question
          without another review and could reveal private details.
        </Caution>
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            variant="ghost"
            disabled={locked}
            onClick={() => {
              setReview(false);
            }}
          >
            Edit brief
          </Button>
          <Button
            disabled={disabled}
            onClick={() => {
              void submit();
            }}
          >
            {sending ? "Asking…" : "Confirm and ask"}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <>
      <div className="flex items-end gap-2">
        <Textarea
          data-chat-composer={chatComposer ? "" : undefined}
          autoComplete="off"
          // A truncated paste must still exceed the byte limit, not send a prefix.
          maxLength={4097}
          aria-label={label}
          placeholder={label}
          aria-invalid={long}
          value={text}
          readOnly={locked}
          enterKeyHint={confirmation === undefined ? "send" : "next"}
          onChange={(event) => {
            setText(event.currentTarget.value);
          }}
          onCompositionEnd={(event) => {
            compositionEnd.current = event.timeStamp;
          }}
          onKeyDown={(event) => {
            if (
              event.key === "Enter" &&
              !event.shiftKey &&
              !composes(event.nativeEvent)
            ) {
              event.preventDefault();
              // Safari can finish composition just before its confirming Enter.
              if (
                !event.repeat &&
                event.timeStamp - compositionEnd.current > 100
              )
                void submit();
            }
          }}
        />
        <Button
          disabled={disabled}
          onMouseDown={(event) => {
            event.preventDefault();
          }}
          onClick={() => {
            void submit();
          }}
        >
          {sending
            ? "Sending…"
            : confirmation === undefined
              ? "Send"
              : "Review"}
        </Button>
      </div>
      {long ? (
        <p role="alert" className="text-sm text-destructive">
          Shorten this to 4,096 bytes or less.
        </p>
      ) : null}
    </>
  );
}
