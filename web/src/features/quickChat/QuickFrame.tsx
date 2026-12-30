import { invoke } from "@tauri-apps/api/core";
import { ChevronDown, Minus, Square, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { useT } from "../../i18n";
import { Button, cn, composes } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { PickerChoice, PickerFrame, usePickerSearch } from "../chat/Picker";
import { PlainText } from "../chat/PlainText";
import { searchRecipients } from "../chat/recipientSearch";
import { namesOf } from "../chat/recipients";
import type { Engine } from "../connection";
import { MAX_MEMBERS } from "../connection/tree";
import { botLabels } from "../labels";

type WindowAction =
  "input" | "picker" | "chat" | "minimize" | "maximize" | "close";

/** The shared searchable bot picker, embedded in the native quick window. */
function QuickPicker({
  engine,
  to,
  busy,
  onChoose,
  onClose,
}: {
  readonly engine: Engine;
  readonly to: readonly number[];
  readonly busy: boolean;
  readonly onChoose: (to: readonly number[]) => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const labels = useMemo(() => botLabels(engine.bots), [engine.bots]);
  const filter = usePickerSearch(true, to.length);
  const { search, query, selectedOnly } = filter;
  const matches = useMemo(
    () => searchRecipients(query, [], engine.bots, labels).mine,
    [query, engine.bots, labels],
  );
  const rows = selectedOnly
    ? matches.filter(({ id }) => to.includes(id))
    : matches;
  const select = (id: number) => {
    if (busy || (!to.includes(id) && to.length >= MAX_MEMBERS)) return;
    onChoose(
      to.includes(id) ? to.filter((chosen) => chosen !== id) : [...to, id],
    );
    filter.continueSearch();
  };
  useEffect(() => {
    search.current?.focus({ preventScroll: true });
  }, [search]);
  return (
    <div
      className="
        mx-auto flex min-h-0 w-full thread-width min-w-0 flex-1 flex-col pb-6
      "
    >
      <PickerFrame
        embedded
        title={t("composer.quick.choose")}
        count={t("composer.quick.who")}
        group={t("composer.quick.choose")}
        wide
        disabled={busy}
        rowCount={engine.bots.length}
        searchLabel={t("composer.quick.search")}
        filter={filter}
        onBack={undefined}
        onAddressKey={(key) => {
          const first = rows[0];
          if (key === "Enter" && first !== undefined) select(first.id);
        }}
        rows={
          rows.length === 0 ? (
            <p
              role="status"
              className="px-4 py-4 text-sm text-muted-foreground"
            >
              {t(
                engine.bots.length === 0
                  ? "composer.quick.none"
                  : "composer.quick.noMatch",
              )}
            </p>
          ) : (
            <ul aria-label={t("composer.mention.bots")}>
              {rows.map(({ id, name }) => (
                <PickerChoice
                  key={id}
                  label={labels.get(id) ?? name}
                  avatar={<BotAvatar name={name} botId={id} />}
                  checked={to.includes(id)}
                  disabled={
                    busy || (!to.includes(id) && to.length >= MAX_MEMBERS)
                  }
                  onSelect={() => {
                    select(id);
                  }}
                />
              ))}
            </ul>
          )
        }
      >
        <div className="flex justify-end px-4 pt-6">
          <Button variant="ghost" size="sm" disabled={busy} onClick={onClose}>
            {t("composer.quick.closePicker")}
          </Button>
        </div>
      </PickerFrame>
    </div>
  );
}

/** Native window chrome, bot selection and a fixed field below the transcript. */
export function QuickFrame({
  engine,
  to,
  title,
  chatId,
  busy,
  onChoose,
  history,
  onOpen,
  children,
}: {
  readonly engine: Engine;
  readonly to: readonly number[];
  readonly title: string;
  readonly chatId: number | null;
  readonly busy: boolean;
  readonly onChoose: (to: readonly number[]) => void;
  readonly history: ReactNode | null;
  readonly onOpen: () => void;
  readonly children: ReactNode;
}) {
  const t = useT();
  const [picker, setPicker] = useState(false);
  const [problem, setProblem] = useState(false);
  const caption = useRef<HTMLButtonElement>(null);
  const composition = useRef({
    active: false,
    endedAt: Number.NEGATIVE_INFINITY,
  });
  const labels = useMemo(() => botLabels(engine.bots), [engine.bots]);
  const names = namesOf(to, labels);
  const bot = engine.bots.find(({ id }) => id === to[0]);
  const windows =
    document.documentElement.dataset["croffleQuickChat"] === "windows";
  const mode = picker ? "picker" : history !== null ? "chat" : "input";
  const action = (action: WindowAction) => {
    void invoke("quick_chat_window", { action }).then(
      () => {
        setProblem(false);
      },
      () => {
        setProblem(true);
      },
    );
  };
  useEffect(() => {
    let current = true;
    void invoke("quick_chat_window", { action: mode }).then(
      () => {
        if (current) setProblem(false);
      },
      () => {
        if (current) setProblem(true);
      },
    );
    return () => {
      current = false;
    };
  }, [mode]);
  const closePicker = () => {
    setPicker(false);
    // The composer mounts with autofocus; an empty selection has no field.
    caption.current?.focus({ preventScroll: true });
  };
  return (
    <div
      aria-label={t("composer.quick.window")}
      data-slot="quick-chat"
      data-chat-id={chatId ?? undefined}
      className={cn(
        `
          relative flex h-full min-h-0 flex-col overflow-hidden border
          border-border bg-background text-foreground chat-pane
        `,
        windows ? "rounded-lg" : "rounded-2xl",
      )}
      onCompositionStart={() => {
        composition.current.active = true;
        composition.current.endedAt = Number.NEGATIVE_INFINITY;
      }}
      onBlur={() => {
        composition.current.active = false;
      }}
      onCompositionEnd={(event) => {
        composition.current.active = false;
        composition.current.endedAt = event.timeStamp;
      }}
      onKeyDown={(event) => {
        if (
          event.key !== "Escape" ||
          event.repeat ||
          event.altKey ||
          event.ctrlKey ||
          event.metaKey ||
          event.shiftKey ||
          event.defaultPrevented ||
          event.nativeEvent.defaultPrevented ||
          composes(event.nativeEvent) ||
          composition.current.active ||
          event.timeStamp - composition.current.endedAt < 100
        )
          return;
        event.preventDefault();
        if (picker) closePicker();
        else action("close");
      }}
    >
      <header
        data-tauri-drag-region=""
        className="
          relative flex h-12 shrink-0 items-center justify-end gap-2 px-4
        "
      >
        {/* macOS draws real traffic lights in the native overlay title bar. */}
        <div
          aria-hidden="true"
          data-tauri-drag-region=""
          className={cn(
            "mr-auto h-full w-20 shrink-0",
            windows &&
              `
                hidden
                sm:block
              `,
          )}
        />
        <Button
          ref={caption}
          variant="ghost"
          size="sm"
          aria-label={t("composer.quick.choose")}
          aria-expanded={picker}
          disabled={busy}
          onClick={() => {
            setPicker(!picker);
          }}
          className="
            min-w-0 flex-1 gap-1 rounded-full bg-muted px-2 text-foreground
            sm:pointer-fine:absolute sm:pointer-fine:inset-x-0
            sm:pointer-fine:mx-auto sm:pointer-fine:w-max
            sm:pointer-fine:max-w-1/4 sm:pointer-fine:gap-2
          "
        >
          {bot === undefined ? null : (
            <BotAvatar name={bot.name} botId={bot.id} size="sm" />
          )}
          <span className="truncate">
            <PlainText text={title} strict />
          </span>
          {names === "" || names === title ? null : (
            <span
              className="
                max-w-1/3 shrink-0 truncate border-l border-border pl-2
                font-normal text-muted-foreground
              "
            >
              <PlainText text={names} strict />
            </span>
          )}
          <ChevronDown
            aria-hidden="true"
            className="size-4 shrink-0 text-muted-foreground"
          />
        </Button>
        <Button
          variant="ghost"
          size="sm"
          disabled={busy}
          onClick={onOpen}
          className="px-2"
        >
          {t("composer.quick.open")}
        </Button>
        {windows ? (
          <div className="flex shrink-0 items-center gap-2">
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("composer.quick.minimize")}
              onClick={() => {
                action("minimize");
              }}
            >
              <Minus aria-hidden="true" className="size-4" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("composer.quick.maximize")}
              onClick={() => {
                action("maximize");
              }}
            >
              <Square aria-hidden="true" className="size-4" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("composer.quick.closeWindow")}
              onClick={() => {
                action("close");
              }}
            >
              <X aria-hidden="true" className="size-4" />
            </Button>
          </div>
        ) : null}
      </header>
      {problem ? (
        <p
          role="alert"
          className="
            absolute inset-x-4 top-12 z-overlay rounded-lg bg-background p-2
            text-sm text-destructive shadow-sm
          "
        >
          {t("composer.quick.windowFailed")}
        </p>
      ) : null}
      {picker ? (
        <QuickPicker
          engine={engine}
          to={to}
          busy={busy}
          onChoose={onChoose}
          onClose={closePicker}
        />
      ) : (
        <>
          {history}
          <div
            className={cn(
              "mx-auto w-full thread-width shrink-0 pb-4",
              history === null && "mt-auto pb-6",
            )}
          >
            {children}
          </div>
        </>
      )}
    </div>
  );
}
