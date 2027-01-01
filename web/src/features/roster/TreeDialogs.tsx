import { Check, Folder, Folders } from "lucide-react";
import { useEffect, useId, useRef, useState, type SubmitEvent } from "react";

import { t } from "../../i18n";
import type { ChatTree, Engine, TreeChange } from "../connection";
import { invalid } from "../connection/http";
import { shownTitle } from "../labels";
import {
  Button,
  Dialog,
  DialogBody,
  DialogCancel,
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
 * Where a chat goes is asked by `MoveDialog`.
 */
export type TreeDialog =
  | { readonly op: "folder" }
  | {
      readonly op: "rename";
      readonly kind: "chat" | "folder";
      readonly id: number;
    };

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
  const send = (change: TreeChange, done: () => void) => {
    if (engine.changeTree === undefined) {
      setFailed("unsupported");
      return;
    }
    setPending(true);
    setFailed(null);
    void engine.changeTree(change).then(
      () => {
        if (open.current) done();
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

/** Shown when nothing can be done about the item a dialog is about. */
function Gone({
  title,
  text,
}: {
  readonly title: string;
  readonly text: string;
}) {
  return (
    <DialogContent size="confirm">
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
        <DialogDescription>{text}</DialogDescription>
      </DialogHeader>
      <DialogFooter>
        <DialogCancel>{t("roster.dialog.close")}</DialogCancel>
      </DialogFooter>
    </DialogContent>
  );
}

/** The one field of a tree dialog, with the failure of the latest attempt. */
function TitleForm({
  heading,
  label,
  submit,
  initial,
  held = false,
  engine,
  changeFor,
  onDone,
}: {
  readonly heading: string;
  readonly label: string;
  readonly submit: string;
  readonly initial: string;
  /** Whether it stays open until the engine answers. */
  readonly held?: boolean;
  readonly engine: Pick<Engine, "changeTree">;
  /** The change to a trimmed title; null if there is nothing to change. */
  readonly changeFor: (title: string) => TreeChange | null;
  readonly onDone: () => void;
}) {
  const fieldId = useId();
  const problemId = useId();
  const [first] = useState(initial);
  const [title, setTitle] = useState(initial);
  /** The title last submitted, until it is changed. */
  const [tried, setTried] = useState<string | null>(null);
  const { pending, failure, send } = useChange(engine);
  const problem = tried === null ? null : titleProblem(tried);

  const onSubmit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = title.trim();
    setTried(trimmed);
    if (titleProblem(trimmed) !== null) return;
    const change = changeFor(trimmed);
    if (change === null) onDone();
    else send(change, onDone);
  };

  return (
    <DialogContent
      aria-describedby={undefined}
      aria-busy={(held && pending) || undefined}
      // Once sent there is nothing left to discard.
      dirty={!pending && title !== first}
    >
      <DialogHeader>
        <DialogTitle>{heading}</DialogTitle>
      </DialogHeader>
      <form noValidate onSubmit={onSubmit} className="contents">
        <DialogBody>
          <div className="flex flex-col gap-2">
            <label
              htmlFor={fieldId}
              className="text-sm font-medium text-foreground"
            >
              {label}
            </label>
            <Input
              id={fieldId}
              value={title}
              autoComplete="off"
              aria-invalid={problem === null ? undefined : true}
              aria-describedby={problem === null ? undefined : problemId}
              onChange={(event) => {
                setTitle(event.target.value);
                setTried(null);
              }}
            />
            {problem === null ? null : (
              <p id={problemId} className="text-xs text-destructive">
                {problem}
              </p>
            )}
          </div>
          {failure === null ? null : (
            <p role="alert" className="text-sm wrap-anywhere text-destructive">
              {failure}
            </p>
          )}
        </DialogBody>
        <DialogFooter>
          <DialogCancel disabled={held && pending} />
          <Button
            type="submit"
            disabled={pending}
            aria-busy={pending || undefined}
          >
            {submit}
          </Button>
        </DialogFooter>
      </form>
    </DialogContent>
  );
}

function renameTitle(kind: "chat" | "folder"): string {
  return t(
    kind === "chat" ? "roster.dialog.renameChat" : "roster.dialog.renameFolder",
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
  const { kind, id } = dialog;
  const current = kind === "chat" ? shownTitle(stored) : stored;
  return (
    <TitleForm
      heading={renameTitle(kind)}
      label={t(
        kind === "chat" ? "roster.dialog.nameChat" : "roster.dialog.nameFolder",
      )}
      submit={t("roster.dialog.rename")}
      initial={current}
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
      changeFor={(title) =>
        title === current ? null : { op: "rename", kind, id, title }
      }
      onDone={onClose}
    />
  );
}

/** What a folder in `MoveDialog` is called, those around it first. */
export interface MoveTarget {
  /** Null for the place outside all folders. */
  readonly id: number | null;
  readonly label: string;
}

/**
 * Asks where a chat goes: a press on a place moves it there. Not where it is
 * already.
 */
export function MoveDialog({
  targets,
  current,
  onMove,
  onClose,
}: {
  readonly targets: readonly MoveTarget[];
  /** The place it is in; undefined where that is none of them, as pinned. */
  readonly current: number | null | undefined;
  readonly onMove: (folderId: number | null) => void;
  readonly onClose: () => void;
}) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent size="confirm" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t("menu.moveToFolder")}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <ul className="flex flex-col">
            {targets.map(({ id, label }) => {
              const here = id === current;
              const Icon = here ? Check : id === null ? Folders : Folder;
              return (
                <li key={id}>
                  <Button
                    variant="ghost"
                    className="w-full justify-start gap-3 px-3 text-foreground"
                    aria-current={here || undefined}
                    disabled={here}
                    onClick={() => {
                      onClose();
                      onMove(id);
                    }}
                  >
                    <Icon
                      aria-hidden="true"
                      className="size-4 shrink-0 text-muted-foreground"
                    />
                    <span className="truncate">{label}</span>
                  </Button>
                </li>
              );
            })}
          </ul>
        </DialogBody>
        <DialogFooter>
          <DialogCancel />
        </DialogFooter>
      </DialogContent>
    </Dialog>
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
        <TitleForm
          held
          heading={t("roster.folder.new")}
          label={t("roster.dialog.nameFolder")}
          submit={t("roster.dialog.createFolder")}
          initial=""
          engine={props.engine}
          changeFor={(title) => ({ op: "folder", title })}
          onDone={props.onClose}
        />
      ) : (
        <RenameDialog {...props} dialog={props.dialog} />
      )}
    </Dialog>
  );
}
