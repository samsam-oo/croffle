import { GitFork, LoaderCircle, X } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";

import {
  particle,
  t as text,
  tx,
  useLocale,
  useT,
  type PlainKey,
} from "../../i18n";
import {
  BottomSheetContent,
  Button,
  Dialog,
  DialogDescription,
  DialogTitle,
  useQuickActions,
} from "../../ui";
import { messagePage, navigate } from "../shell/navigation";
import type { ForkLink, ForkSource } from "./fork";
import { PlainText } from "./PlainText";
import type { TakeBack } from "./takeBacks";
import type { Rewind } from "./takenBack";
import { useEscape } from "./useEscape";

/**
 * The line above the messages that are about to go. `count` is null when not
 * all of them are loaded.
 */
export function GoneDivider({ count }: { readonly count: number | null }) {
  const t = useT();
  const line = (
    <span
      aria-hidden="true"
      className="flex-1 border-t border-dashed border-muted-foreground/60"
    />
  );
  return (
    <li
      data-slot="gone-divider"
      className="
        mt-6 flex items-center gap-3
        lg:mt-5
      "
    >
      {line}
      <span
        className="
          rounded-full bg-secondary px-3 py-1 text-center text-xs font-medium
          text-foreground
        "
      >
        {count === null
          ? t("chat.takeBack.fromHere")
          : t("chat.takeBack.fromHereCount", { count })}
      </span>
      {line}
    </li>
  );
}

/**
 * The line below what a forked chat has from its `source`: a press goes to
 * that chat, at the message after which this one goes its own way.
 */
export function ForkDivider({ source }: { readonly source: ForkSource }) {
  const t = useT();
  const { chat, cursor } = source;
  const pill = (
    <span
      className="
        flex max-w-full min-w-0 items-center gap-2 rounded-full bg-secondary
        px-3 py-1 text-xs font-normal text-muted-foreground
        group-hover:bg-accent
        group-active:bg-accent
      "
    >
      <GitFork aria-hidden="true" className="size-4 shrink-0" />
      {chat === null ? (
        t("chat.fork.fromGone")
      ) : (
        <span className="truncate">
          {tx("chat.fork.from", {
            title: (
              <span className="font-medium text-foreground">
                {tx("chat.fork.title", {
                  title: (
                    <bdi>
                      <PlainText text={chat.title} strict />
                    </bdi>
                  ),
                })}
              </span>
            ),
          })}
        </span>
      )}
    </span>
  );
  return (
    <li
      data-slot="fork-divider"
      className="
        mt-6 flex justify-center
        lg:mt-5
      "
    >
      {chat?.open === true ? (
        // Easier to press than the pill is tall.
        <Button
          variant="ghost"
          size="sm"
          className="
            group -my-1 max-w-full min-w-0 shrink rounded-full px-0
            hover:bg-transparent
            active:bg-transparent
          "
          onClick={() => {
            navigate("chat", messagePage(BigInt(chat.id), cursor));
          }}
        >
          {pill}
        </Button>
      ) : (
        pill
      )}
    </li>
  );
}

/**
 * How many chats were forked from a message, below it: a press opens the one,
 * or a menu with several.
 */
export function ForkCount({ forks }: { readonly forks: readonly ForkLink[] }) {
  const t = useT();
  const { open, menu } = useQuickActions();
  const show = ({ id }: ForkLink) => {
    navigate("chat", String(id));
  };
  const [first] = forks;
  return (
    <>
      <Button
        variant="ghost"
        size="sm"
        aria-haspopup={forks.length > 1 ? "menu" : undefined}
        title={forks.length === 1 ? first?.title : undefined}
        onClick={(event) => {
          if (forks.length === 1 && first !== undefined) {
            show(first);
          } else {
            open(event, () =>
              forks.map((fork) => ({
                label: fork.title,
                icon: GitFork,
                onSelect: () => {
                  show(fork);
                },
              })),
            );
          }
        }}
        className="
          -my-1 px-2 font-normal
          lg:ml-2
        "
      >
        <GitFork aria-hidden="true" className="size-4" />
        {t("chat.fork.count", { count: forks.length })}
      </Button>
      {menu}
    </>
  );
}

/**
 * Asks before messages are taken back, since undoing it ends with the next
 * message: in place of the message field, or on a sheet from below.
 */
export function RewindConfirm({
  rewind: { busy, problem },
  count,
  bot,
  sheet,
  blocked,
  visible,
  onCancel,
  onConfirm,
}: {
  readonly rewind: TakeBack;
  /** Null when not all of them are loaded. */
  readonly count: number | null;
  /** Whose work stays as it is; null for several bots. */
  readonly bot: string | null;
  readonly sheet: boolean;
  /** The field cannot take the message now. */
  readonly blocked: boolean;
  readonly visible: boolean;
  readonly onCancel: () => void;
  readonly onConfirm: () => void;
}) {
  const t = useT();
  const titleId = useId();
  const noteId = useId();
  const bar = useRef<HTMLDivElement>(null);
  useEscape(visible && !sheet && !busy, bar, (event) => {
    event.preventDefault();
    onCancel();
  });
  useLayoutEffect(() => {
    bar.current?.focus({ preventScroll: true });
  }, []);
  const title =
    count === null
      ? t("chat.rewind.titleAll")
      : t("chat.rewind.title", { count });
  const note =
    problem !== null ? (
      <span role="alert" className="text-destructive">
        {t(problem)}
      </span>
    ) : bot === null ? (
      t("chat.rewind.staysMany")
    ) : (
      tx("chat.rewind.stays", {
        name: (
          <bdi>
            <PlainText text={particle(bot, "이", "가")} strict />
          </bdi>
        ),
      })
    );
  const confirm = (
    <Button
      variant="destructive"
      size={sheet ? "md" : "sm"}
      disabled={busy || blocked}
      onClick={onConfirm}
    >
      {busy ? (
        <LoaderCircle aria-hidden="true" className="size-4 sign-in-spinner" />
      ) : null}
      {t("chat.rewind.confirm")}
    </Button>
  );
  if (sheet) {
    return (
      <Dialog
        open={visible}
        onOpenChange={(open) => {
          if (!open) onCancel();
        }}
      >
        <BottomSheetContent
          aria-busy={busy}
          onDismiss={onCancel}
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            if (event.currentTarget instanceof HTMLElement) {
              event.currentTarget.focus({ preventScroll: true });
            }
          }}
          className="focus:outline-none"
        >
          <div className="flex flex-col gap-2 px-4 pt-3 safe-bottom">
            <DialogTitle className="text-lg">{title}</DialogTitle>
            <DialogDescription className="text-sm">{note}</DialogDescription>
            <div className="grid grid-cols-2 gap-2 pt-3 pb-2">
              <Button variant="secondary" disabled={busy} onClick={onCancel}>
                {t("chat.edit.cancel")}
              </Button>
              {confirm}
            </div>
          </div>
        </BottomSheetContent>
      </Dialog>
    );
  }
  return (
    <div
      ref={bar}
      role="group"
      tabIndex={-1}
      data-slot="rewind-confirm"
      aria-labelledby={titleId}
      aria-describedby={noteId}
      aria-busy={busy}
      className="
        mx-auto flex w-full thread-width items-center gap-2 rounded-2xl bg-input
        py-3 pr-3 pl-4
        focus-visible:outline-none
      "
    >
      <div className="flex min-w-0 flex-1 flex-col">
        <p id={titleId} className="text-sm font-semibold">
          {title}
        </p>
        <p id={noteId} className="text-xs text-muted-foreground">
          {note}
        </p>
      </div>
      <Button variant="ghost" size="sm" disabled={busy} onClick={onCancel}>
        {t("chat.edit.cancel")}
      </Button>
      {confirm}
    </div>
  );
}

/**
 * What the chat's latest `rewind` took back, above the message field, with
 * the way to undo it until something is said again; null for none. Why that
 * failed stays until it is dismissed.
 */
export function RewoundNotice({
  rewind,
  online,
  onUndo,
}: {
  readonly rewind: Rewind | null;
  readonly online: boolean;
  readonly onUndo: (id: bigint) => Promise<PlainKey | null>;
}) {
  useLocale();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  if (rewind === null && problem === null) {
    return null;
  }
  return (
    <div className="flex justify-center pb-4">
      <div
        data-slot="rewound"
        role={problem === null ? "status" : "alert"}
        className="
          flex max-w-full animate-rise-in items-center rounded-full bg-primary
          px-4 text-sm text-primary-foreground shadow-md
        "
      >
        {problem === null && rewind !== null ? (
          <>
            <span className="min-w-0">
              {text("chat.rewound.done", { count: rewind.count })}
              <span aria-hidden="true"> · </span>
            </span>
            <Button
              size="sm"
              disabled={busy || !online}
              onClick={() => {
                setBusy(true);
                void onUndo(rewind.id).then((failed) => {
                  setBusy(false);
                  setProblem(failed);
                });
              }}
              className="-mr-1 px-1 text-sm underline underline-offset-2"
            >
              {text("chat.rewound.undo")}
            </Button>
          </>
        ) : (
          <>
            <span className="min-w-0 py-2">
              {problem === null ? null : text(problem)}
            </span>
            <Button
              size="icon"
              aria-label={text("chat.rewound.dismiss")}
              onClick={() => {
                setProblem(null);
              }}
              className="-mr-3"
            >
              <X aria-hidden="true" className="size-4" />
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
