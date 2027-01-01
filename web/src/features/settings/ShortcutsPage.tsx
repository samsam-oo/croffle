import { isTauri } from "@tauri-apps/api/core";
import { RotateCcw, Search, SlidersHorizontal, X } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
} from "react";

import { onAppleTouch, onComputer } from "../../computer";
import { formatNumber, listFormat, useT, type PlainKey } from "../../i18n";
import {
  apple,
  bindingLabel,
  Button,
  changeShortcuts,
  composes,
  ConfirmDialog,
  defaultBindings,
  isShortcutChanged,
  LiveSearchInput,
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
import { zoomsPage } from "../../zoom";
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

/** Compare the whole effective list, not whether an override was stored. */
function hasDefaultKeys(
  name: Shortcut,
  bindings: readonly Binding[] = shortcutBindings(name),
): boolean {
  const defaults = defaultBindings(name);
  if (bindings.length !== defaults.length) return false;
  const mac = apple();
  const digits = hasDigits(name);
  return defaults.every((usual, index) => {
    const binding = bindings[index];
    if (binding === undefined) return false;
    // `either` also accepts Control on Apple and Meta elsewhere. Its label
    // alone therefore cannot establish that two combinations act alike.
    const modifiers =
      binding.either === true || usual.either === true
        ? binding.either === usual.either
        : mac
          ? (binding.mod === true) === (usual.mod === true) &&
            (binding.ctrl === true) === (usual.ctrl === true)
          : (binding.mod === true || binding.ctrl === true) ===
            (usual.mod === true || usual.ctrl === true);
    return (
      (digits || (binding.key === usual.key && binding.code === usual.code)) &&
      (binding.alt === true) === (usual.alt === true) &&
      (binding.shift === true) === (usual.shift === true) &&
      modifiers
    );
  });
}

function changed(name: Shortcut): boolean {
  return !hasDefaultKeys(name);
}

function searchText(value: string): string {
  return value.toLocaleLowerCase().replace(/\s+/gu, "");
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
      <Key key={label} spoken={spoken(binding, digits)}>
        {apple() ? label : label.replaceAll("+", " + ")}
      </Key>
    );
  });
}

function Key({
  spoken: name,
  children,
}: {
  readonly spoken: string;
  readonly children: string;
}) {
  return (
    <kbd
      className="
        rounded-sm border border-border bg-background px-2 py-1 font-sans
        text-xs font-medium whitespace-nowrap text-foreground
      "
    >
      <span aria-hidden="true">{children}</span>
      <span className="sr-only">{name}</span>
    </kbd>
  );
}

interface MessageKey {
  readonly title: PlainKey;
  readonly hint?: PlainKey;
  readonly keys: string;
  readonly spoken: string;
}

/**
 * The keys of a message field, which are not to change: what Enter does
 * depends on the device (see `useMessageField`).
 */
function messageKeys(): readonly MessageKey[] {
  const breaksLines = onAppleTouch();
  return [
    {
      title: "shortcuts.message.send",
      hint: "shortcuts.message.send.hint",
      keys: breaksLines ? "⌘Enter" : "Enter",
      spoken: breaksLines ? "Command Enter" : "Enter",
    },
    {
      title: "shortcuts.message.newLine",
      keys: breaksLines ? "Enter" : "Shift + Enter",
      spoken: breaksLines ? "Enter" : "Shift Enter",
    },
  ];
}

function MessageKeys({ rows }: { readonly rows: readonly MessageKey[] }) {
  const t = useT();
  return (
    <SettingsSection title={t("shortcuts.message")}>
      <SettingsGroup>
        {rows.map(({ title, hint, keys, spoken: name }) => (
          <SettingsRow
            key={title}
            label={t(title)}
            description={hint === undefined ? undefined : t(hint)}
            control={<Key spoken={name}>{keys}</Key>}
          />
        ))}
      </SettingsGroup>
    </SettingsSection>
  );
}

function RefusalText({ refusal }: { readonly refusal: Refusal }) {
  const t = useT();
  return refusal === "modifier"
    ? t("shortcuts.refused.modifier", {
        keys: modifierList(apple() ? ["⌘", "⌃"] : ["Ctrl", "Alt"]),
      })
    : t(`shortcuts.refused.${refusal}`);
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
  const modified = changed(name);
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
    <div
      data-slot="shortcut-row"
      data-shortcut={name}
      className="
        px-5 py-4
        not-first:border-t not-first:border-background
        max-lg:px-4
      "
    >
      <div
        className="
          flex items-center gap-4
          max-lg:flex-col max-lg:items-stretch max-lg:gap-2
        "
      >
        <div
          className="
            flex min-w-0 flex-1 flex-col gap-1
            max-lg:flex-row max-lg:items-center max-lg:justify-between
          "
        >
          <span className="text-sm font-medium">{title}</span>
          {modified ? (
            <span className="text-xs text-muted-foreground">
              {t("shortcuts.changed")}
            </span>
          ) : null}
        </div>
        <div
          className="
            flex min-w-0 flex-wrap items-center justify-end gap-2
            max-lg:justify-start
          "
        >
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
          {!recording && modified ? (
            <Button
              variant="ghost"
              size="sm"
              aria-label={resetLabel}
              className="gap-1 px-1"
              onClick={() => {
                focusRow();
                onAsk(null);
              }}
            >
              <RotateCcw aria-hidden="true" className="size-4" />
              {t("shortcuts.reset")}
            </Button>
          ) : null}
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
          {recording || shortcutBindings(name).length === 0 ? null : (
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
        </div>
      </div>
      {error === null ? null : (
        <p role="alert" className="pt-2 text-sm text-destructive">
          {error}
        </p>
      )}
      {note === null ? null : note.kind === "refused" ? (
        <p role="alert" className="pt-2 text-sm text-destructive">
          <RefusalText refusal={note.refusal} />
        </p>
      ) : note.kind === "shared" ? (
        <p role="status" className="pt-2 text-sm text-muted-foreground">
          {t("shortcuts.browserUses")}
        </p>
      ) : (
        <div
          role="group"
          aria-label={title}
          {...escape}
          className="flex flex-wrap items-center gap-2 pt-2"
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
    </div>
  );
}

function ResetAll({
  onReset,
  onReturnFocus,
}: {
  readonly onReset: () => void;
  readonly onReturnFocus: () => void;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  return (
    <ConfirmDialog
      open={open}
      onOpenChange={setOpen}
      trigger={
        <Button
          variant="outline"
          size="sm"
          disabled={!SHORTCUTS.some(isShortcutChanged)}
        >
          <RotateCcw aria-hidden="true" className="size-4" />
          {t("shortcuts.resetAll")}
        </Button>
      }
      title={t("shortcuts.resetAll.title")}
      description={t("shortcuts.resetAll.hint")}
      confirm={t("shortcuts.resetAll")}
      destructive
      onConfirm={() => {
        setOpen(false);
        onReset();
      }}
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
      onCloseAutoFocus={(event) => {
        // The button that opened it has nothing left to do.
        if (SHORTCUTS.some(isShortcutChanged)) return;
        event.preventDefault();
        onReturnFocus();
      }}
    />
  );
}

function ShortcutFilters({
  search,
  query,
  onlyChanged,
  count,
  onQuery,
  onFilter,
}: {
  readonly search: RefObject<HTMLInputElement | null>;
  readonly query: string;
  readonly onlyChanged: boolean;
  readonly count: number;
  readonly onQuery: (value: string) => void;
  readonly onFilter: () => void;
}) {
  const t = useT();
  return (
    <div className="flex flex-wrap items-center gap-2">
      <div
        className="
          relative min-w-0 flex-1
          max-lg:basis-full
        "
      >
        <Search
          aria-hidden="true"
          className="
            pointer-events-none absolute inset-y-0 left-3 my-auto size-4
            text-muted-foreground
          "
        />
        <LiveSearchInput
          ref={search}
          aria-label={t("shortcuts.search")}
          placeholder={t("shortcuts.search.placeholder")}
          value={query}
          onChange={(event) => {
            onQuery(event.target.value);
          }}
          className="rounded-full pl-10"
        />
      </div>
      <Button
        variant="secondary"
        size="sm"
        aria-pressed={onlyChanged}
        onClick={onFilter}
        className="gap-2 rounded-full"
      >
        <SlidersHorizontal aria-hidden="true" className="size-4" />
        {t("shortcuts.onlyChanged")} <span>{formatNumber(count)}</span>
      </Button>
    </div>
  );
}

function ShortcutEmpty({ onClear }: { readonly onClear: () => void }) {
  const t = useT();
  return (
    <div className="flex flex-col items-center gap-3 px-4 py-10 text-center">
      <Search aria-hidden="true" className="size-6 text-muted-foreground" />
      <p className="font-medium">{t("shortcuts.empty")}</p>
      <p className="text-sm text-muted-foreground">
        {t("shortcuts.empty.hint")}
      </p>
      <Button variant="secondary" size="sm" onClick={onClear}>
        {t("shortcuts.clearFilters")}
      </Button>
    </div>
  );
}

function ShortcutFootnote() {
  const t = useT();
  const zoomKeys = (key: string, code: string) =>
    bindingLabel({ key, code, mod: true });
  return zoomsPage() ? (
    <p className="text-xs leading-normal text-muted-foreground">
      {t("shortcuts.zoomHint", {
        larger: zoomKeys("+", "Equal"),
        smaller: zoomKeys("-", "Minus"),
        reset: zoomKeys("0", "Digit0"),
      })}
    </p>
  ) : null;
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
  const [query, setQuery] = useState("");
  const [onlyChanged, setOnlyChanged] = useState(false);
  const search = useRef<HTMLInputElement>(null);
  const count = SHORTCUTS.filter(
    (name) => shortcutAvailable(name) && changed(name),
  ).length;
  const needle = searchText(query.trim());
  const visible = SHORTCUTS.filter((name) => {
    if (!shortcutAvailable(name) || (onlyChanged && !changed(name)))
      return false;
    const keys = keysOf(name);
    const text = [
      t(shortcutCommand(name).title),
      ...keys.bindings.flatMap((binding) => [
        bindingLabel(binding, keys.digits),
        spoken(binding, keys.digits),
      ]),
    ].join(" ");
    return needle === "" || searchText(text).includes(needle);
  });
  const messages = onlyChanged
    ? []
    : messageKeys().filter(({ title, keys }) =>
        searchText(`${t("shortcuts.message")} ${t(title)} ${keys}`).includes(
          needle,
        ),
      );

  const save = (
    name: Shortcut,
    bindings: readonly Binding[] | null,
    by: readonly Shortcut[] = [],
  ) => {
    const digits = hasDigits(name);
    const wanted = { bindings: bindings ?? defaultBindings(name), digits };
    const changes: Partial<Record<Shortcut, readonly Binding[] | null>> = {};
    changes[name] =
      bindings !== null && hasDefaultKeys(name, bindings) ? null : bindings;
    // Returning to the default removes this row from the changed-only list.
    if (onlyChanged && changes[name] === null) search.current?.focus();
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
              zooms: zoomsPage(),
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
      description={t("shortcuts.hint")}
      action={
        <ResetAll
          onReturnFocus={() => {
            search.current?.focus();
          }}
          onReset={() => {
            resetShortcuts();
            setRecording(null);
            setNote(null);
          }}
        />
      }
    >
      <SettingsSection id={SHORTCUTS_ID}>
        <ShortcutFilters
          search={search}
          query={query}
          onlyChanged={onlyChanged}
          count={count}
          onQuery={(value) => {
            setRecording(null);
            setNote(null);
            setQuery(value);
          }}
          onFilter={() => {
            setRecording(null);
            setNote(null);
            setOnlyChanged(!onlyChanged);
          }}
        />
      </SettingsSection>
      {visible.length === 0 && messages.length === 0 ? (
        <SettingsSection>
          <ShortcutEmpty
            onClear={() => {
              setQuery("");
              setOnlyChanged(false);
              search.current?.focus();
            }}
          />
        </SettingsSection>
      ) : null}
      {messages.length === 0 ? null : <MessageKeys rows={messages} />}
      {SHORTCUT_GROUPS.map((group) => {
        const commands = visible.filter(
          (name) => shortcutCommand(name).group === group.id,
        );
        if (commands.length === 0) return null;
        return (
          <SettingsSection
            key={group.id}
            title={`${t(group.title)} ${formatNumber(commands.length)}`}
          >
            <SettingsGroup>
              {commands.map((name) => (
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
        );
      })}
      <ShortcutFootnote />
    </SettingsPage>
  );
}
