import { isTauri } from "@tauri-apps/api/core";
import { RotateCcw, X } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";

import { onComputer } from "../../computer";
import { listFormat, useT } from "../../i18n";
import {
  apple,
  bindingLabel,
  Button,
  changeShortcuts,
  composes,
  defaultBindings,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  isShortcutChanged,
  resetShortcuts,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  SHORTCUT_GROUPS,
  shortcutAvailable,
  shortcutBindings,
  shortcutCommand,
  SHORTCUTS,
  Tooltip,
  useShortcuts,
  type Binding,
  type Shortcut,
} from "../../ui";
import { useQuickChatShortcutError } from "./useQuickChatShortcut";
import {
  bindingsLeft,
  browserUses,
  commandsWith,
  pressedBinding,
  refusalOf,
  type Keys,
  type Refusal,
} from "./shortcutRules";

export const SHORTCUTS_ID = "shortcuts";

/** Whether a phone or tablet had a key pressed that only a keyboard has. */
let keyboardSeen = false;

function subscribeKeyboard(onChange: () => void): () => void {
  const onKeyDown = (event: KeyboardEvent) => {
    if (
      (event.ctrlKey || event.metaKey || event.altKey) &&
      event.code !== "" &&
      !composes(event)
    ) {
      keyboardSeen = true;
      onChange();
    }
  };
  window.addEventListener("keydown", onKeyDown, true);
  return () => {
    window.removeEventListener("keydown", onKeyDown, true);
  };
}

/** Whether this device has a keyboard, as far as the page can tell. */
export function hasKeyboard(): boolean {
  return keyboardSeen || onComputer();
}

export function useHasKeyboard(): boolean {
  return useSyncExternalStore(subscribeKeyboard, hasKeyboard);
}

const commandList = listFormat();
const modifierList = listFormat({ type: "disjunction" });

function hasDigits(name: Shortcut): boolean {
  return shortcutCommand(name).digits === true;
}

function keysOf(name: Shortcut): Keys {
  return { bindings: shortcutBindings(name), digits: hasDigits(name) };
}

/** What the last action on a command led to, shown under it. */
type Note = { readonly name: Shortcut } & (
  | { readonly kind: "refused"; readonly refusal: Refusal }
  | { readonly kind: "shared" }
  | {
      /** Others have some of the keys; null for the usual ones. */
      readonly kind: "taken";
      readonly bindings: readonly Binding[] | null;
      readonly by: readonly Shortcut[];
    }
);

/** The keys on Apple systems by their names, as their signs are not read. */
function spoken(binding: Binding, digits: boolean): string {
  if (!apple()) return bindingLabel(binding, digits);
  const { key, mod, ctrl, alt, shift, either } = binding;
  return [
    ctrl === true && "Control",
    alt === true && "Option",
    shift === true && "Shift",
    (mod === true || either === true) && "Command",
    digits ? "1–9" : key,
  ]
    .filter((part) => part !== false)
    .join(" ");
}

function BindingKeys({ name }: { readonly name: Shortcut }) {
  const t = useT();
  const { bindings, digits } = keysOf(name);
  if (bindings.length === 0) {
    return (
      <span className="text-sm text-muted-foreground">
        {t("shortcuts.notSet")}
      </span>
    );
  }
  return bindings.map((binding) => {
    const label = bindingLabel(binding, digits);
    return (
      <kbd
        key={label}
        className="
          rounded-md bg-secondary px-2 py-1 font-sans text-xs whitespace-nowrap
          text-secondary-foreground
        "
      >
        <span aria-hidden="true">{label}</span>
        <span className="sr-only">{spoken(binding, digits)}</span>
      </kbd>
    );
  });
}

function RefusalText({ refusal }: { readonly refusal: Refusal }) {
  const t = useT();
  return refusal === "modifier"
    ? t("shortcuts.refused.modifier", {
        keys: modifierList(apple() ? ["⌘", "⌃"] : ["Ctrl", "Alt"]),
      })
    : t(`shortcuts.refused.${refusal}`);
}

/** Keeps the row's buttons in line without the one that does nothing now. */
function NoButton() {
  return (
    <span
      aria-hidden="true"
      className="
        w-8 shrink-0
        max-sm:hidden
        pointer-coarse:w-12
      "
    />
  );
}

/** One command: its keys, and what changes them. */
function ShortcutRow({
  name,
  recording,
  note,
  error,
  onRecord,
  onStop,
  onDismiss,
  onAsk,
  onSave,
}: {
  readonly name: Shortcut;
  /** Whether the next keys pressed become its keys. */
  readonly recording: boolean;
  readonly note: Note | null;
  readonly error: string | null;
  readonly onRecord: () => void;
  readonly onStop: () => void;
  readonly onDismiss: () => void;
  /** Gives it other keys, unless another command has them; null: the usual. */
  readonly onAsk: (bindings: readonly Binding[] | null) => void;
  /** The same, taking them from the commands `by`. */
  readonly onSave: (
    bindings: readonly Binding[] | null,
    by: readonly Shortcut[],
  ) => void;
}) {
  const t = useT();
  const change = useRef<HTMLButtonElement>(null);
  const title = t(shortcutCommand(name).title);
  const taken = note?.kind === "taken" ? note : null;
  // The buttons that act here go away with it.
  const focusRow = () => {
    change.current?.focus();
  };
  /** Escape leaves the question first, then Settings. */
  const escape = {
    "data-settings-escape": taken === null ? undefined : "",
    onKeyDown: (event: ReactKeyboardEvent) => {
      if (taken !== null && event.key === "Escape") {
        event.preventDefault();
        focusRow();
        onDismiss();
      }
    },
  };
  const clearLabel = t("shortcuts.clearOf", { command: title });
  const resetLabel = t("shortcuts.resetOf", { command: title });
  return (
    <>
      <SettingsRow
        label={title}
        control={
          <>
            <span
              role="status"
              className="flex min-w-0 flex-wrap items-center justify-end gap-1"
            >
              {recording ? (
                <span className="text-sm">{t("shortcuts.press")}</span>
              ) : (
                <BindingKeys name={name} />
              )}
            </span>
            <Button
              ref={change}
              variant="outline"
              size="sm"
              aria-label={
                recording
                  ? undefined
                  : t("shortcuts.changeOf", { command: title })
              }
              {...escape}
              onMouseDown={(event) => {
                // Its press cancels; losing the focus before would, too, and
                // the press then start again.
                if (recording) event.preventDefault();
              }}
              onClick={(event) => {
                if (recording) {
                  onDismiss();
                } else {
                  // Safari gives a pressed button no focus.
                  event.currentTarget.focus();
                  onRecord();
                }
              }}
              onBlur={() => {
                if (recording) onStop();
              }}
            >
              {recording ? t("shortcuts.cancel") : t("shortcuts.change")}
            </Button>
            {recording || shortcutBindings(name).length === 0 ? (
              <NoButton />
            ) : (
              <Tooltip label={clearLabel} align="end">
                {(trigger) => (
                  <Button
                    {...trigger}
                    variant="ghost"
                    size="icon"
                    onClick={() => {
                      focusRow();
                      onAsk([]);
                    }}
                  >
                    <X aria-hidden="true" className="size-4" />
                  </Button>
                )}
              </Tooltip>
            )}
            {recording || !isShortcutChanged(name) ? (
              <NoButton />
            ) : (
              <Tooltip label={resetLabel} align="end">
                {(trigger) => (
                  <Button
                    {...trigger}
                    variant="ghost"
                    size="icon"
                    onClick={() => {
                      focusRow();
                      onAsk(null);
                    }}
                  >
                    <RotateCcw aria-hidden="true" className="size-4" />
                  </Button>
                )}
              </Tooltip>
            )}
          </>
        }
      />
      {error === null ? null : (
        <p role="alert" className="px-3 pb-2 text-sm text-destructive">
          {error}
        </p>
      )}
      {note === null ? null : note.kind === "refused" ? (
        <p role="alert" className="px-3 pb-2 text-sm text-destructive">
          <RefusalText refusal={note.refusal} />
        </p>
      ) : note.kind === "shared" ? (
        <p role="status" className="px-3 pb-2 text-sm text-muted-foreground">
          {t("shortcuts.browserUses")}
        </p>
      ) : (
        <div
          role="group"
          aria-label={title}
          {...escape}
          className="flex flex-wrap items-center gap-2 px-3 pb-2"
        >
          <p role="alert" className="text-sm text-destructive">
            {t("shortcuts.taken", {
              commands: commandList(
                note.by.map((other) => t(shortcutCommand(other).title)),
              ),
            })}
          </p>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              focusRow();
              onSave(note.bindings, note.by);
            }}
          >
            {t("shortcuts.replace")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              focusRow();
              onDismiss();
            }}
          >
            {t("shortcuts.cancel")}
          </Button>
        </div>
      )}
    </>
  );
}

function ResetAll({ onReset }: { readonly onReset: () => void }) {
  const t = useT();
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          variant="outline"
          size="sm"
          disabled={!SHORTCUTS.some(isShortcutChanged)}
        >
          {t("shortcuts.resetAll")}
        </Button>
      </DialogTrigger>
      <DialogContent
        closeLabel={t("common.close")}
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
        onCloseAutoFocus={(event) => {
          // The button that opened it has nothing left to do.
          if (SHORTCUTS.some(isShortcutChanged)) return;
          event.preventDefault();
          document
            .querySelector<HTMLElement>('[data-slot="settings-page-title"]')
            ?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>{t("shortcuts.resetAll.title")}</DialogTitle>
          <DialogDescription>{t("shortcuts.resetAll.hint")}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">{t("shortcuts.cancel")}</Button>
          </DialogClose>
          <DialogClose asChild>
            <Button variant="destructive" onClick={onReset}>
              {t("shortcuts.resetAll")}
            </Button>
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/**
 * Every command with its keys, which this device keeps. After Change the next
 * keys pressed become the command's only ones; nothing else acts on them.
 */
export function ShortcutsPage() {
  const t = useT();
  // Renders again when a shortcut changes, also in another tab.
  useShortcuts();
  const [recording, setRecording] = useState<Shortcut | null>(null);
  const [note, setNote] = useState<Note | null>(null);
  const quickChatError = useQuickChatShortcutError();

  const save = (
    name: Shortcut,
    bindings: readonly Binding[] | null,
    by: readonly Shortcut[] = [],
  ) => {
    const digits = hasDigits(name);
    const wanted = { bindings: bindings ?? defaultBindings(name), digits };
    const changes: Partial<Record<Shortcut, readonly Binding[] | null>> = {};
    changes[name] = bindings;
    for (const other of by) {
      changes[other] = bindingsLeft(keysOf(other), wanted, apple());
    }
    changeShortcuts(changes);
    const platform = { apple: apple(), app: isTauri() };
    setNote(
      bindings?.some((binding) => browserUses(binding, platform)) === true
        ? { name, kind: "shared" }
        : null,
    );
  };

  const ask = (name: Shortcut, bindings: readonly Binding[] | null) => {
    const digits = hasDigits(name);
    const wanted = { bindings: bindings ?? defaultBindings(name), digits };
    const by = commandsWith(name, wanted, keysOf, apple());
    if (by.length === 0) save(name, bindings);
    else setNote({ name, kind: "taken", bindings, by });
  };

  const press = useEffectEvent((event: KeyboardEvent) => {
    if (recording === null) return;
    // Else the browser, Settings (Escape) or the workspace would act on it.
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat || composes(event)) return;
    if (event.key === "Escape") {
      setRecording(null);
      setNote(null);
      return;
    }
    const digits = hasDigits(recording);
    const pressed = pressedBinding(event, digits, apple());
    if (pressed === null) return;
    const refusal =
      typeof pressed === "string"
        ? pressed
        : refusalOf(
            pressed,
            {
              apple: apple(),
              app: isTauri(),
              global: recording === "quickChat",
            },
            digits,
          );
    if (refusal !== null) {
      setNote({ name: recording, kind: "refused", refusal });
    } else if (typeof pressed !== "string") {
      setRecording(null);
      ask(recording, [pressed]);
    }
  });
  const listening = recording !== null;
  useEffect(() => {
    if (!listening) return;
    const onKeyDown = (event: KeyboardEvent) => {
      press(event);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [listening]);

  return (
    <SettingsPage
      title={t("shortcuts.title")}
      action={
        <ResetAll
          onReset={() => {
            resetShortcuts();
            setNote(null);
          }}
        />
      }
    >
      {SHORTCUT_GROUPS.map((group, index) => (
        <SettingsSection
          key={group.id}
          id={index === 0 ? SHORTCUTS_ID : undefined}
          title={t(group.title)}
        >
          <SettingsGroup>
            {SHORTCUTS.filter(
              (name) =>
                shortcutAvailable(name) &&
                shortcutCommand(name).group === group.id,
            ).map((name) => (
              <ShortcutRow
                key={name}
                name={name}
                recording={recording === name}
                note={note?.name === name ? note : null}
                error={name === "quickChat" ? quickChatError : null}
                onRecord={() => {
                  setNote(null);
                  setRecording(name);
                }}
                onStop={() => {
                  setRecording(null);
                }}
                onDismiss={() => {
                  setRecording(null);
                  setNote(null);
                }}
                onAsk={(bindings) => {
                  ask(name, bindings);
                }}
                onSave={(bindings, by) => {
                  save(name, bindings, by);
                }}
              />
            ))}
          </SettingsGroup>
        </SettingsSection>
      ))}
    </SettingsPage>
  );
}
