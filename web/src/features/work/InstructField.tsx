import { useRef, useState } from "react";

import { useT } from "../../i18n";
import { Textarea } from "../../ui";
import { SendButton } from "../chat/MessageField";
import { useSendOnEnter } from "../settings/useSendOnEnter";
import { act } from "./api";
import type { Acting } from "./useAct";
import { useWorkHere } from "./useWork";
import { bytesOf, isOver, type Work } from "./work";

/** The engine takes no longer instruction, in bytes of UTF-8. */
const MAX_BYTES = 8192;

/** Tells a session more, while it is at work or right after it is done. */
export function InstructField({
  work,
  acting: { busy, run },
}: {
  readonly work: Work;
  readonly acting: Acting;
}) {
  const t = useT();
  const { store, online } = useWorkHere();
  const input = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState("");
  const tooLong = bytesOf(text.trim()) > MAX_BYTES;
  const disabled = !online || busy !== null || text.trim() === "" || tooLong;
  const send = () => {
    if (disabled) return;
    run(
      "instruct",
      () => act.instruct(store.key, work.id, text.trim()),
      () => {
        setText("");
        input.current?.focus({ preventScroll: true });
      },
    );
  };
  const keys = useSendOnEnter(send);
  const label = t(isOver(work.state) ? "work.goOn" : "work.instruct");
  return (
    <form
      className="flex min-w-0 flex-1 flex-col gap-1"
      onSubmit={(event) => {
        event.preventDefault();
        send();
      }}
    >
      {/* As the chat's own field, which toasts stand over, but not that one. */}
      <div
        className="
          flex items-end gap-1 rounded-2xl bg-input p-1 pl-2 composer-focus
          has-aria-invalid:inset-ring-2 has-aria-invalid:inset-ring-destructive
        "
      >
        <Textarea
          ref={input}
          value={text}
          aria-label={label}
          aria-invalid={tooLong || undefined}
          placeholder={label}
          readOnly={busy === "instruct"}
          onChange={(event) => {
            setText(event.currentTarget.value);
          }}
          {...keys}
          className="
            composer-field w-full composer-placeholder bg-transparent px-1
            focus-visible:outline-none
            aria-invalid:inset-ring-transparent
            max-lg:text-lg
          "
        />
        <SendButton
          label={t("work.send")}
          shows={busy === "instruct" ? "sending" : "send"}
          disabled={disabled}
        />
      </div>
      {tooLong ? (
        <p role="alert" className="px-3 text-xs text-destructive">
          {t("work.tooLong")}
        </p>
      ) : null}
    </form>
  );
}
