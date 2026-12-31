import { useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import { t } from "../../i18n";
import type { ChatTree, Engine, TreeChange } from "../connection";
import { invalid } from "../connection/http";
import { shownTitle } from "../labels";
import { useWide } from "../shell/useWide";
import {
  Button,
  cn,
  CreationDialogContent,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
} from "../../ui";
import { changeProblem, titleProblem } from "./TreeDialogModel";

/**
 * Which tree dialog is open: a new folder, or renaming one chat or folder.
 * Chats move by dragging or by cut and paste, never in a dialog.
 */
export type TreeDialog =
  | { readonly op: "folder" }
  | {
      readonly op: "rename";
      readonly kind: "chat" | "folder";
      readonly id: number;
    };

type Done = (id: number) => void;

/**
 * Sends one tree change at a time. The dialog stays open, with its fields,
 * until the engine applied the change; a failure is announced and the
 * fields stay as they were. A dialog closed meanwhile ignores the outcome.
 */
function useChange(engine: Pick<Engine, "changeTree">) {
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState<
    "unsupported" | { readonly error: unknown } | null
  >(null);
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);
  const send = (change: TreeChange, done: Done) => {
    if (engine.changeTree === undefined) {
      setFailed("unsupported");
      return;
    }
    setPending(true);
    setFailed(null);
    void engine.changeTree(change).then(
      (id) => {
        if (open.current) done(id);
      },
      (error: unknown) => {
        if (!open.current) return;
        setPending(false);
        setFailed({ error });
      },
    );
  };
  const failure =
    failed === null
      ? null
      : failed === "unsupported"
        ? t("roster.change.unsupported")
        : changeProblem(failed.error);
  return { pending, failure, send };
}

function TitleField({
  label,
  value,
  creation,
  problem,
  onChange,
}: {
  readonly label: string;
  readonly value: string;
  readonly creation?: boolean;
  readonly problem: string | null;
  readonly onChange: (value: string) => void;
}) {
  const fieldId = useId();
  const problemId = useId();
  return (
    <div className="flex flex-col gap-2">
      <label
        htmlFor={fieldId}
        className={cn(
          "text-sm font-medium text-foreground",
          creation && "max-lg:text-base",
        )}
      >
        {label}
      </label>
      <Input
        id={fieldId}
        className={cn(creation && "max-lg:text-lg")}
        value={value}
        autoComplete="off"
        aria-invalid={problem === null ? undefined : true}
        aria-describedby={problem === null ? undefined : problemId}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
      {problem === null ? null : (
        <p id={problemId} className="text-xs text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}

/** The failure of the latest attempt, the Cancel button, and the submit. */
function Footer({
  failure,
  pending,
  creation,
  submit,
}: {
  readonly failure: string | null;
  readonly pending: boolean;
  readonly creation?: boolean;
  readonly submit: string;
}) {
  return (
    <>
      {failure === null ? null : (
        <p
          role="alert"
          className={cn(
            "text-sm text-destructive",
            creation && "max-lg:wrap-anywhere",
          )}
        >
          {failure}
        </p>
      )}
      <DialogFooter
        className={cn(
          creation && "max-lg:grid max-lg:grid-cols-2",
          creation && "max-lg:*:text-base",
        )}
      >
        <DialogClose asChild>
          <Button variant="secondary" disabled={creation && pending}>
            {t("roster.dialog.cancel")}
          </Button>
        </DialogClose>
        <Button
          type="submit"
          disabled={pending}
          aria-busy={pending || undefined}
        >
          {submit}
        </Button>
      </DialogFooter>
    </>
  );
}

/** Shown when nothing can be done about the item a dialog is about. */
function Gone({
  title,
  text,
}: {
  readonly title: string;
  readonly text: string;
}) {
  return (
    <DialogContent>
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription>{text}</DialogDescription>
      </DialogHeader>
      <DialogFooter>
        <DialogClose asChild>
          <Button variant="secondary">{t("roster.dialog.close")}</Button>
        </DialogClose>
      </DialogFooter>
    </DialogContent>
  );
}

/** A new, empty folder. */
function FolderForm({
  engine,
  onClose,
}: {
  readonly engine: Pick<Engine, "changeTree">;
  readonly onClose: () => void;
}) {
  const wide = useWide();
  const [title, setTitle] = useState("");
  /** The title last submitted, until it is changed. */
  const [tried, setTried] = useState<string | null>(null);
  const { pending, failure, send } = useChange(engine);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = title.trim();
    setTried(trimmed);
    if (titleProblem(trimmed) === null)
      send({ op: "folder", title: trimmed }, onClose);
  };

  return (
    <CreationDialogContent
      wide={wide}
      onDismiss={onClose}
      aria-describedby={undefined}
      aria-busy={pending || undefined}
    >
      <DialogHeader>
        <DialogTitle className="max-lg:text-xl">
          {t("roster.folder.new")}
        </DialogTitle>
      </DialogHeader>
      <form
        noValidate
        onSubmit={submit}
        className="
          flex flex-col gap-5
          max-lg:gap-4
        "
      >
        <TitleField
          creation
          label={t("roster.dialog.nameFolder")}
          value={title}
          problem={tried === null ? null : titleProblem(tried)}
          onChange={(next) => {
            setTitle(next);
            setTried(null);
          }}
        />
        <Footer
          creation
          failure={failure}
          pending={pending}
          submit={t("roster.dialog.createFolder")}
        />
      </form>
    </CreationDialogContent>
  );
}

function renameTitle(kind: "chat" | "folder"): string {
  return t(
    kind === "chat" ? "roster.dialog.renameChat" : "roster.dialog.renameFolder",
  );
}

/** A new title for one chat or folder. */
function RenameForm({
  engine,
  kind,
  id,
  current,
  onDone,
}: {
  readonly engine: Pick<Engine, "changeTree">;
  readonly kind: "chat" | "folder";
  readonly id: number;
  readonly current: string;
  readonly onDone: Done;
}) {
  const [title, setTitle] = useState(current);
  /** The title last submitted, until it is changed. */
  const [tried, setTried] = useState<string | null>(null);
  const { pending, failure, send } = useChange(engine);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = title.trim();
    setTried(trimmed);
    if (titleProblem(trimmed) !== null) return;
    if (trimmed === current) {
      onDone(id);
      return;
    }
    send({ op: "rename", kind, id, title: trimmed }, onDone);
  };

  return (
    <DialogContent aria-describedby={undefined}>
      <DialogHeader>
        <DialogTitle>{renameTitle(kind)}</DialogTitle>
      </DialogHeader>
      <form noValidate onSubmit={submit} className="flex flex-col gap-5">
        <TitleField
          label={t(
            kind === "chat"
              ? "roster.dialog.nameChat"
              : "roster.dialog.nameFolder",
          )}
          value={title}
          problem={tried === null ? null : titleProblem(tried)}
          onChange={(next) => {
            setTitle(next);
            setTried(null);
          }}
        />
        <Footer
          failure={failure}
          pending={pending}
          submit={t("roster.dialog.rename")}
        />
      </form>
    </DialogContent>
  );
}

function RenameDialog({
  dialog,
  engine,
  tree,
  shared,
  onClose,
}: {
  readonly dialog: Extract<TreeDialog, { op: "rename" }>;
  readonly engine: Pick<Engine, "changeTree">;
  readonly tree: ChatTree;
  readonly shared?: SharedRename | undefined;
  readonly onClose: () => void;
}) {
  const stored =
    dialog.kind === "chat"
      ? tree.chats.find((chat) => chat.id === dialog.id)?.title
      : tree.folders.find((folder) => folder.id === dialog.id)?.title;
  if (stored === undefined)
    return (
      <Gone
        title={renameTitle(dialog.kind)}
        text={t(
          dialog.kind === "chat"
            ? "roster.dialog.goneChat"
            : "roster.dialog.goneFolder",
        )}
      />
    );
  if (shared !== undefined && shared.blocked !== null)
    return <Gone title={renameTitle(dialog.kind)} text={shared.blocked} />;
  return (
    <RenameForm
      engine={
        shared === undefined
          ? engine
          : {
              changeTree: async (change) => {
                if (change.op !== "rename") throw invalid();
                await shared.rename(change.title);
                return change.id;
              },
            }
      }
      kind={dialog.kind}
      id={dialog.id}
      current={dialog.kind === "chat" ? shownTitle(stored) : stored}
      onDone={onClose}
    />
  );
}

/** A friend or group chat has its name from the people in it, not the tree. */
export interface SharedRename {
  /** Why it cannot be renamed now; null when it can. */
  readonly blocked: string | null;
  readonly rename: (title: string) => Promise<void>;
}

/**
 * The open tree dialog; mount it only while one is open. Every change goes
 * to the engine, and the tree shows it once the engine reloaded it; success
 * closes the dialog.
 */
export function TreeDialogs(props: {
  readonly dialog: TreeDialog;
  readonly engine: Pick<Engine, "changeTree">;
  readonly tree: ChatTree;
  /** Of the chat to rename, where that is one with friends. */
  readonly shared?: SharedRename | undefined;
  readonly onClose: () => void;
}) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
    >
      {props.dialog.op === "folder" ? (
        <FolderForm engine={props.engine} onClose={props.onClose} />
      ) : (
        <RenameDialog {...props} dialog={props.dialog} />
      )}
    </Dialog>
  );
}
