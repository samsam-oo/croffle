import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { t } from "../../i18n";
import { Button } from "../../ui";
import { ExactText } from "../chat/ApprovalFrame";
import { FieldHint, FieldInput, FormattingButton } from "../chat/MessageField";
import { useMessageField } from "../chat/useMessageField";
import { bytes, MAX_POST_BYTES } from "./types";

/**
 * A private brief for a bot of one's own, never a public message or a room's
 * draft: it is reviewed character by character, then confirmed. Remount on a
 * change of sender or destination.
 */
export function BriefField({
  busy,
  describedBy,
  confirmation,
  autoFocus = false,
  send,
}: {
  readonly busy: boolean;
  readonly describedBy?: string | undefined;
  /** Who asks whom, and who sees it. */
  readonly confirmation: ReactNode;
  readonly autoFocus?: boolean;
  readonly send: (text: string) => Promise<unknown>;
}) {
  const [text, setText] = useState("");
  const [step, setStep] = useState<"writing" | "review" | "editing">("writing");
  const [sending, setSending] = useState(false);
  const panel = useRef<HTMLDivElement>(null);
  const hintId = useId();
  const review = step === "review";
  useLayoutEffect(() => {
    if (review) panel.current?.focus();
  }, [review]);
  const long = bytes(text) > MAX_POST_BYTES;
  const locked = busy || sending;
  const disabled = locked || long || text.trim() === "";
  const next = () => {
    if (!disabled) setStep("review");
  };
  const field = useMessageField<never>({
    chat: "brief",
    text,
    onText: setText,
    busy: locked,
    suggest: () => null,
    follows: () => false,
    complete: () => ({ text, caret: text.length }),
    nameOf: String,
    onEnter: next,
  });

  async function confirm() {
    if (disabled) return;
    setSending(true);
    try {
      await send(text);
      setText("");
    } catch {
      // The shell reports failures. Keep the draft for editing or retry.
    } finally {
      setSending(false);
      setStep("writing");
    }
  }

  if (review) {
    return (
      <div
        ref={panel}
        tabIndex={-1}
        role="group"
        aria-label={t("people.brief.reviewing")}
        className="
          flex w-full min-w-0 flex-col gap-2 rounded-xl bg-surface p-3
          focus-visible:outline-2 focus-visible:outline-ring
        "
      >
        {confirmation}
        <p className="text-sm font-medium">{t("people.brief")}</p>
        <ExactText>{text}</ExactText>
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            variant="ghost"
            disabled={locked}
            onClick={() => {
              setStep("editing");
            }}
          >
            {t("people.brief.edit")}
          </Button>
          <Button
            disabled={disabled}
            onClick={() => {
              void confirm();
            }}
          >
            {t(sending ? "people.brief.asking" : "people.brief.confirm")}
          </Button>
        </div>
      </div>
    );
  }

  return (
    <form
      aria-label={t("people.brief")}
      onSubmit={(event) => {
        event.preventDefault();
        field.settle();
        next();
      }}
      className="flex w-full min-w-0 flex-wrap items-end gap-1"
    >
      <FieldInput
        field={field}
        text={text}
        aria-label={t("people.brief")}
        aria-describedby={
          describedBy === undefined ? hintId : `${describedBy} ${hintId}`
        }
        aria-invalid={long}
        placeholder={t("people.brief")}
        autoComplete="off"
        autoFocus={autoFocus || step === "editing"}
        // A truncated paste must still exceed the byte limit, not send a prefix.
        maxLength={MAX_POST_BYTES + 1}
        enterKeyHint="next"
        // Level with the button, which is taller than one line of text.
        className="lg:pointer-fine:mb-1"
      />
      <FormattingButton field={field} />
      <Button
        type="submit"
        disabled={disabled}
        onMouseDown={(event) => {
          event.preventDefault();
        }}
      >
        {t("people.brief.review")}
      </Button>
      <FieldHint
        id={hintId}
        tone={long ? "problem" : "quiet"}
        alert={long}
        inline
      >
        {t(long ? "people.tooLong" : "people.brief.hint")}
      </FieldHint>
    </form>
  );
}
