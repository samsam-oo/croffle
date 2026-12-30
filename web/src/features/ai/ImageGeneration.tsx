import { useState } from "react";

import { t } from "../../i18n";
import {
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { same } from "../chat/kept";
import { botPanelHref, IMAGES_ID } from "../settings/botPanels";
import type * as api from "./api";
import { AccountPicker } from "./BotStep";
import { type ImagePolicy, MAX_IMAGE_ACCOUNTS } from "./imagePolicy";
import { OrderCard, OrderList, useOrderFocus } from "./OrderList";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

/**
 * The accounts chosen for pictures, in order, each once: `BotOrder` without
 * the models. A list without an account is never saved; `unsaved` tells that
 * the choice to have one waits for its first account.
 */
function ImageAccounts({
  accounts,
  chosen,
  unsaved,
  onChange,
  onAbandon,
}: {
  /** Every Codex account, oldest first. */
  readonly accounts: readonly api.Account[];
  readonly chosen: readonly number[];
  readonly unsaved: boolean;
  readonly onChange: (next: readonly number[]) => void;
  /** Drops the choice that is not saved yet. */
  readonly onAbandon: () => void;
}) {
  const [started, setStarted] = useState(false);
  const focus = useOrderFocus();
  const left = accounts.filter(({ id }) => !chosen.includes(id));
  const full = chosen.length >= MAX_IMAGE_ACCOUNTS;
  const adding = (started || unsaved) && left.length > 0 && !full;
  return (
    <>
      {chosen.length === 0 && !unsaved ? (
        <SettingsGroup>
          <SettingsRow
            label={<span role="alert">{t("ai.images.noneLeft")}</span>}
            description={t("ai.images.noneLeft.hint")}
            control={null}
          />
        </SettingsGroup>
      ) : null}
      <OrderList
        focus={focus}
        label={t("ai.images.accounts")}
        entries={chosen}
        onChange={onChange}
        card={(accountId, index, frame) => (
          <OrderCard
            {...frame}
            account={
              <AccountPicker
                number={frame.number}
                value={String(accountId)}
                accounts={accounts.filter(
                  ({ id }) => id === accountId || !chosen.includes(id),
                )}
                automatic={false}
                onChange={(value) => {
                  onChange(
                    chosen.map((other, at) =>
                      at === index ? Number(value) : other,
                    ),
                  );
                }}
              />
            }
            note={
              accounts.find(({ id }) => id === accountId)?.status ===
              "signed_out"
                ? t("ai.images.signedOut")
                : null
            }
          />
        )}
        adding={
          adding
            ? (frame) => (
                <OrderCard
                  {...frame}
                  account={
                    <AccountPicker
                      number={frame.number}
                      value=""
                      accounts={left}
                      automatic={false}
                      defaultOpen
                      onChange={(value) => {
                        setStarted(false);
                        focus.refocus([
                          `[data-account="${String(frame.number)}"]`,
                        ]);
                        onChange([...chosen, Number(value)]);
                      }}
                    />
                  }
                  note={unsaved ? t("ai.images.unsaved") : null}
                />
              )
            : null
        }
        onAbandon={() => {
          setStarted(false);
          onAbandon();
        }}
        add={{
          label: t("ai.images.add"),
          disabled: left.length === 0 || full,
          note: full
            ? t("ai.images.full", { count: MAX_IMAGE_ACCOUNTS })
            : left.length === 0
              ? t("ai.images.allAdded")
              : null,
          onStart: () => {
            setStarted(true);
          },
        }}
      />
    </>
  );
}

/**
 * The Image generation section of a bot's settings: which Codex accounts make
 * its pictures. A choice is saved at once, but for "Choose accounts", which
 * is kept here until it has an account. An emptied list says so and is never
 * shown as Automatic.
 */
export function ImageGeneration({
  settings,
  accounts,
  failed,
  botId,
}: {
  readonly settings: PolicySettings<ImagePolicy>;
  /** Every AI account; null until they first load. */
  readonly accounts: readonly api.Account[] | null;
  /** The newest load of the accounts failed. */
  readonly failed: boolean;
  readonly botId: number;
}) {
  const { snapshot, store } = settings;
  const stored = shownPolicy(snapshot, botId);
  /**
   * What was saved when "Choose accounts" was picked; another device's change
   * since then ends that choice.
   */
  const [over, setOver] = useState<ImagePolicy | null>(null);
  const unsaved = over !== null && same(over, stored);
  const policy: ImagePolicy | null = unsaved
    ? { mode: "chosen", accounts: [] }
    : stored;
  const codex =
    accounts
      ?.filter(({ provider }) => provider === "codex")
      .sort((a, b) => a.id - b.id) ?? null;
  return (
    <SettingsSection
      id={IMAGES_ID}
      href={botPanelHref(botId, IMAGES_ID)}
      title={t("settings.item.images")}
      busy={snapshot.stored === null && snapshot.load === "loading"}
      description={t("ai.images.about")}
      action={<PolicyStatus settings={settings} botId={botId} />}
    >
      <PolicyNotices
        settings={settings}
        botId={botId}
        texts={{
          name: t("ai.images.name"),
          unavailable: t("ai.images.unavailable"),
          stale: t("ai.images.stale"),
          missing: t("ai.images.missing"),
        }}
      />
      {policy === null ? null : (
        <SettingsGroup>
          <SettingsRow
            label={t("ai.images.accounts")}
            description={
              policy.mode === "auto" ? t("ai.images.auto.hint") : undefined
            }
            control={
              <SettingsSelect
                aria-label={t("ai.images.accounts")}
                value={policy.mode}
                options={[
                  { value: "auto", label: t("ai.images.auto") },
                  { value: "chosen", label: t("ai.images.chosen") },
                  { value: "off", label: t("ai.images.off") },
                ]}
                onValueChange={(value) => {
                  if (value === "chosen") {
                    setOver(stored);
                  } else if (value === "auto" || value === "off") {
                    setOver(null);
                    store.change(botId, { mode: value });
                  }
                }}
              />
            }
          />
          {policy.mode === "off" ? null : codex === null ? (
            <SettingsRow
              label={
                failed ? (
                  <span role="alert">{t("ai.images.noAccounts.failed")}</span>
                ) : (
                  t("common.loading")
                )
              }
              control={null}
            />
          ) : codex.length === 0 ? (
            <SettingsRow
              label={t("ai.images.noAccounts")}
              description={t("ai.images.noAccounts.hint")}
              control={null}
            />
          ) : null}
        </SettingsGroup>
      )}
      {policy?.mode === "chosen" && codex !== null && codex.length > 0 ? (
        <ImageAccounts
          accounts={codex}
          // As in the model order, an account that is gone is left out.
          chosen={policy.accounts.filter((account) =>
            codex.some(({ id }) => id === account),
          )}
          unsaved={unsaved}
          onChange={(next) => {
            setOver(null);
            store.change(botId, { mode: "chosen", accounts: next });
          }}
          onAbandon={() => {
            setOver(null);
          }}
        />
      ) : null}
    </SettingsSection>
  );
}
