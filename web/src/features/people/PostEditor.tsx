import { Pencil, X } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";

import { t, useLocale } from "../../i18n";
import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../../ui";
import {
  FieldBox,
  FieldHint,
  FieldInput,
  FieldOverlay,
  FormattingButton,
  SendButton,
} from "../chat/MessageField";
import { useEscape } from "../chat/useEscape";
import { useMessageField } from "../chat/useMessageField";
import { useOpener } from "./Reactions";
import { bytes, MAX_POST_BYTES, type Message } from "./types";

/**
 * A post of the user being edited, in place of the message field, whose draft
 * waits meanwhile. Looks and works like editing a message to a bot on a phone
 * (MessageEditor), but asks nobody anew. Mount it anew for another post.
 */
export function PostEditor({
  post,
  busy,
  onCancel,
  onSave,
}: {
  readonly post: Message;
  readonly busy: boolean;
  readonly onCancel: () => void;
  /** Rejects when it was not saved; the shell says why. */
  readonly onSave: (text: string) => Promise<unknown>;
}) {
  useLocale();
  const titleId = useId();
  const hintId = useId();
  const form = useRef<HTMLFormElement>(null);
  const [text, setText] = useState(post.text);
  const [saving, setSaving] = useState(false);
  const locked = busy || saving;
  const long = bytes(text) > MAX_POST_BYTES;
  const blank = text.trim() === "";
  const disabled = locked || long || (blank && post.attached === undefined);
  const save = () => {
    if (disabled) return;
    if (text === post.text) {
      onCancel();
      return;
    }
    setSaving(true);
    onSave(blank ? "" : text).then(onCancel, () => {
      setSaving(false);
    });
  };
  const field = useMessageField<never>({
    chat: post.id,
    text,
    onText: setText,
    busy: locked,
    suggest: () => null,
    follows: () => false,
    complete: () => ({ text, caret: text.length }),
    nameOf: String,
    onEnter: save,
  });
  const { focus, input } = field;
  // It opens to be written in, from its end on.
  const opened = useRef(false);
  useLayoutEffect(() => {
    if (opened.current) return;
    opened.current = true;
    focus();
    const end = input.current?.value.length ?? 0;
    input.current?.setSelectionRange(end, end);
  });
  useEscape(!saving, form, (event) => {
    if (!field.keeps(event)) {
      event.preventDefault();
      onCancel();
    }
  });
  return (
    <form
      ref={form}
      data-slot="message-editor"
      aria-labelledby={titleId}
      aria-busy={saving}
      onSubmit={(event) => {
        event.preventDefault();
        field.settle();
        save();
      }}
      className="relative mx-auto w-full thread-width"
    >
      <div className="rounded-2xl message-editor">
        <FieldBox
          quote={
            <div className="flex items-center gap-2 pl-3">
              <Pencil
                aria-hidden="true"
                className="size-4 shrink-0 text-foreground"
              />
              <span
                id={titleId}
                className="min-w-0 flex-1 text-sm font-semibold text-foreground"
              >
                {t("chat.edit.title")}
              </span>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("chat.edit.cancelLabel")}
                disabled={saving}
                onMouseDown={(event) => {
                  event.preventDefault();
                }}
                onClick={onCancel}
                className="pointer-coarse:-my-1"
              >
                <X aria-hidden="true" className="size-4 text-foreground" />
              </Button>
            </div>
          }
        >
          <div className="flex items-end gap-1">
            <FieldInput
              field={field}
              text={text}
              mentions=""
              aria-label={t("chat.edit.field")}
              aria-describedby={hintId}
              aria-invalid={long}
              maxLength={MAX_POST_BYTES + 1}
            />
            <FormattingButton field={field} />
            <SendButton
              label={t("people.edit.save")}
              shows={saving ? "sending" : "send"}
              disabled={disabled}
            />
          </div>
        </FieldBox>
      </div>
      <FieldOverlay>
        <FieldHint id={hintId} tone={long ? "problem" : "quiet"} alert={long}>
          {t(long ? "people.tooLong" : "people.edit.hint")}
        </FieldHint>
      </FieldOverlay>
    </form>
  );
}

/** Asks before a post goes for everyone, and says what may stay. */
export function DeletePost({
  busy,
  onDelete,
  onClose,
}: {
  readonly busy: boolean;
  /** Rejects when it was not deleted; the shell says why. */
  readonly onDelete: () => Promise<unknown>;
  readonly onClose: () => void;
}) {
  useLocale();
  const restore = useOpener();
  const [deleting, setDeleting] = useState(false);
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !deleting) onClose();
      }}
    >
      <DialogContent onCloseAutoFocus={restore} closeDisabled={deleting}>
        <DialogHeader>
          <DialogTitle>{t("people.delete.title")}</DialogTitle>
          <DialogDescription>
            {t("people.delete.everyone")} {t("people.delete.copies")}
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary" disabled={deleting}>
              {t("chat.edit.cancel")}
            </Button>
          </DialogClose>
          <Button
            variant="destructive"
            disabled={busy || deleting}
            aria-busy={deleting || undefined}
            onClick={() => {
              setDeleting(true);
              onDelete().then(onClose, onClose);
            }}
          >
            {t("people.delete.confirm")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
