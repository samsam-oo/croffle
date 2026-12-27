import { ChevronDownIcon, LoaderCircle } from "lucide-react";
import { useEffect, useId, useState } from "react";

import {
  Button,
  Choice,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../../ui";
import { accountName } from "../bots/BotModelFields";
import type { Bot } from "../connection";
import * as api from "./api";
import type { AiView } from "./ChatAi";
import { chatBase } from "./ChatAiModel";
import { explicit } from "./connect";
import { AUTO_LABEL, useModels, type ModelOption } from "./models";

/** The chosen account and model, with their names in case they go away. */
interface Picked {
  readonly accountId: number;
  readonly accountName: string;
  /** Empty for Auto. */
  readonly model: string;
  readonly modelName: string;
}

/** Why a save failed. Without a refusal, the engine may still have saved. */
function message(error: unknown): string {
  if (error instanceof api.RequestError) {
    if (error.code === "conflict") {
      return "Not saved: this bot's models were changed meanwhile. Try again.";
    }
    if (error.code === "limited") {
      return "Not saved: too many changes. Try again in a moment.";
    }
    // An unreadable reply is `invalid` too, but no refusal.
    if (error.code === "invalid" && error.status === 400) {
      return "Not saved: the engine refused this choice. Check it and try again.";
    }
  }
  return "The engine did not confirm this, so it may not be saved. Try again.";
}

/** In the model picker's place, as tall, while no account answers the bot. */
export function SelectModelButton({ onOpen }: { readonly onOpen: () => void }) {
  return (
    <div
      className="
        flex h-8 max-w-full min-w-0 items-center
        pointer-coarse:h-12
      "
    >
      <Button
        variant="ghost"
        size="sm"
        aria-haspopup="dialog"
        className="
          max-w-full min-w-0 shrink rounded-full px-2 text-base
          whitespace-normal
          lg:text-sm
        "
        onClick={(event) => {
          // Safari does not focus a pressed button, and closing the dialog
          // gives the focus back to what had it.
          event.currentTarget.focus({ preventScroll: true });
          onOpen();
        }}
      >
        <span
          className="
            min-w-0 wrap-anywhere
            lg:truncate
          "
        >
          Select model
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
    ? [{ id: "", label: AUTO_LABEL }, ...(models ?? [])]
    : [];
  if (
    picked !== null &&
    !options.some((option) => option.id === picked.model)
  ) {
    options.push({ id: picked.model, label: picked.modelName });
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
              modelName: label,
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
          {models === null
            ? "Loading models…"
            : "Models unavailable. Auto can still be used."}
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
  const [failure, setFailure] = useState<string | null>(null);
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

  let problem = failure;
  if (!done && working !== null) {
    problem = `${bot.name} already has a working model. Close this dialog to see it.`;
  } else if (!done && picked !== null && !signedIn) {
    problem = `${picked.accountName} is no longer signed in. Choose another account.`;
  } else if (!done && picked !== null && !listed && models !== null) {
    problem = `${picked.modelName} is not available from this account right now. Choose another model or ${AUTO_LABEL}.`;
  }

  /** Saving spells out accounts that had Fast mode, which they then lose. */
  const slower =
    state !== null &&
    saved !== undefined &&
    saved.steps.some((step) => step.accountId === null && step.fast === true) &&
    explicit(state, saved).length > 0;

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
      setFailure(
        `Not saved: ${bot.name} can have up to ${String(api.MAX_STEPS)} models. Remove one from its model order in Settings first.`,
      );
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
          <DialogTitle>Select model</DialogTitle>
        </DialogHeader>
        <div
          className="
            -mx-1 flex min-h-0 flex-col gap-3 overflow-y-auto overscroll-contain
            p-1
            max-lg:min-h-12
            sm:max-lg:pointer-coarse:landscape:gap-1
          "
        >
          <DialogDescription
            className="
              wrap-anywhere
              max-lg:text-base
            "
          >
            {`Set the default account and model for ${bot.name} across all chats.`}
          </DialogDescription>
          {slower ? (
            <p
              className="
                text-base text-muted-foreground
                lg:text-xs
              "
            >
              The accounts it used so far stay as fallbacks, without Fast mode.
              You can turn it on again in Settings once they are signed in.
            </p>
          ) : null}
          {groups.length === 0 ? (
            <p
              className="
                text-base text-muted-foreground
                lg:text-xs
              "
            >
              No AI account is signed in. Sign in to one in Settings → AI
              Accounts first.
            </p>
          ) : (
            <div
              role="radiogroup"
              aria-label="Account and model"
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
          {saving ? "Saving…" : ""}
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
                Cancel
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
              Set default
            </Button>
          </DialogFooter>
        </div>
      </DialogContent>
    </Dialog>
  );
}
