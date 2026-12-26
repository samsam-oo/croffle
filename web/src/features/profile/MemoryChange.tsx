import { Pencil } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Textarea,
} from "../../ui";
import { PlainText } from "../chat/PlainText";
import { RequestError } from "../connection/http";
import { Problem } from "../settings/Problem";
import { editDoc, forgetDoc, profileProblem, readDoc, type Doc } from "./api";

interface Props {
  readonly engineKey: string;
  readonly botId: number;
  readonly doc: Doc;
  /** Forget returns no document; a save or explicit reload replaces it. */
  readonly onDone: (next: Doc | null) => void;
}

function Scope({ doc, edit }: { readonly doc: Doc; readonly edit: boolean }) {
  if (doc.role === "user") {
    return edit
      ? "Changes to About you apply to all bots on your account."
      : "This clears About you for all bots on your account, not just this bot. It doesn’t change your name or photo in People.";
  }
  if (doc.role === "memory") {
    return edit
      ? "This changes only this bot’s core memory."
      : "This clears this bot’s core memory. Its other documents and your shared profile stay unchanged.";
  }
  return edit ? (
    <>
      Only the body of{" "}
      <bdi>
        <PlainText text={doc.title} />
      </bdi>{" "}
      will change. The title, summary and links stay the same.
    </>
  ) : (
    <>
      This archives{" "}
      <bdi>
        <PlainText text={doc.title} />
      </bdi>{" "}
      and removes it from this bot’s active memories. It doesn’t erase copies in
      other documents.
    </>
  );
}

function ChangeDialog({
  engineKey,
  botId,
  doc,
  edit,
  onDone,
}: Props & { readonly edit: boolean }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [conflict, setConflict] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const limit = doc.role === null ? 65_536 : 8192;
  const confirm =
    doc.role === "user"
      ? "Clear shared profile"
      : doc.role === "memory"
        ? "Clear memory"
        : "Archive document";
  function submit() {
    if (edit && !conflict) {
      if (doc.role !== null && !draft.trim()) {
        setError("To clear this memory, cancel and choose Forget.");
        return;
      }
      if (
        draft.length * 3 > limit &&
        new TextEncoder().encode(draft).length > limit
      ) {
        setError(
          `Shorten the text to ${limit.toLocaleString()} bytes or less.`,
        );
        return;
      }
    }
    setBusy(true);
    setError(null);
    // Never replay a write against a version the person hasn't reviewed.
    const request = conflict
      ? readDoc(engineKey, botId, doc.id)
      : edit
        ? editDoc(engineKey, botId, doc.id, doc.version, draft)
        : forgetDoc(engineKey, botId, doc.id, doc.version).then(() => null);
    request.then(
      (next) => {
        if (!mounted.current) return;
        setBusy(false);
        setOpen(false);
        setDraft("");
        onDone(next);
      },
      (reason: unknown) => {
        if (!mounted.current) return;
        setBusy(false);
        if (reason instanceof RequestError && reason.status === 409) {
          setConflict(true);
          setError(
            "This memory changed. Review the latest version before trying again.",
          );
        } else {
          setError(profileProblem(reason));
        }
      },
    );
  }

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (busy) return;
        setOpen(next);
        setConflict(false);
        setError(null);
        setDraft(next && edit ? doc.content : "");
      }}
    >
      <DialogTrigger asChild>
        {edit ? (
          <Button size="sm" variant="outline">
            <Pencil aria-hidden="true" className="size-4" /> Edit
          </Button>
        ) : (
          <Button size="sm" variant="ghost" className="text-destructive">
            Forget
          </Button>
        )}
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{edit ? "Edit memory" : `${confirm}?`}</DialogTitle>
          <DialogDescription className="wrap-anywhere">
            <Scope doc={doc} edit={edit} />
          </DialogDescription>
        </DialogHeader>
        {edit ? (
          <label className="flex flex-col gap-2 text-sm font-medium">
            Memory content
            <Textarea
              value={draft}
              rows={6}
              className="composer-field-large font-normal"
              maxLength={limit + 1}
              autoComplete="off"
              readOnly={busy || conflict}
              onChange={(event) => {
                setDraft(event.currentTarget.value);
                setError(null);
              }}
            />
          </label>
        ) : (
          <p className="text-sm">
            Version history and source conversations remain. Bots may learn this
            information again.
          </p>
        )}
        <Problem>{error}</Problem>
        {conflict && edit && (
          <p className="text-sm text-muted-foreground">
            Reloading discards your draft. Copy any changes you want to keep
            first.
          </p>
        )}
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary" disabled={busy}>
              Cancel
            </Button>
          </DialogClose>
          <Button
            variant={edit || conflict ? "default" : "destructive"}
            disabled={busy || (edit && !conflict && draft === doc.content)}
            aria-busy={busy}
            onClick={submit}
          >
            {conflict ? "Reload latest" : edit ? "Save changes" : confirm}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function MemoryChange(props: Props) {
  return (
    <>
      <ChangeDialog {...props} edit />
      {(props.doc.role === null || props.doc.content !== "") && (
        <ChangeDialog {...props} edit={false} />
      )}
    </>
  );
}
