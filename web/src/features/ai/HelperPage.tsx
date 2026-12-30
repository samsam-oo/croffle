import { Sparkles } from "lucide-react";
import { useContext, useSyncExternalStore, type ReactNode } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { OrganizationContext } from "../settings/organizationContext";
import type { AiSettings } from "./aiSettings";
import type * as api from "./api";
import type { SaveState } from "./botAutosave";
import { useModels } from "./models";
import { PROVIDER_NAMES } from "./names";

/** The DOM id Settings search jumps to. */
export const HELPER_ID = "helper-model";

const NO_ACCOUNTS: readonly api.Account[] = [];

const STATUS: Readonly<Record<SaveState["kind"], PlainKey | null>> = {
  idle: null,
  saving: "ai.policy.saving",
  saved: "ai.policy.saved",
  replaced: "ai.policy.replaced",
  failed: null,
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
  const organization = useContext(OrganizationContext);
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
      aria-label={t("ai.helper.retryLoading")}
      onClick={() => {
        void settings.loadHelper();
      }}
    >
      {t("ai.policy.retry")}
    </Button>
  );

  let choices: ReactNode;
  if (accounts === null || choice === null) {
    choices = (
      <SettingsRow
        id={organization !== null && loadFailed ? HELPER_ID : undefined}
        leading={
          organization === null ? undefined : (
            <Sparkles
              className="
                size-5 shrink-0
                max-lg:hidden
              "
            />
          )
        }
        label={
          loadFailed ? (
            <span role="alert">{t("ai.helper.unavailable")}</span>
          ) : (
            t("common.loading")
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
          id={organization === null ? undefined : HELPER_ID}
          leading={
            organization === null ? undefined : (
              <Sparkles
                className="
                  size-5 shrink-0
                  max-lg:hidden
                "
              />
            )
          }
          label={t(organization === null ? "ai.account" : "ai.helper")}
          description={
            accountId === null ? (
              offered.length === 0 ? (
                t("ai.helper.noAccounts")
              ) : organization === null ? undefined : (
                t("ai.organize.helperHint")
              )
            ) : usable ? (
              organization === null ? undefined : (
                t("ai.organize.helperHint")
              )
            ) : (
              <span role="alert">
                {chosen === undefined
                  ? t("ai.helper.removed")
                  : t("ai.helper.signedOut", { account: chosen.label })}
              </span>
            )
          }
          control={
            <SettingsSelect
              aria-label={t("ai.account")}
              mobileField
              value={accountId ?? ""}
              options={[
                { value: "", label: t("ai.helper.auto") },
                ...offered.map((account) => ({
                  value: account.id,
                  label: `${account.label} (${PROVIDER_NAMES[account.provider]})`,
                  disabled: account.status !== "signed_in",
                })),
                ...(accountId !== null && chosen === undefined
                  ? [
                      {
                        value: accountId,
                        label: t("ai.helper.removedAccount"),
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
              <span
                className="
                  flex items-baseline gap-2
                  max-lg:flex-wrap
                "
              >
                {t("ai.model")}
                {usable && models === null ? (
                  <span
                    className="
                      min-w-0 text-base font-normal text-muted-foreground
                      lg:w-0 lg:flex-1 lg:truncate lg:text-sm
                    "
                  >
                    {t("ai.models.loading")}
                  </span>
                ) : null}
              </span>
            }
            description={
              usable && models?.length === 0
                ? t("ai.models.unavailable")
                : undefined
            }
            control={
              <SettingsSelect
                aria-label={t("ai.model")}
                mobileField
                disabled={!usable}
                value={model}
                options={[
                  { value: "", label: t("ai.helper.defaultModel") },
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
  const status = STATUS[snapshot.state.kind];
  const problem =
    snapshot.state.kind === "failed" ? snapshot.state.message : null;

  return (
    <SettingsSection
      id={organization === null ? HELPER_ID : undefined}
      title={t(organization === null ? "ai.helper" : "ai.organize")}
      description={organization === null ? undefined : t("ai.organize.note")}
      busy={(accounts === null || choice === null) && !loadFailed}
      action={
        <span role="status" className="text-sm text-muted-foreground">
          {status === null ? "" : t(status)}
        </span>
      }
    >
      <SettingsGroup>
        {organization}
        {choices}
        {stale ? (
          <SettingsRow
            label={<span role="alert">{t("ai.helper.stale")}</span>}
            control={retryLoad}
          />
        ) : null}
        {problem === null ? null : (
          <SettingsRow
            label={<span role="alert">{t(problem)}</span>}
            control={
              <Button
                size="sm"
                variant="secondary"
                aria-label={t("ai.helper.retrySaving")}
                onClick={store.retry}
              >
                {t("ai.policy.retry")}
              </Button>
            }
          />
        )}
      </SettingsGroup>
    </SettingsSection>
  );
}
