import { ChevronDownIcon, LoaderCircle } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Choice,
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  useShortcuts,
  useWorkspaceShortcut,
} from "../../ui";
import { accountName } from "../bots/BotModelFields";
import type { Bot } from "../connection";
import * as api from "./api";
import type { AiView } from "./ChatAi";
import { chatBase } from "./ChatAiModel";
import { explicit } from "./connect";
import { autoLabel, useModels, type ModelOption } from "./models";

/** The chosen account and model, with their names in case they go away. */
interface Picked {
  readonly accountId: number;
  readonly accountName: string;
  /** Empty for Auto. */
  readonly model: string;
  /** The CLI's name for `model`; empty for Auto. */
  readonly modelName: string;
}

/** Why the choice was not saved: a text, or the bot has too many models. */
type Failure = PlainKey | "full";

/** Why a save failed. Without a refusal, the engine may still have saved. */
function message(error: unknown): PlainKey {
  if (error instanceof api.RequestError) {
    if (error.code === "conflict") {
      return "ai.select.conflict";
    }
    if (error.code === "limited") {
      return "ai.select.limited";
    }
    // An unreadable reply is `invalid` too, but no refusal.
    if (error.code === "invalid" && error.status === 400) {
      return "ai.policy.refused";
    }
  }
  return "ai.select.unconfirmed";
}

/** In the model picker's place, as tall, while no account answers the bot. */
export function SelectModelButton({
  visible,
  onOpen,
}: {
  /** Whether the shortcut to choose a model may press it. */
  readonly visible: boolean;
  readonly onOpen: () => void;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const shortcuts = useShortcuts();
  const open = () => {
    // Safari does not focus a pressed button, and closing the dialog gives
    // the focus back to what had it.
    button.current?.focus({ preventScroll: true });
    onOpen();
  };
  useWorkspaceShortcut("chooseModel", visible ? open : null);
  return (
    <div
      className="
        flex h-8 max-w-full min-w-0 items-center
        pointer-coarse:h-12
      "
    >
      <Button
        ref={button}
        variant="ghost"
        size="sm"
        aria-haspopup="dialog"
        aria-keyshortcuts={shortcuts.aria("chooseModel")}
        className="
          max-w-full min-w-0 shrink rounded-full px-2 text-base
          whitespace-normal
          lg:pr-2 lg:pl-3 lg:text-xs lg:whitespace-nowrap lg:text-foreground
          lg:hover:bg-secondary
        "
        onClick={open}
      >
        <span
          className="
            min-w-0 wrap-anywhere
            lg:truncate
          "
        >
          {t("ai.select.title")}
        </span>
        <ChevronDownIcon aria-hidden="true" className="size-4 shrink-0" />
      </Button>
    </div>
  );
}

/**
 * One account's part of the list: Auto and the models its own CLI reports.
 * Once the account is signed out, or the model no longer reported, what was
 * picked stays shown, as the choice to replace.
 */
function AccountModels({
  engineKey,
  accounts,
  accountId,
  name,
  radioName,
  picked,
  disabled,
  onPick,
}: {
  readonly engineKey: string;
  readonly accounts: readonly api.Account[];
  readonly accountId: number;
  readonly name: string;
  /** Shared by the radios of every account: one choice in all. */
  readonly radioName: string;
  /** The choice, if it is of this account. */
  readonly picked: Picked | null;
  readonly disabled: boolean;
  readonly onPick: (picked: Picked) => void;
}) {
  const nameId = useId();
  const models = useModels(engineKey, accounts, null, accountId);
  const signedIn = accounts.some((account) => account.id === accountId);
  const options: Pick<ModelOption, "id" | "label">[] = signedIn
    ? [{ id: "", label: autoLabel() }, ...(models ?? [])]
    : [];
  if (
    picked !== null &&
    !options.some((option) => option.id === picked.model)
  ) {
    options.push({
      id: picked.model,
      label: picked.model === "" ? autoLabel() : picked.modelName,
    });
  }
  return (
    <div
      role="group"
      aria-labelledby={nameId}
      className="
        flex min-w-0 flex-col gap-2
        sm:max-lg:pointer-coarse:landscape:gap-1
      "
    >
      <div
        id={nameId}
        className="
          text-lg font-medium wrap-anywhere
          lg:text-sm
        "
      >
        {name}
      </div>
      {options.map(({ id, label }) => (
        <Choice
          key={id}
          type="radio"
          name={radioName}
          value={`${String(accountId)}:${id}`}
          label={<span className="max-lg:text-lg">{label}</span>}
          checked={picked?.model === id}
          disabled={disabled}
          onCheckedChange={() => {
            onPick({
              accountId,
              accountName: name,
              model: id,
              modelName: id === "" ? "" : label,
            });
          }}
        />
      ))}
      {signedIn && (models === null || models.length === 0) ? (
        <p
          className="
            text-base text-muted-foreground
            lg:text-xs
          "
        >
          {t(models === null ? "ai.models.loading" : "ai.models.unavailable")}
        </p>
      ) : null}
    </div>
  );
}

/**
 * Sets the default account and model of `bot`, for all its chats, from one
 * list of every signed-in account's models. Nothing is chosen in advance,
 * and only "Set default" saves; the engine keeps the steps the bot had as
 * fallbacks. It never replaces a model that works, such as one another
 * device saved meanwhile. Mounting it opens it, so every opening starts
 * empty. The chat mounts it outside the message form.
 */
export function SelectModelDialog({
  engineKey,
  bot,
  ai,
  onClose,
}: {
  readonly engineKey: string;
  readonly bot: Bot;
  readonly ai: AiView;
  readonly onClose: () => void;
}) {
  const { state } = ai;
  const saved = state?.bots.find((entry) => entry.botId === bot.id);
  const radioName = useId();
  const [picked, setPicked] = useState<Picked | null>(null);
  const [saving, setSaving] = useState(false);
  /** Why the choice was not saved; another choice starts over. */
  const [failure, setFailure] = useState<Failure | null>(null);
  /**
   * The order to save on top of: the one the dialog opened with, so that the
   * engine refuses once another device changed it. The user is told so, and
   * from then on (null) it is the latest one.
   */
  const [opened, setOpened] = useState(saved ?? null);

  const accounts = (state?.accounts ?? []).filter(
    (account) => account.status === "signed_in",
  );
  const signedIn = accounts.some((account) => account.id === picked?.accountId);
  const groups = accounts.map((account) => ({
    id: account.id,
    name: accountName(account),
  }));
  if (picked !== null && !signedIn) {
    groups.push({ id: picked.accountId, name: picked.accountName });
  }
  groups.sort((a, b) => a.id - b.id);

  // The list of the chosen account, shared with its group; Auto needs none.
  const named = picked !== null && picked.model !== "";
  const models = useModels(
    engineKey,
    accounts,
    null,
    named ? picked.accountId : null,
  );
  const listed =
    !named || models?.some((option) => option.id === picked.model) === true;

  const working =
    state === null || saved === undefined ? null : chatBase(state, saved);
  /** The bot already answers with the choice. */
  const done =
    picked !== null &&
    working?.account.id === picked.accountId &&
    working.step.model === picked.model;
  const blocked = !done && (working !== null || !signedIn || !listed);

  let problem: string | null = null;
  if (!done && working !== null) {
    problem = t("ai.select.working", { bot: bot.name });
  } else if (!done && picked !== null && !signedIn) {
    problem = t("ai.select.signedOut", { account: picked.accountName });
  } else if (!done && picked !== null && !listed && models !== null) {
    problem = t("ai.select.unlisted", { model: picked.modelName });
  } else if (failure === "full") {
    problem = t("ai.select.full", { bot: bot.name, max: api.MAX_STEPS });
  } else if (failure !== null) {
    problem = t(failure);
  }

  // The save that seemed to fail did reach the engine.
  const confirmed = failure !== null && done;
  useEffect(() => {
    if (confirmed) onClose();
  }, [confirmed, onClose]);

  const save = async () => {
    if (
      saving ||
      blocked ||
      picked === null ||
      state === null ||
      saved === undefined
    ) {
      return;
    }
    if (done) {
      onClose();
      return;
    }
    const order = opened ?? saved;
    if (explicit(state, order).length >= api.MAX_STEPS) {
      setFailure("full");
      return;
    }
    setSaving(true);
    setFailure(null);
    let stored: api.BotAi;
    try {
      stored = await api.setDefaultModel(engineKey, order, picked);
    } catch (error) {
      if (error instanceof api.RequestError && error.code === "conflict") {
        setOpened(null);
      }
      setFailure(message(error));
      setSaving(false);
      // What is shown may be out of date, or the choice saved after all.
      void ai.reload();
      return;
    }
    // The chat shows its new model as the dialog goes.
    ai.applyBot(stored);
    onClose();
  };

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !saving) onClose();
      }}
    >
      {/*
       * Only the list scrolls: the title, Close, and the buttons stay. On a
       * phone on its side they are packed, the title level with Close, so
       * that the list has room for a whole choice.
       */}
      <DialogContent
        aria-describedby={undefined}
        className="
          max-h-full overflow-hidden
          max-lg:gap-3 max-lg:overflow-y-auto max-lg:p-4
          sm:max-lg:pointer-coarse:w-full
          sm:max-lg:pointer-coarse:landscape:gap-0
          sm:max-lg:pointer-coarse:landscape:py-2
        "
      >
        <DialogHeader
          className="
            sm:max-lg:pointer-coarse:landscape:min-h-11
            sm:max-lg:pointer-coarse:landscape:justify-center
          "
        >
          <DialogTitle>{t("ai.select.title")}</DialogTitle>
        </DialogHeader>
        <div
          className="
            -mx-1 flex min-h-0 flex-col gap-3 overflow-y-auto overscroll-contain
            p-1
            max-lg:min-h-12
            sm:max-lg:pointer-coarse:landscape:gap-1
          "
        >
          {groups.length === 0 ? (
            <p
              className="
                text-base text-muted-foreground
                lg:text-xs
              "
            >
              {t("ai.select.noAccounts")}
            </p>
          ) : (
            <div
              role="radiogroup"
              aria-label={t("ai.select.choices")}
              className="flex min-w-0 flex-col gap-4"
            >
              {groups.map(({ id, name }) => (
                <AccountModels
                  key={id}
                  engineKey={engineKey}
                  accounts={accounts}
                  accountId={id}
                  name={name}
                  radioName={radioName}
                  picked={picked?.accountId === id ? picked : null}
                  disabled={saving}
                  onPick={(next) => {
                    setPicked(next);
                    setFailure(null);
                  }}
                />
              ))}
            </div>
          )}
        </div>
        <span role="status" className="sr-only">
          {saving ? t("ai.policy.saving") : ""}
        </span>
        <div
          className="
            flex min-w-0 flex-col gap-3
            sm:max-lg:flex-row sm:max-lg:items-center sm:max-lg:justify-end
            sm:max-lg:pointer-coarse:landscape:pt-1
          "
        >
          {problem === null ? null : (
            <p
              role="alert"
              className="
                max-h-24 min-w-0 overflow-y-auto text-sm wrap-anywhere
                text-destructive
                max-lg:text-base
                sm:max-lg:flex-1
                sm:max-lg:pointer-coarse:landscape:max-h-12
              "
            >
              {problem}
            </p>
          )}
          <DialogFooter
            className="
              max-lg:flex-row max-lg:flex-wrap max-lg:justify-end
              max-lg:*:text-base
            "
          >
            <DialogClose asChild>
              <Button variant="secondary" disabled={saving}>
                {t("ai.cancel")}
              </Button>
            </DialogClose>
            <Button
              disabled={picked === null}
              // Not disabled while saving: it keeps the focus for a retry.
              aria-disabled={saving || blocked || undefined}
              className="
                aria-disabled:cursor-not-allowed aria-disabled:opacity-50
              "
              onClick={(event) => {
                // Safari does not focus a pressed button, and the radio that
                // has the focus is disabled while saving.
                event.currentTarget.focus({ preventScroll: true });
                void save();
              }}
            >
              {saving ? (
                <LoaderCircle
                  aria-hidden="true"
                  className="size-4 sign-in-spinner"
                />
              ) : null}
              {t("ai.select.save")}
            </Button>
          </DialogFooter>
        </div>
      </DialogContent>
    </Dialog>
  );
}
