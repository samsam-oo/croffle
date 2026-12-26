import { useSyncExternalStore, type ReactNode } from "react";

import {
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import type { AiSettings } from "./aiSettings";
import type * as api from "./api";
import type { SaveState } from "./botAutosave";
import { useModels } from "./models";
import { PROVIDER_NAMES } from "./names";

/** The DOM id Settings search jumps to. */
export const HELPER_ID = "helper-model";

const NO_ACCOUNTS: readonly api.Account[] = [];

const STATUS: Readonly<Record<SaveState["kind"], string>> = {
  idle: "",
  saving: "Saving…",
  saved: "Saved.",
  replaced: "Changed on another device.",
  failed: "",
};

/**
 * The account and model croffle uses for its own small tasks, one choice for
 * the whole engine: Automatic, or a signed-in account with its default or
 * one of the models its CLI reports. The engine never replaces a saved
 * choice, so an account that signed out or was removed stays shown as
 * chosen, with what to do about it, and so does a model its CLI no longer
 * lists. Every change is saved at once (see helperModel.ts). AiSection
 * loads the choice with the accounts, so both always change together.
 */
export function HelperPage({
  settings,
  accounts,
  failed,
}: {
  /** Loads and saves the choice; outlives this page. */
  readonly settings: AiSettings;
  /** Every account; null until they first load. */
  readonly accounts: readonly api.Account[] | null;
  /** The newest load of the accounts failed. */
  readonly failed: boolean;
}) {
  const store = settings.helper;
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot);

  const choice = snapshot.dirty ?? snapshot.sending ?? snapshot.stored;
  const models = useModels(
    settings.engineKey,
    accounts ?? NO_ACCOUNTS,
    null,
    choice?.accountId ?? null,
    settings.models,
  );
  const loadFailed = failed || snapshot.load === "failed";
  const retryLoad = (
    <Button
      size="sm"
      variant="secondary"
      aria-label="Retry loading the helper model"
      onClick={() => {
        void settings.loadHelper();
      }}
    >
      Retry
    </Button>
  );

  let choices: ReactNode;
  if (accounts === null || choice === null) {
    choices = (
      <SettingsRow
        label={
          loadFailed ? (
            <span role="alert">
              The helper model is not available right now.
            </span>
          ) : (
            "Loading…"
          )
        }
        control={loadFailed ? retryLoad : null}
      />
    );
  } else {
    const { accountId, model } = choice;
    const chosen = accounts.find((account) => account.id === accountId);
    const usable = chosen?.status === "signed_in";
    const offered = accounts
      .filter((account) => account.status === "signed_in" || account === chosen)
      .sort((a, b) => a.id - b.id);
    const listed = models ?? [];
    choices = (
      <>
        <SettingsRow
          label="Account"
          description={
            accountId === null ? (
              offered.length === 0 ? (
                "No connected account yet. Sign in to one in AI Accounts."
              ) : (
                "Automatic prefers Luna when a connected Codex account offers it, otherwise it uses a connected account's default model."
              )
            ) : usable ? undefined : (
              <span role="alert">
                {chosen === undefined
                  ? "This account was removed."
                  : `${chosen.label} is not signed in. Check it in AI Accounts.`}{" "}
                Until it works or you choose another account or Automatic, chats
                are not named automatically. Organize can still match shared
                words.
              </span>
            )
          }
          control={
            <SettingsSelect
              aria-label="Account"
              value={accountId ?? ""}
              options={[
                { value: "", label: "Automatic" },
                ...offered.map((account) => ({
                  value: account.id,
                  label: `${account.label} (${PROVIDER_NAMES[account.provider]})`,
                  disabled: account.status !== "signed_in",
                })),
                ...(accountId !== null && chosen === undefined
                  ? [
                      {
                        value: accountId,
                        label: "Removed account",
                        disabled: true,
                      },
                    ]
                  : []),
              ]}
              onValueChange={(value) => {
                // A model belongs to its account: another one starts on its
                // own default.
                store.change({
                  accountId: value === "" ? null : Number(value),
                  model: "",
                });
              }}
            />
          }
        />
        {accountId === null ? null : (
          <SettingsRow
            label={
              // On the label's own line, so the row keeps its height when
              // the models arrive.
              <span className="flex items-baseline gap-2">
                Model
                {usable && models === null ? (
                  <span
                    className="
                      w-0 min-w-0 flex-1 truncate text-sm font-normal
                      text-muted-foreground
                    "
                  >
                    Loading models…
                  </span>
                ) : null}
              </span>
            }
            description={
              usable && models?.length === 0
                ? "Models unavailable. The account's default model can still be used."
                : undefined
            }
            control={
              <SettingsSelect
                aria-label="Model"
                disabled={!usable}
                value={model}
                options={[
                  { value: "", label: "Default model" },
                  ...listed.map((option) => ({
                    value: option.id,
                    label: option.label,
                  })),
                  ...(model === "" ||
                  listed.some((option) => option.id === model)
                    ? []
                    : [{ value: model, label: model }]),
                ]}
                onValueChange={(value) => {
                  store.change({ accountId, model: value });
                }}
              />
            }
          />
        )}
      </>
    );
  }
  const stale = loadFailed && accounts !== null && choice !== null;
  const problem =
    snapshot.state.kind === "failed" ? snapshot.state.message : null;

  return (
    <SettingsPage
      title="Helper model"
      description="The account and model croffle uses for its own small tasks. One choice for every bot and device."
      action={
        <span role="status" className="text-sm text-muted-foreground">
          {STATUS[snapshot.state.kind]}
        </span>
      }
    >
      {stale || problem !== null ? (
        <SettingsSection>
          <SettingsGroup>
            {stale ? (
              <SettingsRow
                label={
                  <span role="alert">
                    Could not refresh the helper model. Showing the last loaded
                    choice.
                  </span>
                }
                control={retryLoad}
              />
            ) : null}
            {problem === null ? null : (
              <SettingsRow
                label={<span role="alert">{problem}</span>}
                control={
                  <Button
                    size="sm"
                    variant="secondary"
                    aria-label="Retry saving the helper model"
                    onClick={store.retry}
                  >
                    Retry
                  </Button>
                }
              />
            )}
          </SettingsGroup>
        </SettingsSection>
      ) : null}
      <SettingsSection
        id={HELPER_ID}
        busy={(accounts === null || choice === null) && !loadFailed}
        description="It names each new chat, direct or group, from the start of its first message. When you choose Organize, it gets chat titles, bot names, short excerpts of your messages, and your folder titles to sort loose chats into folders. That text goes to this account, also for bots that answer with another one. It never answers in a chat."
      >
        <SettingsGroup>{choices}</SettingsGroup>
      </SettingsSection>
    </SettingsPage>
  );
}
