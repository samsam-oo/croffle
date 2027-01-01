import { Pencil } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  ConfirmDialog,
  Dialog,
  DialogBody,
  DialogCancel,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Textarea,
} from "../../ui";
import { RequestError } from "../connection/http";
import { Problem } from "../settings/Problem";
import {
  editDoc,
  exceedsBytes,
  forgetDoc,
  MAX_DOCUMENT_BYTES,
  MAX_USER_BYTES,
  profileProblem,
  readDoc,
  type Doc,
} from "./api";

interface Props {
  readonly engineKey: string;
  readonly botId: number;
  readonly doc: Doc;
  /** Forget returns no document; a save or explicit reload replaces it. */
  readonly onDone: (next: Doc | null) => void;
}

/** What forgetting does to a document, by its role. */
const FORGET = {
  user: {
    action: "profile.forget.user",
    title: "profile.forget.user.question",
  },
  memory: {
    action: "profile.forget.memory",
    title: "profile.forget.memory.question",
  },
  other: {
    action: "profile.forget.document",
    title: "profile.forget.document.question",
  },
} as const satisfies Readonly<Record<string, Record<string, PlainKey>>>;

function ChangeDialog({
  engineKey,
  botId,
  doc,
  edit,
  onDone,
}: Props & { readonly edit: boolean }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  /** The content it opened with. */
  const [opened, setOpened] = useState("");
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<PlainKey | "tooLong" | null>(null);
  const [conflict, setConflict] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const limit = doc.role === "user" ? MAX_USER_BYTES : MAX_DOCUMENT_BYTES;
  const forget =
    FORGET[doc.role === "user" || doc.role === "memory" ? doc.role : "other"];
  function submit() {
    if (edit && !conflict) {
      if (doc.role !== null && !draft.trim()) {
        setError("profile.change.empty");
        return;
      }
      if (exceedsBytes(draft, limit)) {
        setError("tooLong");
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
          setError("profile.change.conflict");
        } else {
          setError(profileProblem(reason));
        }
      },
    );
  }

  function change(next: boolean) {
    const content = next && edit ? doc.content : "";
    setOpen(next);
    setConflict(false);
    setError(null);
    setOpened(content);
    setDraft(content);
  }

  const problem =
    error === null
      ? null
      : error === "tooLong"
        ? t("profile.change.tooLong", { size: limit })
        : t(error);

  if (!edit) {
    return (
      <ConfirmDialog
        open={open}
        onOpenChange={change}
        trigger={
          <Button size="sm" variant="ghost" className="text-destructive">
            {t("profile.forget")}
          </Button>
        }
        title={t(forget.title)}
        problem={problem}
        confirm={t(conflict ? "profile.change.reload" : forget.action)}
        destructive={!conflict}
        busy={busy}
        onConfirm={submit}
      />
    );
  }

  return (
    <Dialog open={open} onOpenChange={change}>
      <DialogTrigger asChild>
        <Button size="sm" variant="outline">
          <Pencil aria-hidden="true" className="size-4" />{" "}
          {t("profile.change.edit")}
        </Button>
      </DialogTrigger>
      <DialogContent
        size="drawer"
        aria-describedby={undefined}
        aria-busy={busy || undefined}
        dirty={draft !== opened}
      >
        <DialogHeader>
          <DialogTitle>{t("profile.change.edit.title")}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <label className="flex flex-col gap-2 text-sm font-medium">
            {t("profile.change.content")}
            <Textarea
              value={draft}
              rows={6}
              className="max-h-max font-normal"
              autoComplete="off"
              readOnly={busy || conflict}
              onChange={(event) => {
                setDraft(event.currentTarget.value);
                setError(null);
              }}
            />
          </label>
          <Problem>{problem}</Problem>
          {conflict && (
            <p className="text-sm text-muted-foreground">
              {t("profile.change.reload.hint")}
            </p>
          )}
        </DialogBody>
        <DialogFooter>
          <DialogCancel disabled={busy} />
          <Button
            disabled={busy || (!conflict && draft === doc.content)}
            aria-busy={busy}
            onClick={submit}
          >
            {t(conflict ? "profile.change.reload" : "profile.save")}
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
